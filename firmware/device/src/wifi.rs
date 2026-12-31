//! Wi-Fi: station mode on one of up to [`MAX_NETS`] saved networks (NVS, plus the
//! build-time default `SZ_WIFI_SSID` / `SZ_WIFI_PASS`), falling back to an access point
//! `StratumZero-xxxxxx` (WPA2, password `SZ_AP_PASS` or "stratumzero") that serves
//! the same UI. Each (re)connect scans and tries the saved networks in range strongest
//! first, then any not seen (hidden SSIDs) once each.
//!
//! Provisioning: `POST /api/wifi {"ssid":..,"password":..}` adds a network (or updates
//! the password of one already saved); `{"remove":"<ssid>"}` forgets one and
//! `{"clear":true}` forgets all. The device reboots to apply only when it isn't
//! already on a station network (`"reboot":true|false` overrides).
//!
//! Power budget: the radio runs from raw VBUS, outside the eFuse monitor.
//! TX power is full (19.5 dBm) from boot: a ~310 mA TX peak fits default USB
//! power while the switched loads are still off, and an 11 dBm cap left the
//! station unreachable whenever no PD contract was authorised. Modem power
//! save is off: the board is always plugged in, and DTIM sleep added 30-120 ms
//! of jitter to every packet (NTP included).

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
use esp_idf_svc::sys::{esp_restart, esp_wifi_set_max_tx_power, esp_wifi_set_ps, wifi_ps_type_t_WIFI_PS_NONE};
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use stratumzero_core::api::Response;
use stratumzero_services::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const NVS_NS: &str = "stratumzero";
/// 0.25 dBm units: 19.5 dBm, the ESP32-S2 maximum.
pub const TX_POWER: i8 = 78;

pub type Nvs = Arc<Mutex<EspNvs<NvsDefault>>>;

pub fn open_nvs(part: EspDefaultNvsPartition) -> Option<Nvs> {
    EspNvs::new(part, NVS_NS, true).ok().map(|n| Arc::new(Mutex::new(n)))
}

/// Saved networks; NVS keys `ssid0..` / `pass0..`.
pub const MAX_NETS: usize = 4;
/// On a station network now (the API then adds networks without a reboot).
static STA_UP: AtomicBool = AtomicBool::new(false);

type Net = (String, String);

/// Saved networks in slot order. Includes the single `ssid`/`pass` pair that firmware
/// before the multi-network change stored (migrated to slots on the next write) and the
/// build-time default.
fn nets(nvs: &Option<Nvs>) -> Vec<Net> {
    let mut out: Vec<Net> = Vec::new();
    let mut add = |s: &str, p: &str| {
        if !s.is_empty() && !out.iter().any(|(x, _)| x == s) {
            out.push((s.to_string(), p.to_string()));
        }
    };
    if let Some(n) = nvs {
        let n = n.lock().unwrap();
        let (mut a, mut b) = ([0u8; 64], [0u8; 96]);
        for i in 0..MAX_NETS {
            if let (Ok(Some(s)), Ok(p)) = (n.get_str(&format!("ssid{i}"), &mut a), n.get_str(&format!("pass{i}"), &mut b)) {
                add(s, p.unwrap_or(""));
            }
        }
        if let (Ok(Some(s)), Ok(p)) = (n.get_str("ssid", &mut a), n.get_str("pass", &mut b)) {
            add(s, p.unwrap_or(""));
        }
    }
    if let Some(s) = option_env!("SZ_WIFI_SSID") {
        add(s, option_env!("SZ_WIFI_PASS").unwrap_or(""));
    }
    out
}

/// Write `list` to the slots and drop the legacy single-network keys.
fn save(n: &EspNvs<NvsDefault>, list: &[Net]) -> bool {
    let mut ok = true;
    for i in 0..MAX_NETS {
        let (k, kp) = (format!("ssid{i}"), format!("pass{i}"));
        match list.get(i) {
            Some((s, p)) => ok &= n.set_str(&k, s).is_ok() && n.set_str(&kp, p).is_ok(),
            None => {
                let _ = n.remove(&k);
                let _ = n.remove(&kp);
            }
        }
    }
    let _ = n.remove("ssid");
    let _ = n.remove("pass");
    ok
}

