//! Host simulator: runs the complete application (stratumzero-core + stratumzero-services)
//! on Linux against the simulated board, serving the same web UI, JSON API,
//! SSE stream and NTP server as the device. Useful for API development, the
//! smoke test and as a reference for the emulator build.
//!
//! ```text
//! stratumzero-sim [--http 8080] [--ntp 12300] [--warmup-s 10] [--trigger-ms 2300|0]
//!          [--acquire-ms 3000] [--no-loopback] [--ppb 37]
//! ```

use stratumzero_core::app::{App, AppConfig};
use stratumzero_core::gpstime::{GPS_EPOCH_UNIX_S, NS_PER_S};
use stratumzero_core::power;
use stratumzero_core::sim::{SimBoard, SimConfig};
use stratumzero_services::{http, ntp, runtime, Shared};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

static START: OnceLock<Instant> = OnceLock::new();

fn now_us() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

fn arg<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("stratumzero-sim [--http 8080] [--ntp 12300] [--warmup-s 10] [--trigger-ms 2300|0] [--acquire-ms 3000] [--no-loopback] [--ppb 37]");
        return;
    }
    let http_port: u16 = arg(&args, "--http", 8080);
    let ntp_port: u16 = arg(&args, "--ntp", 12300);
    let warmup_s: u64 = arg(&args, "--warmup-s", 10);
    let trigger_ms: u64 = arg(&args, "--trigger-ms", 2300);
    let acquire_ms: u64 = arg(&args, "--acquire-ms", 3000);
    let ppb: f64 = arg(&args, "--ppb", 37.0);
    let loopback = !args.iter().any(|a| a == "--no-loopback");

    START.get_or_init(Instant::now);
    let unix_ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as i64;
    let leap = 18i8;
    let sim = SimConfig {
        gps_ns_at_boot: unix_ns - GPS_EPOCH_UNIX_S * NS_PER_S + leap as i64 * NS_PER_S,
        leap_s: leap,
        ocxo_ppb: ppb,
        gps_acquire_ms: acquire_ms,
        trigger_period_ms: (trigger_ms > 0).then_some(trigger_ms),
        loopback,
        ..Default::default()
    };
    let cfg = AppConfig {
        power: power::Config { ocxo_warmup_ms: warmup_s * 1000, ..Default::default() },
        fw_version: concat!("stratumzero-sim ", env!("CARGO_PKG_VERSION")),
        hw_tag: "host-simulator",
        simulated: true,
        ..Default::default()
    };
    let mut app = App::new(cfg);
    app.net_line = format!("sim http:{http_port} ntp:{ntp_port}");
    let shared = Arc::new(Shared::new(app, now_us));

    let s = shared.clone();
    std::thread::spawn(move || {
        if let Err(e) = ntp::serve(s, ntp_port) {
            eprintln!("NTP server failed: {e}");
        }
    });
    let s = shared.clone();
    std::thread::spawn(move || {
        let cfg = http::Config { port: http_port, max_connections: 16, queue: 4, max_streams: 4, thread_stack: 256 * 1024, extra: None, upload: None, name_worker: None };
        if let Err(e) = http::serve(s, cfg) {
            eprintln!("HTTP server failed: {e}");
            std::process::exit(1);
        }
    });
    eprintln!("stratumzero-sim: web UI http://127.0.0.1:{http_port}/  NTP udp/{ntp_port}  (warmup {warmup_s} s)");
    let mut board = SimBoard::new(sim);
    runtime::run(shared, &mut board, 10, |b, now| b.advance(now));
}
