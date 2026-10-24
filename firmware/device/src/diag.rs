//! Bring-up diagnostic: cycle the OCXO on/off while everything else stays as it is,
//! and record the station's RSSI per phase. Used to show that a running OCXO degrades
//! Wi-Fi on the first carrier (2026-10-23).
//!
//! `POST /api/diag/ocxo_cycle {"period_s":30,"phases":8,"start_on":false}` starts it on
//! the device's own schedule, so it doesn't depend on commands getting through while
//! Wi-Fi is degraded. `GET /api/diag/ocxo_cycle` returns the schedule and per-phase
//! stats. The OCXO is left OFF when the run ends unless `"end_on":true`.

use esp_idf_svc::sys::{esp_timer_get_time, esp_wifi_sta_get_ap_info, wifi_ap_record_t, ESP_OK};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use stratumzero_core::api::Response;
use stratumzero_services::Shared;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Phase {
    pub index: usize,
    pub ocxo_on: bool,
    pub start_uptime_s: f64,
    pub end_uptime_s: Option<f64>,
    pub rssi_samples: u32,
    pub rssi_failures: u32,
    pub rssi_min: Option<i8>,
    pub rssi_max: Option<i8>,
    pub rssi_mean: Option<f64>,
    #[serde(skip)]
    rssi_sum: i64,
    /// Counter deltas over the phase: an interrupt storm or a stalled control loop shows here.
    pub pps_isr: u32,
    pub trig_isr: u32,
    pub loops: u64,
    pub fpga_records: u64,
    pub max_loop_us: u64,
}

#[derive(Clone, Copy)]
struct Counters {
    pps_isr: u32,
    trig_isr: u32,
    loops: u64,
    records: u64,
}

fn counters(shared: &Shared) -> Counters {
    let a = shared.lock();
    Counters { pps_isr: a.pps_isr.0, trig_isr: a.trig_isr.0, loops: a.loops, records: a.fpga.records }
}

