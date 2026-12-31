//! StratumZero firmware, ESP32-S2FH4 + iCE40UP5K module v1.
//!
//! Threads:
//! - main: BOOT_SAFE pin latch, then the 10 ms control loop (`stratumzero_services::runtime`)
//!   which owns every bus (FPGA SPI, PD/OLED I2C, GPS UART, ADC);
//! - wifi: STA / fallback AP management;
//! - http: web UI + JSON API + SSE (bounded worker threads);
//! - ntp: UDP/123 server.
//!
//! `--features sim` replaces the carrier with the simulated board so the same
//! firmware runs in the Espressif emulator (ESP32-S3 target) without hardware.

#[cfg(not(feature = "sim"))]
mod board;
mod cal;
mod coredump;
#[cfg(not(feature = "sim"))]
mod diag;
mod disp;
mod ota;
mod stats;
mod wifi;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use stratumzero_core::app::{App, AppConfig};
use stratumzero_core::display::DisplaySettings;
use stratumzero_core::power;
use stratumzero_core::timemodel;
use stratumzero_services::{http, ntp, runtime, Shared};
use std::sync::Arc;

/// FPGA image for this application build (see build.rs; may be an empty placeholder).
static BITSTREAM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/top.bin"));

fn now_us() -> u64 {
    unsafe { esp_idf_svc::sys::esp_timer_get_time() as u64 }
}

/// Name the next pthread's FreeRTOS task (std's Builder::name does not reach it, so
/// /api/system's task snapshot showed every Rust thread as "pthread"). `None` restores
/// the default configuration.
fn task_name(name: Option<&'static core::ffi::CStr>) {
    use esp_idf_svc::hal::task::thread::ThreadSpawnConfiguration;
    let cfg = ThreadSpawnConfiguration { name, ..Default::default() };
    if let Err(e) = cfg.set() {
        log::warn!("task name: {e}");
    }
}

fn spawn(name: &'static core::ffi::CStr, stack: usize, f: impl FnOnce() + Send + 'static) {
    task_name(Some(name));
    let r = std::thread::Builder::new().name(name.to_string_lossy().into_owned()).stack_size(stack).spawn(f);
    task_name(None);
    if let Err(e) = r {
        log::error!("spawn {name:?}: {e}");
    }
}

#[cfg(esp32s2)]
extern "C" {
    fn rom_usb_cdc_set_descriptor_patch();
}