/// Indices into `list` in try order, with whether each was seen: networks in range
/// strongest first, then the rest (hidden, or out of range). A failed scan keeps slot order.
fn rank(wifi: &mut Wifi, list: &[Net]) -> Vec<(usize, bool)> {
    let mut seen: Vec<(usize, i8)> = Vec::new();
    match wifi.scan_n::<16>() {
        Ok((aps, total)) => {
            log::info!("wifi scan: {total} access points");
            for ap in &aps {
                if let Some(i) = list.iter().position(|(s, _)| s.as_str() == ap.ssid.as_str()) {
                    match seen.iter_mut().find(|(j, _)| *j == i) {
                        Some((_, r)) => *r = (*r).max(ap.signal_strength),
                        None => seen.push((i, ap.signal_strength)),
                    }
                }
            }
        }
        Err(e) => log::warn!("wifi scan: {e:?}"),
    }
    seen.sort_by_key(|&(_, r)| core::cmp::Reverse(r));
    let mut order: Vec<(usize, bool)> = seen.iter().map(|&(i, _)| (i, true)).collect();
    order.extend((0..list.len()).filter(|i| !seen.iter().any(|(j, _)| j == i)).map(|i| (i, false)));
    order
}

fn mac_suffix() -> String {
    let mut mac = [0u8; 6];
    unsafe {
        esp_idf_svc::sys::esp_read_mac(mac.as_mut_ptr(), esp_idf_svc::sys::esp_mac_type_t_ESP_MAC_WIFI_SOFTAP);
    }
    format!("{:02X}{:02X}{:02X}", mac[3], mac[4], mac[5])
}

/// Full TX power, radio always awake. Call after every `wifi.start()`.
fn radio_full_power() {
    unsafe {
        esp_wifi_set_max_tx_power(TX_POWER);
        esp_wifi_set_ps(wifi_ps_type_t_WIFI_PS_NONE);
    }
}

pub type Wifi = BlockingWifi<EspWifi<'static>>;

/// Create the driver. This also initialises esp-netif/lwIP, so it must run
/// before any socket is created.
pub fn init(modem: Modem<'static>, sysloop: EspSystemEventLoop, part: EspDefaultNvsPartition) -> Option<Wifi> {
    match EspWifi::new(modem, sysloop.clone(), Some(part)).and_then(|w| BlockingWifi::wrap(w, sysloop)) {
        Ok(w) => Some(w),
        Err(e) => {
            log::error!("wifi init: {e:?}");
            None
        }
    }
}