#[derive(Debug, Default, Serialize)]
struct Run {
    period_s: u64,
    phases_planned: usize,
    end_on: bool,
    started_uptime_s: f64,
    done: bool,
    phases: Vec<Phase>,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

fn uptime_s() -> f64 {
    unsafe { esp_timer_get_time() as f64 / 1e6 }
}

fn rssi() -> Option<i8> {
    let mut ap: wifi_ap_record_t = unsafe { core::mem::zeroed() };
    (unsafe { esp_wifi_sta_get_ap_info(&mut ap) } == ESP_OK).then_some(ap.rssi)
}

fn json(status: u16, v: serde_json::Value) -> Response {
    Response { status, content_type: "application/json", body: v.to_string() }
}

pub fn start(shared: Arc<Shared>, body: &[u8]) -> Response {
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let period_s = v.get("period_s").and_then(|x| x.as_u64()).unwrap_or(30).clamp(5, 600);
    let phases = v.get("phases").and_then(|x| x.as_u64()).unwrap_or(8).clamp(1, 40) as usize;
    let start_on = v.get("start_on").and_then(|x| x.as_bool()).unwrap_or(false);
    // end with the OCXO off by default, so the results can be read over a clean link
    let end_on = v.get("end_on").and_then(|x| x.as_bool()).unwrap_or(false);
    run(shared, period_s, phases, start_on, end_on, false)
}

/// `SZ_DIAG_AUTOCYCLE="period_s,phases"` at build: run a cycle once the sequencer first
/// asks for the OCXO, ending with it off (for when the link is too degraded to send the
/// start command).
pub fn autostart(shared: Arc<Shared>) {
    let Some(spec) = option_env!("SZ_DIAG_AUTOCYCLE") else { return };
    let mut it = spec.split(',').map(|x| x.trim().parse::<u64>().ok());
    let (Some(Some(period_s)), Some(Some(phases))) = (it.next(), it.next()) else { return };
    let _ = std::thread::Builder::new().name("diag-auto".into()).stack_size(3072).spawn(move || {
        while !shared.lock().outputs.ocxo_en {
            std::thread::sleep(Duration::from_millis(200));
        }
        log::warn!("diag: autocycle {period_s} s x {phases} (SZ_DIAG_AUTOCYCLE)");
        let _ = run(shared, period_s.clamp(5, 600), (phases as usize).clamp(1, 40), false, false, true);
    });
}

fn run(shared: Arc<Shared>, period_s: u64, phases: usize, start_on: bool, end_on: bool, auto: bool) -> Response {
    let _ = auto;
    if BUSY.swap(true, Ordering::SeqCst) {
        return json(409, serde_json::json!({"error": "a cycle is already running"}));
    }
    let t0 = uptime_s();
    *RUN.lock().unwrap() = Some(Run { period_s, phases_planned: phases, end_on, started_uptime_s: t0, done: false, phases: Vec::with_capacity(phases) });
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("diag".into()).stack_size(4096).spawn(move || {
        for k in 0..phases {
            let on = start_on ^ (k % 2 == 1);
            s.lock().diag_ocxo_off = !on;
            let c0 = counters(&s);
            s.lock().max_loop_us = 0;
            if let Some(r) = RUN.lock().unwrap().as_mut() {
                r.phases.push(Phase { index: k, ocxo_on: on, start_uptime_s: uptime_s(), ..Default::default() });
            }
            let phase_end = t0 + (k + 1) as f64 * period_s as f64;
            while uptime_s() < phase_end {
                std::thread::sleep(Duration::from_millis(1000));
                let sample = rssi();
                if let Some(p) = RUN.lock().unwrap().as_mut().and_then(|r| r.phases.last_mut()) {
                    match sample {
                        Some(x) => {
                            p.rssi_samples += 1;
                            p.rssi_sum += x as i64;
                            p.rssi_min = Some(p.rssi_min.map_or(x, |m| m.min(x)));
                            p.rssi_max = Some(p.rssi_max.map_or(x, |m| m.max(x)));
                            p.rssi_mean = Some(p.rssi_sum as f64 / p.rssi_samples as f64);
                        }
                        None => p.rssi_failures += 1,
                    }
                }
            }
            let c1 = counters(&s);
            let max_loop = s.lock().max_loop_us;
            if let Some(p) = RUN.lock().unwrap().as_mut().and_then(|r| r.phases.last_mut()) {
                p.end_uptime_s = Some(uptime_s());
                p.pps_isr = c1.pps_isr.wrapping_sub(c0.pps_isr);
                p.trig_isr = c1.trig_isr.wrapping_sub(c0.trig_isr);
                p.loops = c1.loops - c0.loops;
                p.fpga_records = c1.records - c0.records;
                p.max_loop_us = max_loop;
            }
        }
        s.lock().diag_ocxo_off = !end_on;
        if let Some(r) = RUN.lock().unwrap().as_mut() {
            r.done = true;
        }
        BUSY.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
        return json(503, serde_json::json!({"error": "could not start the diagnostic thread"}));
    }
    json(202, serde_json::json!({"ok": true, "started_uptime_s": t0, "period_s": period_s, "phases": phases, "start_on": start_on, "end_on": end_on}))
}

pub fn report() -> Response {
    let r = RUN.lock().unwrap();
    match r.as_ref() {
        Some(r) => json(200, serde_json::to_value(r).unwrap_or_default()),
        None => json(404, serde_json::json!({"error": "no cycle run since boot"})),
    }
}

// ---------------------------------------------------------------- OCXO power-on edge

/// One sample of the OCXO power-on experiment, packed to 4 bytes: time in 10 ms units
/// after the enable edge, current in mA with bit 15 = FPGA `ocxo_ok` (0x7FFF = no reading).
/// Buffers are tiny on purpose: 16 KB of samples left no heap for HTTP worker stacks.
#[derive(Clone, Copy)]
struct Sample {
    t10: u16,
    ma_ok: u16,
}

/// One device-side ping to the gateway: time in 10 ms units relative to the edge plus
/// 1000 (so the 4 s pre-edge window fits in a u16), RTT in ms (0xFFFF = timeout).
#[derive(Clone, Copy)]
struct Ping {
    t10: u16,
    rtt_ms: u16,
}

const PING_T_OFFSET: i64 = 1000; // 10 s in 10 ms units
const NO_MA: u16 = 0x7FFF;

#[derive(Default)]
struct PowerOn {
    off_s: u64,
    on_s: u64,
    edge_uptime_s: f64,
    first_ocxo_ok_ms: Option<i32>,
    done: bool,
    error: Option<String>,
    samples: Vec<Sample>,
    pings: Vec<Ping>,
}

static POWERON: Mutex<Option<PowerOn>> = Mutex::new(None);
const CHUNK_LINES: usize = 150;

fn gateway() -> Option<esp_idf_svc::ipv4::Ipv4Addr> {
    use esp_idf_svc::sys::*;
    unsafe {
        let nif = esp_netif_get_handle_from_ifkey(c"WIFI_STA_DEF".as_ptr());
        if nif.is_null() {
            return None;
        }
        let mut info: esp_netif_ip_info_t = core::mem::zeroed();
        (esp_netif_get_ip_info(nif, &mut info) == ESP_OK && info.gw.addr != 0).then(|| esp_idf_svc::ipv4::Ipv4Addr::from(u32::from_be(info.gw.addr)))
    }
}

fn ping_window(gw: esp_idf_svc::ipv4::Ipv4Addr, edge_us: i64, count: u32, interval_ms: u64, out: &Mutex<Option<PowerOn>>) {
    let conf = esp_idf_svc::ping::Configuration { count, interval: Duration::from_millis(interval_ms), timeout: Duration::from_millis(200), data_size: 32, tos: 0 };
    let mut p = esp_idf_svc::ping::EspPing::default();
    let _ = p.ping_details(gw, &conf, |_, reply| {
        let t_ms = ((unsafe { esp_timer_get_time() } - edge_us) / 1000) as i32;
        let rtt_ms = match reply {
            esp_idf_svc::ping::Reply::Success(i) => i.elapsed_time.as_millis().min(30_000) as i16,
            esp_idf_svc::ping::Reply::Timeout => -1,
        };
        if let Some(r) = out.lock().unwrap().as_mut() {
            if r.pings.len() < r.pings.capacity() {
                let t10 = (t_ms as i64 / 10 + PING_T_OFFSET).clamp(0, u16::MAX as i64) as u16;
                r.pings.push(Ping { t10, rtt_ms: if rtt_ms < 0 { u16::MAX } else { rtt_ms as u16 } });
            }
        }
    });
}

/// Hold the OCXO off for `off_s` (cool-down, clean link), then release it and record the
/// switched current, FPGA `ocxo_ok` and device-side gateway pings against the enable
/// edge for `on_s`. Ends with the OCXO off again.
fn poweron_run(shared: Arc<Shared>, off_s: u64, on_s: u64) {
    let fail = |e: &str| {
        if let Some(r) = POWERON.lock().unwrap().as_mut() {
            r.error = Some(e.into());
            r.done = true;
        }
        BUSY.store(false, Ordering::SeqCst);
    };
    {
        let mut a = shared.lock();
        a.diag_ocxo_off = true;
        a.display.mode = stratumzero_core::fpga::DisplayMode::Blank; // LEDs off throughout
    }
    *POWERON.lock().unwrap() = Some(PowerOn { off_s, on_s, ..Default::default() });
    // cool-down / quiet baseline, minus the 4 s ping window; HTTP stays usable meanwhile.
    // (The autostart fires before the station has an IP, so look the gateway up after.)
    std::thread::sleep(Duration::from_secs(off_s.saturating_sub(4).max(1)));
    let mut gw = gateway();
    for _ in 0..60 {
        if gw.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        gw = gateway();
    }
    let Some(gw) = gw else { return fail("no station gateway") };
    {
        // reserve only now: 10 ms for 3 s, then 250 ms; pings 20 ms x 4 s before, 20 ms x 3 s after, then 200 ms
        let n_samples = 300 + (on_s.saturating_sub(3) * 4) as usize + 8;
        let n_pings = 200 + 150 + (on_s.saturating_sub(3) * 5) as usize + 20;
        let mut g = POWERON.lock().unwrap();
        let r = g.as_mut().expect("set above");
        if r.samples.try_reserve_exact(n_samples).is_err() || r.pings.try_reserve_exact(n_pings).is_err() {
            drop(g);
            return fail("could not reserve sample buffers");
        }
    }
    shared.lock().adc_fast = true;
    let pre_start = unsafe { esp_timer_get_time() };
    let edge_guess = pre_start + 4_000_000;
    ping_window(gw, edge_guess, 200, 20, &POWERON);
    // EDGE: let the sequencer's OCXO_EN through
    let edge_us = unsafe { esp_timer_get_time() };
    shared.lock().diag_ocxo_off = false;
    {
        // re-base the pre-edge pings on the actual edge time
        let shift = ((edge_us - edge_guess) / 1000) as i32;
        if let Some(r) = POWERON.lock().unwrap().as_mut() {
            r.edge_uptime_s = edge_us as f64 / 1e6;
            for p in r.pings.iter_mut() {
                p.t10 = (p.t10 as i64 - shift as i64 / 10).clamp(0, u16::MAX as i64) as u16;
            }
        }
    }
    let sampler = {
        let s = shared.clone();
        std::thread::Builder::new().name("diag-adc".into()).stack_size(3072).spawn(move || {
            loop {
                let now = unsafe { esp_timer_get_time() };
                let t_ms = ((now - edge_us) / 1000) as i32;
                if t_ms > (on_s * 1000) as i32 {
                    break;
                }
                let (ma, ok) = {
                    let a = s.lock();
                    (a.current_a.map(|x| (x * 1000.0).round() as i16).unwrap_or(i16::MIN), a.fpga.status.ocxo_ok)
                };
                if let Some(r) = POWERON.lock().unwrap().as_mut() {
                    if ok && r.first_ocxo_ok_ms.is_none() {
                        r.first_ocxo_ok_ms = Some(t_ms);
                    }
                    if r.samples.len() < r.samples.capacity() {
                        let m = if ma == i16::MIN { NO_MA } else { ma.clamp(0, 0x7FFE) as u16 };
                        r.samples.push(Sample { t10: (t_ms / 10).clamp(0, u16::MAX as i32) as u16, ma_ok: m | if ok { 0x8000 } else { 0 } });
                    }
                }
                std::thread::sleep(Duration::from_millis(if t_ms < 3000 { 10 } else { 250 }));
            }
        })
    };
    ping_window(gw, edge_us, 150, 20, &POWERON);
    shared.lock().adc_fast = false;
    let remaining_ms = (on_s * 1000).saturating_sub(((unsafe { esp_timer_get_time() } - edge_us) / 1000) as u64);
    ping_window(gw, edge_us, (remaining_ms / 200) as u32, 200, &POWERON);
    if let Ok(h) = sampler {
        let _ = h.join();
    }
    shared.lock().diag_ocxo_off = true; // leave it off so the results can be read
    if let Some(r) = POWERON.lock().unwrap().as_mut() {
        r.done = true;
    }
    BUSY.store(false, Ordering::SeqCst);
}

pub fn poweron_start(shared: Arc<Shared>, body: &[u8]) -> Response {
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let off_s = v.get("off_s").and_then(|x| x.as_u64()).unwrap_or(120).clamp(5, 1800);
    let on_s = v.get("on_s").and_then(|x| x.as_u64()).unwrap_or(60).clamp(8, 300);
    if BUSY.swap(true, Ordering::SeqCst) {
        return json(409, serde_json::json!({"error": "a diagnostic is already running"}));
    }
    let s = shared.clone();
    if std::thread::Builder::new().name("diag-pon".into()).stack_size(4096).spawn(move || poweron_run(s, off_s, on_s)).is_err() {
        BUSY.store(false, Ordering::SeqCst);
        return json(503, serde_json::json!({"error": "could not start the diagnostic thread"}));
    }
    json(202, serde_json::json!({"ok": true, "off_s": off_s, "on_s": on_s}))
}

/// `SZ_DIAG_AUTOPOWERON="off_s,on_s"` at build: run the power-on experiment once the
/// sequencer first asks for the OCXO.
pub fn autostart_poweron(shared: Arc<Shared>) {
    let Some(spec) = option_env!("SZ_DIAG_AUTOPOWERON") else { return };
    let mut it = spec.split(',').map(|x| x.trim().parse::<u64>().ok());
    let (Some(Some(off_s)), Some(Some(on_s))) = (it.next(), it.next()) else { return };
    let _ = std::thread::Builder::new().name("diag-auto".into()).stack_size(3072).spawn(move || {
        // hold the OCXO off from the moment the sequencer would first enable it
        loop {
            {
                let mut a = shared.lock();
                if a.outputs.ocxo_en || matches!(a.seq.state, stratumzero_core::power::State::GpsOn) {
                    a.diag_ocxo_off = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        log::warn!("diag: auto power-on experiment off {off_s} s, on {on_s} s (SZ_DIAG_AUTOPOWERON)");
        let _ = poweron_start(shared, format!("{{\"off_s\":{off_s},\"on_s\":{on_s}}}").as_bytes());
    });
}

pub fn poweron_report() -> Response {
    let r = POWERON.lock().unwrap();
    let Some(r) = r.as_ref() else { return json(404, serde_json::json!({"error": "no power-on run since boot"})) };
    json(
        200,
        serde_json::json!({
            "done": r.done, "error": r.error, "off_s": r.off_s, "on_s": r.on_s, "edge_uptime_s": r.edge_uptime_s,
            "first_ocxo_ok_ms": r.first_ocxo_ok_ms, "samples": r.samples.len(), "pings": r.pings.len(),
            "chunk_lines": CHUNK_LINES,
            "samples_chunks": r.samples.len().div_ceil(CHUNK_LINES), "pings_chunks": r.pings.len().div_ceil(CHUNK_LINES),
        }),
    )
}

/// `/api/diag/ocxo_poweron/samples/<n>` or `/pings/<n>`: CSV, `CHUNK_LINES` rows per chunk.
pub fn poweron_chunk(path: &str) -> Option<Response> {
    let rest = path.strip_prefix("/api/diag/ocxo_poweron/")?;
    let (kind, n) = rest.split_once('/')?;
    let n: usize = n.parse().ok()?;
    let r = POWERON.lock().unwrap();
    let r = r.as_ref()?;
    let mut s = String::with_capacity(CHUNK_LINES * 20);
    match kind {
        "samples" => {
            s.push_str("t_ms,current_ma,ocxo_ok\n");
            for x in r.samples.iter().skip(n * CHUNK_LINES).take(CHUNK_LINES) {
                let ma = x.ma_ok & 0x7FFF;
                s.push_str(&format!("{},{},{}\n", x.t10 as u32 * 10, if ma == NO_MA { String::new() } else { ma.to_string() }, (x.ma_ok >> 15) as u8));
            }
        }
        "pings" => {
            s.push_str("t_ms,rtt_ms\n");
            for x in r.pings.iter().skip(n * CHUNK_LINES).take(CHUNK_LINES) {
                let t_ms = (x.t10 as i64 - PING_T_OFFSET) * 10;
                s.push_str(&format!("{},{}\n", t_ms, if x.rtt_ms == u16::MAX { String::new() } else { x.rtt_ms.to_string() }));
            }
        }
        _ => return None,
    }
    Some(Response { status: 200, content_type: "text/csv", body: s })
}