fn main() {
    esp_idf_svc::sys::link_patches();
    // USB console descriptors. The 2nd-stage bootloader points the ROM's
    // `rom_usb_curr_desc` at a descriptor table in its own DRAM, which the app
    // then reclaims as heap; esp_usb_console_init never re-points it. Once heap
    // use reaches that region, enumeration reads garbage and the ROM USB ISR
    // faults (LoadProhibited in usb_dc_ep_write). Re-point it at the app's copy.
    // Upstream: espressif/esp-idf#18841, fixed on master by 6081ffba84 (not in v5.5.5);
    // drop this once ESP_IDF_VERSION includes it.
    #[cfg(esp32s2)]
    unsafe {
        rom_usb_cdc_set_descriptor_patch();
    }
    // BOOT_SAFE first: enables low, FPGA in reset, GPS TX and display bus hi-Z.
    #[cfg(not(feature = "sim"))]
    let mut hw = board::EspBoard::new();
    esp_idf_svc::log::EspLogger::initialize_default();
    log::info!("stratumzero firmware {} ({}) bitstream {} bytes from {}", env!("CARGO_PKG_VERSION"), env!("SZ_GIT"), BITSTREAM.len(), env!("SZ_BITSTREAM_SOURCE"));
    if cfg!(feature = "sim") {
        log::warn!("SIMULATED HARDWARE BUILD: carrier GPIOs are not driven");
    }
    if cfg!(feature = "bench") {
        log::warn!("BENCH BUILD: HFOSC timebase (no OCXO), PD >= 1.5 A accepted, 1.0 A limit; not a time reference");
    }

    let peripherals = Peripherals::take().expect("peripherals");
    let sysloop = EspSystemEventLoop::take().expect("event loop");
    let nvs_part = EspDefaultNvsPartition::take().expect("nvs");
    let nvs = wifi::open_nvs(nvs_part.clone());
    let cal_nvs = cal::open_nvs(nvs_part.clone());
    let disp_nvs = disp::open_nvs(nvs_part.clone());
    let (calibration, calibration_persisted) = cal::load(&cal_nvs);
    log::info!(
        "calibration: {:?} persisted={} serial={} ant={}ns led={}/{}ns out={}ns in={}ns",
        calibration.source,
        calibration_persisted,
        calibration.unit_serial.as_str(),
        calibration.ant_cable_delay_ns,
        calibration.led_ton_ns,
        calibration.led_toff_ns,
        calibration.trig_out_delay_ns,
        calibration.trig_in_delay_ns,
    );
    let (tz_mode, utc_offset_min) = disp::load(&disp_nvs);
    let display = DisplaySettings { tz_mode, utc_offset_min, ..Default::default() };
    log::info!("display tz: {:?} offset={} min ({})", display.tz_mode, display.utc_offset_min, display.tz_label());

    let cfg = AppConfig {
        power: power::Config {
            ocxo_warmup_ms: if cfg!(feature = "sim") { 10_000 } else if cfg!(feature = "bench") { 2_000 } else { 180_000 },
            // Bring-up diagnostic: SZ_OCXO_TIMEOUT_MS at build holds OCXO_EN on that long
            // without a clock (default 2 s), so TP8/TP6 can be probed with a meter.
            ocxo_clock_timeout_ms: option_env!("SZ_OCXO_TIMEOUT_MS").and_then(|v| v.parse().ok()).unwrap_or(power::Config::default().ocxo_clock_timeout_ms),
            ..Default::default()
        },
        // The bench timebase (FPGA HFOSC, spec +-10 %) measured +594 ppm on the first
        // carrier; the 100 ppm interval tolerance meant for the OCXO rejected every PPS.
        time: if cfg!(feature = "bench") { timemodel::Config { tol_ppm: 20_000.0, ..Default::default() } } else { Default::default() },
        bench: cfg!(feature = "bench"),
        pd_min_ma: 1500,
        // The literal ends in a NUL so tools reading the image (sz-update) can tell where the
        // version stops; without it the linker ran the next string straight on.
        fw_version: concat!("stratumzero-device ", env!("CARGO_PKG_VERSION"), "+", env!("SZ_GIT"), "\0").trim_end_matches('\0'),
        hw_tag: if cfg!(feature = "sim") { "simulated (emulator)" } else { "gps-calibrator-rfc-v1 / ESP32-S2FH4+iCE40UP5K v1" },
        bitstream: BITSTREAM,
        simulated: cfg!(feature = "sim"),
        // Sized for 320 KB SRAM without PSRAM; rings are allocated in full at boot (see
        // /api/system "buffers"). The carrier idles at ~25 KB free heap, so these were
        // cut from 192 / 96 / 300 once PPS was seen filling them (README memory budget).
        events_cap: 96,
        timemarks_cap: 64,
        session_cap: 128,
        raw_cap: 12,
        calibration,
        calibration_persisted,
        display,
        ..Default::default()
    };
    let shared = Arc::new(Shared::new(App::new(cfg), now_us));

    // Wi-Fi driver first: it initialises esp-netif/lwIP, which the servers need.
    if let Some(w) = wifi::init(peripherals.modem, sysloop, nvs_part) {
        let (s, n) = (shared.clone(), nvs.clone());
        spawn(c"wifi", 8 * 1024, move || wifi::run(w, n, s));
    } else {
        unsafe {
            esp_idf_svc::sys::esp_netif_init();
        }
    }
    {
        let s = shared.clone();
        let extra = wifi::api(nvs.clone(), cal_nvs.clone(), disp_nvs.clone(), shared.clone());
        let upload = ota::upload(shared.clone());
        #[cfg(not(feature = "sim"))]
        diag::autostart(shared.clone());
        #[cfg(not(feature = "sim"))]
        diag::autostart_poweron(shared.clone());
        #[cfg(not(feature = "sim"))]
        diag::autostart_toggle(shared.clone());
        // accept thread only accepts and hands off (or writes a short 503)
        spawn(c"http", 4 * 1024, move || {
            // 2 pool workers, stacks allocated here at boot (see http::serve). The UI's event
            // stream holds one while the page is open; the 2-deep queue lets its overlapping
            // fetches wait instead of getting 503. A third worker ran the heap to ~1.8 KB under
            // load and wedged lwIP (no ping, no watchdog reset; 2026-11-01). 8 KB stacks:
            // measured peak use is ~3.9 KB (6-way burst; OTA ~4 KB).
            const WORKER_NAMES: [&core::ffi::CStr; 4] = [c"http-w0", c"http-w1", c"http-w2", c"http-w3"];
            let name_worker: http::NameWorker = std::sync::Arc::new(|n| task_name(n.and_then(|i| WORKER_NAMES.get(i).copied())));
            let cfg = http::Config { port: 80, max_connections: 2, queue: 2, max_streams: 1, thread_stack: 8 * 1024, extra: Some(extra), upload: Some(upload), name_worker: Some(name_worker) };
            if let Err(e) = http::serve(s, cfg) {
                log::error!("http: {e}");
            }
        });
    }
    {
        let s = shared.clone();
        spawn(c"ntp", 6 * 1024, move || {
            if let Err(e) = ntp::serve(s, 123) {
                log::error!("ntp: {e}");
            }
        });
    }
    {
        // heap telemetry once a minute
        spawn(c"mon", 3 * 1024, || loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            let (free, min) = unsafe { (esp_idf_svc::sys::esp_get_free_heap_size(), esp_idf_svc::sys::esp_get_minimum_free_heap_size()) };
            log::info!("heap free {free} min {min}");
        });
    }

    #[cfg(not(feature = "sim"))]
    runtime::run(shared, &mut hw, 10, |_, _| {});

    #[cfg(feature = "sim")]
    {
        use stratumzero_core::gpstime::{GPS_EPOCH_UNIX_S, NS_PER_S};
        use stratumzero_core::sim::{SimBoard, SimConfig};
        let build_unix: i64 = env!("SZ_BUILD_UNIX").parse().unwrap_or(1_792_000_000);
        let sim = SimConfig { gps_ns_at_boot: (build_unix - GPS_EPOCH_UNIX_S + 18) * NS_PER_S, ..Default::default() };
        let mut board = SimBoard::new(sim);
        runtime::run(shared, &mut board, 10, |b, now| b.advance(now));
    }
}