/// Bring up Wi-Fi and keep it up. Runs forever on its own thread.
pub fn run(mut wifi: Wifi, nvs: Option<Nvs>, shared: Arc<Shared>) {
    let set_line = |s: String| {
        log::info!("network: {s}");
        shared.lock().net_line = s;
    };
    // Bench diagnostic: `SZ_WIFI_DELAY_S` at build holds the radio off after boot.
    if let Some(d) = option_env!("SZ_WIFI_DELAY_S").and_then(|s| s.parse::<u64>().ok()).filter(|&d| d > 0) {
        set_line(format!("radio held off {d} s (SZ_WIFI_DELAY_S)"));
        std::thread::sleep(Duration::from_secs(d));
    }
    'outer: loop {
        STA_UP.store(false, Ordering::Relaxed);
        let list = nets(&nvs);
        if !list.is_empty() {
            set_line("STA scanning".into());
            let started = wifi.set_configuration(&Configuration::Client(ClientConfiguration::default())).is_ok() && wifi.start().is_ok();
            if started {
                radio_full_power();
                for (i, visible) in rank(&mut wifi, &list) {
                    let (ssid, pass) = &list[i];
                    let conf = ClientConfiguration {
                        ssid: ssid.as_str().try_into().unwrap_or_default(),
                        password: pass.as_str().try_into().unwrap_or_default(),
                        auth_method: if pass.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
                        ..Default::default()
                    };
                    set_line(format!("STA {ssid} connecting"));
                    if wifi.set_configuration(&Configuration::Client(conf)).is_err() {
                        continue;
                    }
                    let mut ok = false;
                    for attempt in 1..=(if visible { 3 } else { 1 }) {
                        if wifi.connect().is_ok() && wifi.wait_netif_up().is_ok() {
                            ok = true;
                            break;
                        }
                        log::warn!("wifi {ssid}: connect attempt {attempt} failed");
                        let _ = wifi.disconnect();
                        std::thread::sleep(Duration::from_secs(2));
                    }
                    if !ok {
                        continue;
                    }
                    let ip = wifi.wifi().sta_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default();
                    set_line(format!("IP {ip}"));
                    STA_UP.store(true, Ordering::Relaxed);
                    crate::ota::mark_valid();
                    loop {
                        std::thread::sleep(Duration::from_secs(2));
                        if !wifi.is_connected().unwrap_or(false) {
                            set_line(format!("STA {ssid} lost, reconnecting"));
                            let _ = wifi.disconnect();
                            let _ = wifi.stop();
                            continue 'outer;
                        }
                    }
                }
            }
            let _ = wifi.stop();
            log::warn!("station mode failed on all {} saved networks; starting fallback AP", list.len());
        }
        // fallback access point
        let ssid = format!("StratumZero-{}", mac_suffix());
        let pass = option_env!("SZ_AP_PASS").unwrap_or("stratumzero");
        let ap = AccessPointConfiguration { ssid: ssid.as_str().try_into().unwrap_or_default(), password: pass.try_into().unwrap_or_default(), auth_method: AuthMethod::WPA2Personal, channel: 6, max_connections: 4, ..Default::default() };
        if wifi.set_configuration(&Configuration::AccessPoint(ap)).is_ok() && wifi.start().is_ok() {
            radio_full_power();
            let _ = wifi.wait_netif_up();
            let ip = wifi.wifi().ap_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default();
            set_line(format!("AP {ssid} {ip}"));
            crate::ota::mark_valid();
            loop {
                std::thread::sleep(Duration::from_secs(60));
                // periodically retry the station if any network is saved
                if !nets(&nvs).is_empty() {
                    let _ = wifi.stop();
                    continue 'outer;
                }
            }
        }
        log::error!("wifi: AP start failed; retrying in 10 s");
        std::thread::sleep(Duration::from_secs(10));
    }
}

