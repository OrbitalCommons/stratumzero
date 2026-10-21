//! Wi-Fi: station mode with credentials from NVS (or build-time defaults
//! `SZ_WIFI_SSID` / `SZ_WIFI_PASS`), falling back to an access point
//! `StratumZero-xxxxxx` (WPA2, password `SZ_AP_PASS` or "stratumzero") that serves
//! the same UI. Provisioning: `POST /api/wifi {"ssid":..,"password":..}`
//! stores credentials and reboots; `POST /api/wifi {"clear":true}` forgets them.
//!
//! Power budget: the radio runs from raw VBUS, outside the eFuse monitor.
//! Until the PD 5V/3A contract is authorised the TX power is capped
//! (README step 3: no unrestricted Wi-Fi load before budget authorisation).

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
use esp_idf_svc::sys::{esp_restart, esp_wifi_set_max_tx_power};
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use stratumzero_core::api::Response;
use stratumzero_services::Shared;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const NVS_NS: &str = "stratumzero";
/// 0.25 dBm units: 11 dBm before PD authorisation, 19.5 dBm after.
pub const TX_POWER_LOW: i8 = 44;
pub const TX_POWER_FULL: i8 = 78;

pub type Nvs = Arc<Mutex<EspNvs<NvsDefault>>>;

pub fn open_nvs(part: EspDefaultNvsPartition) -> Option<Nvs> {
    EspNvs::new(part, NVS_NS, true).ok().map(|n| Arc::new(Mutex::new(n)))
}

fn creds(nvs: &Option<Nvs>) -> Option<(String, String)> {
    if let Some(n) = nvs {
        let n = n.lock().unwrap();
        let (mut a, mut b) = ([0u8; 64], [0u8; 96]);
        if let (Ok(Some(s)), Ok(p)) = (n.get_str("ssid", &mut a), n.get_str("pass", &mut b)) {
            if !s.is_empty() {
                return Some((s.to_string(), p.unwrap_or("").to_string()));
            }
        }
    }
    option_env!("SZ_WIFI_SSID").filter(|s| !s.is_empty()).map(|s| (s.to_string(), option_env!("SZ_WIFI_PASS").unwrap_or("").to_string()))
}

fn mac_suffix() -> String {
    let mut mac = [0u8; 6];
    unsafe {
        esp_idf_svc::sys::esp_read_mac(mac.as_mut_ptr(), esp_idf_svc::sys::esp_mac_type_t_ESP_MAC_WIFI_SOFTAP);
    }
    format!("{:02X}{:02X}{:02X}", mac[3], mac[4], mac[5])
}

fn set_tx_power(p: i8) {
    unsafe {
        esp_wifi_set_max_tx_power(p);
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
    let mut full_power = false;
    'outer: loop {
        if let Some((ssid, pass)) = creds(&nvs) {
            let conf = ClientConfiguration {
                ssid: ssid.as_str().try_into().unwrap_or_default(),
                password: pass.as_str().try_into().unwrap_or_default(),
                auth_method: if pass.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
                ..Default::default()
            };
            set_line(format!("STA {ssid} connecting"));
            let ok = wifi.set_configuration(&Configuration::Client(conf)).is_ok() && wifi.start().is_ok() && {
                set_tx_power(TX_POWER_LOW);
                let mut ok = false;
                for attempt in 1..=3 {
                    if wifi.connect().is_ok() && wifi.wait_netif_up().is_ok() {
                        ok = true;
                        break;
                    }
                    log::warn!("wifi connect attempt {attempt} failed");
                    std::thread::sleep(Duration::from_secs(2));
                }
                ok
            };
            if ok {
                let ip = wifi.wifi().sta_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default();
                set_line(format!("IP {ip}"));
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    if !full_power && shared.lock().pd_q.authorized() {
                        set_tx_power(TX_POWER_FULL);
                        full_power = true;
                    }
                    if !wifi.is_connected().unwrap_or(false) {
                        set_line(format!("STA {ssid} lost, reconnecting"));
                        let _ = wifi.disconnect();
                        let _ = wifi.stop();
                        continue 'outer;
                    }
                }
            }
            let _ = wifi.stop();
            log::warn!("station mode failed; starting fallback AP");
        }
        // fallback access point
        let ssid = format!("StratumZero-{}", mac_suffix());
        let pass = option_env!("SZ_AP_PASS").unwrap_or("stratumzero");
        let ap = AccessPointConfiguration { ssid: ssid.as_str().try_into().unwrap_or_default(), password: pass.try_into().unwrap_or_default(), auth_method: AuthMethod::WPA2Personal, channel: 6, max_connections: 4, ..Default::default() };
        if wifi.set_configuration(&Configuration::AccessPoint(ap)).is_ok() && wifi.start().is_ok() {
            set_tx_power(TX_POWER_LOW);
            let _ = wifi.wait_netif_up();
            let ip = wifi.wifi().ap_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default();
            set_line(format!("AP {ssid} {ip}"));
            loop {
                std::thread::sleep(Duration::from_secs(60));
                // periodically retry the station if credentials exist
                if creds(&nvs).is_some() {
                    let _ = wifi.stop();
                    continue 'outer;
                }
            }
        }
        log::error!("wifi: AP start failed; retrying in 10 s");
        std::thread::sleep(Duration::from_secs(10));
    }
}