/// `/api/wifi`, `/api/calibration` (NVS write/delete), `/api/display` (NVS TZ persist), `/api/system`, `/api/coredump` and `/api/system/reboot` handler for the HTTP server.
pub fn api(nvs: Option<Nvs>, cal_nvs: Option<crate::cal::CalNvs>, disp_nvs: Option<crate::disp::DispNvs>, shared: Arc<Shared>) -> stratumzero_services::http::Extra {
    Arc::new(move |method: &str, path: &str, body: &[u8]| -> Option<Response> {
        let json = |status: u16, v: serde_json::Value| Some(Response { status, content_type: "application/json", body: v.to_string() });
        #[cfg(not(feature = "sim"))]
        if method == "GET" {
            if let Some(r) = crate::diag::poweron_chunk(path) {
                return Some(r);
            }
        }
        if let Some(n) = path.strip_prefix("/api/coredump/").filter(|_| method == "GET") {
            return match n.parse().ok().and_then(crate::coredump::chunk) {
                Some(hex) => Some(Response { status: 200, content_type: "text/plain", body: hex }),
                None => json(404, serde_json::json!({"error": "no such chunk"})),
            };
        }
        match (method, path) {
            ("GET", "/api/coredump") => {
                let size = crate::coredump::size();
                json(200, serde_json::json!({ "present": size.is_some(), "size": size, "chunk": crate::coredump::CHUNK }))
            }
            ("GET", "/api/ota") => Some(crate::ota::info()),
            #[cfg(not(feature = "sim"))]
            ("POST", "/api/diag/ocxo_cycle") => Some(crate::diag::start(shared.clone(), body)),
            #[cfg(not(feature = "sim"))]
            ("GET", "/api/diag/ocxo_cycle") => Some(crate::diag::report()),
            #[cfg(not(feature = "sim"))]
            ("POST", "/api/diag/ocxo_poweron") => Some(crate::diag::poweron_start(shared.clone(), body)),
            #[cfg(not(feature = "sim"))]
            ("GET", "/api/diag/ocxo_poweron") => Some(crate::diag::poweron_report()),
            #[cfg(not(feature = "sim"))]
            ("POST", "/api/diag/ocxo_toggle") => Some(crate::diag::toggle_start(shared.clone(), body)),
            #[cfg(not(feature = "sim"))]
            ("GET", "/api/diag/ocxo_toggle") => Some(crate::diag::toggle_report()),
            ("DELETE", "/api/coredump") => json(200, serde_json::json!({ "erased": crate::coredump::erase() })),
            ("POST", "/api/display") => {
                let (prev_tz, parsed) = {
                    let app = shared.lock();
                    ((app.display.tz_mode, app.display.utc_offset_min), stratumzero_core::api::apply_display_patch(&app, body))
                };
                match parsed {
                    Ok(d) => {
                        if (d.tz_mode, d.utc_offset_min) != prev_tz {
                            if let Err(e) = crate::disp::save(&disp_nvs, d.tz_mode, d.utc_offset_min) {
                                return Some(Response::err(500, e));
                            }
                            log::info!("display tz saved ({:?}, offset={} min, {})", d.tz_mode, d.utc_offset_min, d.tz_label());
                        }
                        let mut app = shared.lock();
                        app.display = d;
                        Some(Response::json(200, &stratumzero_core::api::display_json(&app)))
                    }
                    Err(r) => Some(r),
                }
            }
            ("POST", "/api/calibration") => {
                let parsed = {
                    let app = shared.lock();
                    stratumzero_core::api::apply_calibration_patch(&app, body)
                };
                match parsed {
                    Ok(cal) => match crate::cal::save(&cal_nvs, &cal) {
                        Ok(()) => {
                            let mut app = shared.lock();
                            app.set_calibration(cal, true);
                            log::info!(
                                "calibration saved ({:?}, serial={}, ant={}ns, led={}/{}ns, out={}ns, in={}ns)",
                                cal.source,
                                cal.unit_serial.as_str(),
                                cal.ant_cable_delay_ns,
                                cal.led_ton_ns,
                                cal.led_toff_ns,
                                cal.trig_out_delay_ns,
                                cal.trig_in_delay_ns
                            );
                            Some(Response::json(200, &stratumzero_core::api::calibration_json(&app)))
                        }
                        Err(e) => Some(Response::err(500, e)),
                    },
                    Err(r) => Some(r),
                }
            }
            ("DELETE", "/api/calibration") => {
                if let Err(e) = crate::cal::clear(&cal_nvs) {
                    return Some(Response::err(500, e));
                }
                let mut app = shared.lock();
                app.set_calibration(stratumzero_core::cal::Calibration::computed_default(), false);
                log::info!("calibration cleared from NVS; reverted to computed defaults");
                Some(Response::json(200, &stratumzero_core::api::calibration_json(&app)))
            }
            ("GET", "/api/wifi") => {
                let list = nets(&nvs);
                let current = STA_UP.load(Ordering::Relaxed).then(|| shared.lock().net_line.clone());
                json(200, serde_json::json!({
                    "configured": !list.is_empty(),
                    "networks": list.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
                    "max": MAX_NETS,
                    "station_up": current.is_some(),
                    "network": current,
                }))
            }
            ("POST", "/api/wifi") => {
                let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
                let Some(n) = &nvs else { return json(500, serde_json::json!({"error": "NVS unavailable"})) };
                let mut list = nets(&nvs);
                if v.get("clear").and_then(|c| c.as_bool()) == Some(true) {
                    list.clear();
                } else if let Some(r) = v.get("remove").and_then(|s| s.as_str()) {
                    let before = list.len();
                    list.retain(|(s, _)| s != r);
                    if list.len() == before {
                        return json(404, serde_json::json!({"error": "no such saved network"}));
                    }
                } else {
                    let ssid = v.get("ssid").and_then(|s| s.as_str()).unwrap_or("");
                    let pass = v.get("password").and_then(|s| s.as_str()).unwrap_or("");
                    if ssid.is_empty() || ssid.len() > 32 || pass.len() > 63 || (!pass.is_empty() && pass.len() < 8) {
                        return json(400, serde_json::json!({"error": "ssid 1-32 chars, password empty or 8-63 chars"}));
                    }
                    match list.iter().position(|(s, _)| s == ssid) {
                        Some(i) => list[i].1 = pass.to_string(),
                        None if list.len() >= MAX_NETS => {
                            return json(409, serde_json::json!({"error": "saved network list is full; remove one first", "max": MAX_NETS}));
                        }
                        None => list.push((ssid.to_string(), pass.to_string())),
                    }
                }
                // the build-time default is always re-added by nets(); don't store it
                if let Some(d) = option_env!("SZ_WIFI_SSID") {
                    list.retain(|(s, p)| !(s == d && p == option_env!("SZ_WIFI_PASS").unwrap_or("")));
                }
                if !save(&n.lock().unwrap(), &list) {
                    return json(500, serde_json::json!({"error": "NVS write failed"}));
                }
                let reboot = v.get("reboot").and_then(|r| r.as_bool()).unwrap_or(!STA_UP.load(Ordering::Relaxed));
                if reboot {
                    reboot_later(shared.clone());
                }
                let names: Vec<&str> = list.iter().map(|(s, _)| s.as_str()).collect();
                json(if reboot { 202 } else { 200 }, serde_json::json!({"ok": true, "networks": names, "rebooting": reboot}))
            }
            ("GET", "/api/system") => Some(system_json(&shared)),
            ("POST", "/api/system/reboot") => {
                reboot_later(shared.clone());
                json(202, serde_json::json!({"ok": true, "rebooting": true}))
            }
            _ => None,
        }
    })
}

/// Shutdown sequence first (blank, disarm, UART hi-Z, GPS/OCXO/load off),
/// then restart.
pub(crate) fn reboot_later(shared: Arc<Shared>) {
    shared.lock().requests.shutdown = true;
    // Small stack: the default 8 KB pthread stack often has no contiguous heap left
    // (spawn failure here used to panic right after a successful OTA write).
    let delayed = std::thread::Builder::new().name("reboot".into()).stack_size(2048).spawn(|| {
        std::thread::sleep(Duration::from_millis(800));
        unsafe { esp_restart() };
    });
    if delayed.is_err() {
        // no thread: give the shutdown sequence the same 800 ms here, then restart
        // (the HTTP response for this request is lost)
        std::thread::sleep(Duration::from_millis(800));
        unsafe { esp_restart() };
    }
}

/// `esp_reset_reason()` as the ESP-IDF enum name, lower case.
fn reset_reason_name(r: esp_idf_svc::sys::esp_reset_reason_t) -> &'static str {
    use esp_idf_svc::sys::*;
    #[allow(non_upper_case_globals)]
    match r {
        esp_reset_reason_t_ESP_RST_POWERON => "poweron",
        esp_reset_reason_t_ESP_RST_EXT => "ext",
        esp_reset_reason_t_ESP_RST_SW => "sw",
        esp_reset_reason_t_ESP_RST_PANIC => "panic",
        esp_reset_reason_t_ESP_RST_INT_WDT => "int_wdt",
        esp_reset_reason_t_ESP_RST_TASK_WDT => "task_wdt",
        esp_reset_reason_t_ESP_RST_WDT => "wdt",
        esp_reset_reason_t_ESP_RST_DEEPSLEEP => "deepsleep",
        esp_reset_reason_t_ESP_RST_BROWNOUT => "brownout",
        esp_reset_reason_t_ESP_RST_SDIO => "sdio",
        _ => "unknown",
    }
}