/// `/api/wifi` and `/api/system/reboot` handler for the HTTP server.
pub fn api(nvs: Option<Nvs>, shared: Arc<Shared>) -> stratumzero_services::http::Extra {
    Arc::new(move |method: &str, path: &str, body: &[u8]| -> Option<Response> {
        let json = |status: u16, v: serde_json::Value| Some(Response { status, content_type: "application/json", body: v.to_string() });
        match (method, path) {
            ("GET", "/api/wifi") => {
                let c = creds(&nvs);
                json(200, serde_json::json!({ "configured": c.is_some(), "ssid": c.map(|c| c.0) }))
            }
            ("POST", "/api/wifi") => {
                let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
                let Some(n) = &nvs else { return json(500, serde_json::json!({"error": "NVS unavailable"})) };
                let n = n.lock().unwrap();
                if v.get("clear").and_then(|c| c.as_bool()) == Some(true) {
                    let _ = n.remove("ssid");
                    let _ = n.remove("pass");
                } else {
                    let ssid = v.get("ssid").and_then(|s| s.as_str()).unwrap_or("");
                    let pass = v.get("password").and_then(|s| s.as_str()).unwrap_or("");
                    if ssid.is_empty() || ssid.len() > 32 || pass.len() > 63 || (!pass.is_empty() && pass.len() < 8) {
                        return json(400, serde_json::json!({"error": "ssid 1-32 chars, password empty or 8-63 chars"}));
                    }
                    if n.set_str("ssid", ssid).is_err() || n.set_str("pass", pass).is_err() {
                        return json(500, serde_json::json!({"error": "NVS write failed"}));
                    }
                }
                drop(n);
                reboot_later(shared.clone());
                json(202, serde_json::json!({"ok": true, "rebooting": true}))
            }
            ("GET", "/api/system") => {
                let (free, min, largest) = unsafe {
                    use esp_idf_svc::sys::*;
                    (esp_get_free_heap_size(), esp_get_minimum_free_heap_size(), heap_caps_get_largest_free_block(MALLOC_CAP_8BIT))
                };
                json(
                    200,
                    serde_json::json!({
                        "heap_free": free,
                        "heap_min_free": min,
                        "heap_largest_block": largest,
                        "ntp_requests": stratumzero_services::ntp::REQUESTS.load(std::sync::atomic::Ordering::Relaxed),
                        "ntp_replies": stratumzero_services::ntp::REPLIES.load(std::sync::atomic::Ordering::Relaxed),
                        "idf": "v5.5.5",
                        "chip": option_env!("MCU").unwrap_or("esp32s2"),
                        "simulated_board": cfg!(feature = "sim"),
                    }),
                )
            }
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
fn reboot_later(shared: Arc<Shared>) {
    shared.lock().requests.shutdown = true;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(800));
        unsafe { esp_restart() };
    });
}