/// GET /api/system, written incrementally into one fallibly reserved buffer (503 "low
/// memory" if it can't be had). A json! Value tree here could abort the firmware when the
/// heap was low, e.g. while an OTA upload was in flight (reset seen 2026-10-23).
fn system_json(shared: &Shared) -> Response {
    use std::sync::atomic::Ordering::Relaxed;
    use stratumzero_core::api::JsonOut;
    let (free, min, largest, reset, mhz) = unsafe {
        use esp_idf_svc::sys::*;
        (esp_get_free_heap_size(), esp_get_minimum_free_heap_size(), heap_caps_get_largest_free_block(MALLOC_CAP_8BIT), esp_reset_reason(), ets_get_cpu_frequency())
    };
    let Some(mut o) = JsonOut::try_new(3 * 1024) else { return stratumzero_core::api::low_memory() };
    o.field("heap_free", &free).field("heap_min_free", &min).field("heap_largest_block", &largest);
    #[cfg(not(feature = "sim"))]
    o.field("tasks", &crate::stats::tasks());
    #[cfg(feature = "sim")]
    o.field("tasks", &[0u8; 0]); // same keys as the device build (was [] before d887949)
    o.field("ntp_requests", &stratumzero_services::ntp::REQUESTS.load(Relaxed))
        .field("ntp_replies", &stratumzero_services::ntp::REPLIES.load(Relaxed))
        .field("idf", "v5.5.5")
        .field("chip", option_env!("MCU").unwrap_or("esp32s2"))
        .field("simulated_board", &cfg!(feature = "sim"))
        .field("reset_reason", reset_reason_name(reset));
    #[cfg(not(feature = "sim"))]
    {
        use crate::board::{DISP_I2C_ERRORS, DISP_I2C_LAST_ADDR, DISP_I2C_LAST_ERR};
        o.open("display_i2c").field("errors", &DISP_I2C_ERRORS.load(Relaxed)).field("last_err", &DISP_I2C_LAST_ERR.load(Relaxed)).field("last_addr", &DISP_I2C_LAST_ADDR.load(Relaxed)).close();
    }
    #[cfg(feature = "sim")]
    o.field("display_i2c", &());
    {
        let app = shared.lock();
        o.open("buffers");
        o.open("events").field("cap", &app.events.capacity()).field("len", &app.events.len()).field("bytes", &app.events.reserved_bytes()).close();
        o.open("timemarks").field("cap", &app.timemarks.capacity()).field("len", &app.timemarks.len()).field("bytes", &app.timemarks.reserved_bytes()).close();
        o.open("gps_raw").field("cap", &app.gps.raw.capacity()).field("len", &app.gps.raw.len()).field("bytes", &app.gps.raw.reserved_bytes()).close();
        o.open("log").field("cap", &app.log.capacity()).field("len", &app.log.len()).field("bytes", &app.log.reserved_bytes()).close();
        o.field("session_cap", &app.sessions.cap)
            .field("session_reserved_bytes", &app.sessions.active.as_ref().map(|s| s.events.capacity() * core::mem::size_of::<stratumzero_core::events::FpgaEvent>()).unwrap_or(0));
        o.close();
    }
    o.field("http_spawn_failures", &stratumzero_services::http::SPAWN_FAILURES.load(Relaxed))
        .field("http_busy_rejects", &stratumzero_services::http::BUSY_REJECTS.load(Relaxed))
        .field("cpu_mhz", &mhz);
    Response { status: 200, content_type: "application/json", body: o.finish() }
}
