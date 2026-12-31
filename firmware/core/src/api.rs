//! Transport-independent JSON API. The HTTP server (services crate) parses
//! the request line, locks the [`App`], calls [`handle`] and writes the
//! response; long-polls return [`Outcome::Wait`] and are retried by the
//! transport when `App::data_seq` changes or the wait expires.

use crate::app::{App, TrigOutPlan};
use crate::cal::{CalSource, Calibration, FixedStr};
use crate::display;
use crate::events::{FpgaEvent, TimeMark};
use crate::fpga::{DisplayMode, EventKind};
use crate::gpstime::{self, NS_PER_S};
use crate::power::State;
use crate::session::{Edges, Session};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use serde_json::{json, Value};

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: &'a str,
    pub body: &'a [u8],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

impl Response {
    pub fn json(status: u16, v: &Value) -> Self {
        Response { status, content_type: "application/json", body: serde_json::to_string(v).unwrap_or_default() }
    }
    pub fn err(status: u16, msg: &str) -> Self {
        Self::json(status, &json!({ "error": msg }))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done(Response),
    /// No data yet: wait up to `wait_ms` for `App::data_seq` to change, then retry.
    Wait { wait_ms: u64 },
}

/// Query parameter lookup (no percent-decoding needed for our numeric params).
pub fn param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then_some(v)
    })
}

fn param_u64(query: &str, key: &str) -> Option<u64> {
    param(query, key).and_then(|v| v.parse().ok())
}

/// Per-request page sizes. Responses are built in RAM on a ~25 KB-free heap, so
/// clients page with `since=` / `offset=` cursors instead of asking for everything.
pub const TIMEMARKS_DEFAULT: usize = 16;
pub const TIMEMARKS_MAX: usize = 32;
pub const EVENTS_DEFAULT: usize = 32;
pub const EVENTS_MAX: usize = 48;
pub const SESSION_PAGE_DEFAULT: usize = 32;
pub const SESSION_PAGE_MAX: usize = 48;
pub const MAX_WAIT_MS: u64 = 25_000;

pub fn handle(app: &mut App, now_us: u64, req: &Request, allow_wait: bool) -> Outcome {
    let r = match (req.method, req.path) {
        ("GET", "/api/status") => match status(app, now_us) {
            Some(body) => Response { status: 200, content_type: "application/json", body },
            None => low_memory(),
        },
        ("GET", "/api/time") => Response::json(200, &time(app, now_us)),
        ("GET", "/api/gps") => Response::json(200, &gps(app, now_us)),
        ("GET", "/api/gps/raw") => Response::json(200, &gps_raw(app, req.query)),
        ("POST", "/api/gps/reconfigure") => {
            app.requests.gps_reconfigure = true;
            Response::json(202, &json!({"ok": true}))
        }
        ("GET", "/api/timemarks") => {
            let since = param_u64(req.query, "since").unwrap_or(0);
            let limit = param_u64(req.query, "limit").unwrap_or(TIMEMARKS_DEFAULT as u64).min(TIMEMARKS_MAX as u64) as usize;
            if app.timemarks.iter_since(since).next().is_none() && allow_wait {
                if let Some(w) = param_u64(req.query, "wait") {
                    if w > 0 {
                        return Outcome::Wait { wait_ms: (w * 1000).min(MAX_WAIT_MS) };
                    }
                }
            }
            let Some(mut o) = JsonOut::try_new(512 + limit * 448) else { return Outcome::Done(low_memory()) };
            o.field("next", &app.timemarks.next_seq()).field("first", &app.timemarks.first_seq()).field("evicted", &app.timemarks.evicted).field("join", &app.joiner.stats);
            o.array("timemarks", app.timemarks.iter_since(since).take(limit).map(|(s, m)| timemark_json(app, *s, m)));
            Response { status: 200, content_type: "application/json", body: o.finish() }
        }
        ("GET", "/api/events") => {
            let since = param_u64(req.query, "since").unwrap_or(0);
            let limit = param_u64(req.query, "limit").unwrap_or(EVENTS_DEFAULT as u64).min(EVENTS_MAX as u64) as usize;
            let kind = param(req.query, "type");
            let matching = || app.events.iter_since(since).filter(move |(_, e)| kind.is_none_or(|k| kind_name(e.kind) == k));
            if matching().next().is_none() && allow_wait {
                if let Some(w) = param_u64(req.query, "wait").filter(|w| *w > 0) {
                    return Outcome::Wait { wait_ms: (w * 1000).min(MAX_WAIT_MS) };
                }
            }
            let Some(mut o) = JsonOut::try_new(512 + limit * 320) else { return Outcome::Done(low_memory()) };
            o.field("next", &app.events.next_seq()).field("first", &app.events.first_seq()).field("evicted", &app.events.evicted).field("fifo_overflows", &app.fpga.overflows);
            o.array("events", matching().take(limit).map(|(s, e)| event_json(app, Some(*s), e)));
            Response { status: 200, content_type: "application/json", body: o.finish() }
        }
        ("GET", "/api/trigger/out") => Response::json(200, &trig_out_json(app)),
        ("POST", "/api/trigger/out") | ("DELETE", "/api/trigger/out") => trigger_out(app, now_us, req),
        ("GET", "/api/trigger/in") => Response::json(200, &json!(app.trig_in)),
        ("POST", "/api/trigger/in") => match parse_body(req.body) {
            Ok(b) => {
                if let Some(e) = b.get("enabled").and_then(Value::as_bool) {
                    app.trig_in.enabled = e;
                }
                if let Some(e) = b.get("both_edges").and_then(Value::as_bool) {
                    app.trig_in.both_edges = e;
                }
                Response::json(200, &json!(app.trig_in))
            }
            Err(r) => r,
        },
        ("GET", "/api/display") => Response::json(200, &display_json(app)),
        ("POST", "/api/display") => post_display(app, req),
        ("GET", "/api/calibration") => Response::json(200, &calibration_json(app)),
        ("POST", "/api/calibration") => match apply_calibration_patch(app, req.body) {
            Ok(cal) => {
                app.set_calibration(cal, app.cal_persisted);
                Response::json(200, &calibration_json(app))
            }
            Err(r) => r,
        },
        ("DELETE", "/api/calibration") => {
            app.set_calibration(Calibration::computed_default(), false);
            Response::json(200, &calibration_json(app))
        }
        ("GET", "/api/calibration/session") => {
            let s = match param(req.query, "id").and_then(|v| v.parse::<u32>().ok()) {
                Some(id) => [app.sessions.active.as_ref(), app.sessions.last.as_ref()].into_iter().flatten().find(|s| s.id == id),
                None => app.sessions.active.as_ref().or(app.sessions.last.as_ref()),
            };
            match s {
                Some(s) => {
                    let offset = param_u64(req.query, "offset").unwrap_or(0) as usize;
                    let limit = param_u64(req.query, "limit").unwrap_or(SESSION_PAGE_DEFAULT as u64).min(SESSION_PAGE_MAX as u64) as usize;
                    Response { status: 200, content_type: "application/json", body: session_json(app, s, offset, limit) }
                }
                None => Response::err(404, "no session"),
            }
        }
        ("POST", "/api/calibration/session") => post_session(app, now_us, req),
        ("POST", "/api/power") => match parse_body(req.body) {
            Ok(b) => match b.get("action").and_then(Value::as_str) {
                Some("clear_fault") => {
                    app.requests.clear_fault = true;
                    Response::json(202, &json!({"ok": true}))
                }
                Some("shutdown") => {
                    app.requests.shutdown = true;
                    Response::json(202, &json!({"ok": true}))
                }
                Some("start") => {
                    app.requests.start = true;
                    Response::json(202, &json!({"ok": true}))
                }
                _ => Response::err(400, "action must be clear_fault|shutdown|start"),
            },
            Err(r) => r,
        },
        ("GET", "/api/log") => {
            let lines: Vec<&str> = app.log.iter().take(100).map(|(_, l)| l.as_str()).collect();
            Response::json(200, &json!({ "log": lines, "transitions": app.seq.history }))
        }
        ("GET", "/api/oled") => {
            // One fallibly reserved 8.3 KB output, rows rendered straight into it. Before, 8
            // row Strings plus their concat() needed ~16.5 KB at once and aborted the
            // firmware on the carrier (2026-10-23, rust_oom 8256 B at this line).
            let fb = app.render_oled(now_us);
            let mut body = String::new();
            if body.try_reserve_exact(crate::oled::PAGES * crate::oled::ASCII_ROW_BYTES).is_err() {
                return Outcome::Done(low_memory());
            }
            for r in 0..crate::oled::PAGES {
                fb.row_ascii_into(r, &mut body);
            }
            Response { status: 200, content_type: "text/plain", body }
        }
        (_, p) if p.starts_with("/api/") => Response::err(404, "unknown endpoint"),
        _ => Response::err(404, "not found"),
    };
    Outcome::Done(r)
}

fn parse_body(b: &[u8]) -> Result<Value, Response> {
    if b.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(b).map_err(|_| Response::err(400, "invalid JSON body"))
}

fn kind_name(k: EventKind) -> &'static str {
    match k {
        EventKind::Pps => "pps",
        EventKind::TrigRise => "trig_rise",
        EventKind::TrigFall => "trig_fall",
        EventKind::TrigOut => "trig_out",
        EventKind::Unknown => "unknown",
    }
}

fn state_name(s: State) -> String {
    serde_json::to_value(s).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// Incremental JSON object writer: sections are serialized straight into one
/// pre-sized buffer, so peak heap is that buffer plus one small value, instead of a
/// whole `serde_json::Value` tree plus a doubling output string (which ran the
/// ESP32-S2 out of memory under /api/status polling).
pub struct JsonOut {
    b: Vec<u8>,
    first: Vec<bool>,
}

/// Append `v` as JSON (`null` if it fails to serialize). `serde_json::to_writer`
/// needs std::io, which this no_std crate does not have.
fn put<T: serde::Serialize + ?Sized>(b: &mut Vec<u8>, v: &T) {
    match serde_json::to_vec(v) {
        Ok(x) => b.extend_from_slice(&x),
        Err(_) => b.extend_from_slice(b"null"),
    }
}

impl JsonOut {
    /// `None` if the buffer cannot be reserved: on the ESP32-S2 an infallible 5 KB
    /// allocation on a fragmented heap aborted the firmware (seen under /api/status polling).
    pub fn try_new(cap: usize) -> Option<Self> {
        let mut b = Vec::new();
        b.try_reserve_exact(cap).ok()?;
        b.push(b'{');
        Some(JsonOut { b, first: alloc::vec![true] })
    }
    pub fn key(&mut self, k: &str) {
        let first = self.first.last_mut().expect("open object");
        if !*first {
            self.b.push(b',');
        }
        *first = false;
        put(&mut self.b, k);
        self.b.push(b':');
    }
    pub fn field<T: serde::Serialize + ?Sized>(&mut self, k: &str, v: &T) -> &mut Self {
        self.key(k);
        put(&mut self.b, v);
        self
    }
    pub fn open(&mut self, k: &str) -> &mut Self {
        self.key(k);
        self.b.push(b'{');
        self.first.push(true);
        self
    }
    /// `"k":[v0,v1,...]`, serializing one element at a time.
    pub fn array<T: serde::Serialize>(&mut self, k: &str, items: impl Iterator<Item = T>) -> &mut Self {
        self.key(k);
        self.b.push(b'[');
        for (n, v) in items.enumerate() {
            if n > 0 {
                self.b.push(b',');
            }
            put(&mut self.b, &v);
        }
        self.b.push(b']');
        self
    }
    pub fn close(&mut self) -> &mut Self {
        self.b.push(b'}');
        self.first.pop();
        self
    }
    pub fn finish(mut self) -> String {
        while !self.first.is_empty() {
            self.close();
        }
        // serde_json only emits UTF-8
        String::from_utf8(self.b).unwrap_or_default()
    }
}

/// GET /api/status body.
/// `None` if there is not enough heap to build it right now (the caller answers 503).
pub fn status(app: &App, now_us: u64) -> Option<String> {
    let tn = app.time_now(now_us);
    let mut o = JsonOut::try_new(6 * 1024)?;
    o.field("firmware", app.cfg.fw_version)
        .field("hardware", app.cfg.hw_tag)
        .field("bench", &app.cfg.bench)
        .field("simulated", &app.cfg.simulated)
        .field("uptime_s", &app.uptime_s(now_us))
        .field("state", &state_name(app.seq.state))
        .field("fault", &app.seq.fault)
        .field("blocked", &app.seq.blocked)
        .field("calibrated", &(app.seq.state == State::Run));
    o.key("transitions");
    o.b.push(b'[');
    for (n, t) in app.seq.history.iter().rev().take(12).enumerate() {
        if n > 0 {
            o.b.push(b',');
        }
        put(&mut o.b, t);
    }
    o.b.push(b']');

    o.open("power")
        .field("pd", &app.pd_status)
        .field("pd_readable", &app.pd_readable)
        .field("pd_authorized", &app.pd_q.authorized())
        .field("pd_errors", &app.pd_errors)
        .field("switched_current_a", &app.current_a)
        .field("switched_current_mv", &app.current_mv)
        .field("switched_current_peak_a", &app.current_peak_a)
        .field("enables", &app.outputs)
        .field("diag_ocxo_off", &app.diag_ocxo_off)
        .field("unmeasured", "VBUS, rails and module current are not measured by firmware (TP1-TP6)")
        .field("warmup_elapsed_s", &app.seq.warmup_started_ms.map(|t| (now_us / 1000).saturating_sub(t) as f64 / 1e3))
        .close();

    o.open("fpga")
        .field("ready", &app.fpga.ready)
        .field("load", &app.fpga.load)
        .field("info", &app.fpga.info)
        .field("verify_error", &app.fpga.verify_error)
        .field("comm_ok", &app.fpga.comm_ok)
        .field("comm_errors", &app.fpga.comm_errors)
        .field("status", &app.fpga.status)
        .field("control", &app.fpga.control)
        .field("records", &app.fpga.records)
        .field("fifo_overflows", &app.fpga.overflows)
        .field("pps", &app.fpga.pps)
        .field("trig_count", &app.fpga.trig_count)
        .field("phase_inc", &app.fpga.phase_inc)
        .field("align_preset", &app.fpga.align_preset)
        .field("display_word", &format!("0x{:04x}", app.fpga.display_word))
        .field("bitstream_bytes", &app.cfg.bitstream.len())
        .field("bitstream_crc32", &format!("{:08x}", crate::ice40::crc32(app.cfg.bitstream)))
        .close();

    o.open("gps")
        .field("configured", &app.gps.conf.done())
        .field("config_phase", &app.gps.conf.phase)
        .field("config_failure", &app.gps.conf.failure)
        .field("baud", &app.gps.uart_baud)
        .field("mon_ver", &app.gps.conf.mon_ver)
        .field("fix_type", &app.gps.pvt.map(|p| p.fix_type))
        .field("num_sv", &app.gps.pvt.map(|p| p.num_sv))
        .field("time_valid", &app.gps.pvt.map(|p| p.date_time_valid() && p.fully_resolved()))
        .field("last_rx_age_s", &if app.gps.last_rx_us == 0 { None } else { Some(now_us.saturating_sub(app.gps.last_rx_us) as f64 / 1e6) })
        .field("frames", &app.gps.frames)
        .field("parser", &app.gps.parser.stats)
        .close();

    o.open("time")
        .field("lock", &tn.map(|t| t.lock))
        .field("utc", &tn.and_then(|t| t.utc).map(gpstime::format_rfc3339))
        .field("uncertainty_ns", &tn.map(|t| t.uncertainty_ns))
        .field("leap_seconds", &app.leap.current)
        .field("leap_pending", &app.leap.pending)
        .field("model", &app.tm.stats())
        .field("qualified", &app.tm.qualified())
        .field("mono_map_residual_us", &app.mono.residual_us)
        .close();

    o.field("display", &display_json(app));
    o.open("calibration")
        .field("source", &app.cal.source)
        .field("persisted", &app.cal_persisted)
        .field("unit_serial", &app.cal.unit_serial)
        .field("ant_cable_delay_ns", &app.cal.ant_cable_delay_ns)
        .field("gps_ant_cable_delay_ns", &app.gps.conf.applied_ant_cable_delay_ns())
        .field("led_ton_ns", &app.cal.led_ton_ns)
        .field("led_toff_ns", &app.cal.led_toff_ns)
        .field("trig_out_delay_ns", &app.cal.trig_out_delay_ns)
        .field("trig_in_delay_ns", &app.cal.trig_in_delay_ns)
        .field("display_advance_ns", &app.cal.display_advance_ns(app.tm.nominal_hz()))
        .field("align_preset_supported", &app.align_preset_supported())
        .close();
    o.open("trigger").field("in", &app.trig_in).field("out", &trig_out_json(app)).field("esp_isr_count", &app.trig_isr.0).close();
    o.open("pps_isr").field("count", &app.pps_isr.0).field("last_us", &app.pps_isr.1).close();
    o.field("session", &app.sessions.active.as_ref().map(|s| json!({"id": s.id, "name": s.name, "events": s.events.len()})));
    o.field("network", &app.net_line);
    o.open("loop").field("count", &app.loops).field("max_us", &app.max_loop_us).close();
    Some(o.finish())
}

pub fn low_memory() -> Response {
    Response { status: 503, content_type: "application/json", body: "{\"error\":\"low memory\"}".into() }
}

pub fn time(app: &App, now_us: u64) -> Value {
    match app.time_now(now_us) {
        Some(t) => {
            let (wn, tow_ms, sub) = gpstime::ns_to_week_tow(t.gps_ns);
            json!({
                "valid": t.utc.is_some(),
                "calibrated": app.seq.state == State::Run,
                "utc": t.utc.map(gpstime::format_rfc3339),
                "unix_ns": t.utc.map(|u| u.unix_ns),
                "unix_s": t.utc.map(|u| u.unix_ns as f64 / 1e9),
                "leap_second_now": t.utc.map(|u| u.leap_second),
                "gps_ns": t.gps_ns,
                "gps_week": wn,
                "gps_tow_s": tow_ms as f64 / 1e3 + sub as f64 / 1e9,
                "uncertainty_ns": t.uncertainty_ns,
                "method": t.method,
                "lock": t.lock,
                "leap_seconds": app.leap.current,
                "ntp_leap_indicator": app.leap.ntp_leap_indicator(t.gps_ns),
                "state": state_name(app.seq.state),
                "mono_us": now_us,
            })
        }
        None => json!({ "valid": false, "state": state_name(app.seq.state), "blocked": app.seq.blocked, "mono_us": now_us }),
    }
}

fn gps(app: &App, now_us: u64) -> Value {
    json!({
        "nav_pvt": app.gps.pvt,
        "nav_pvt_age_s": if app.gps.pvt.is_some() { Some(now_us.saturating_sub(app.gps.pvt_rx_us) as f64 / 1e6) } else { None },
        "nav_pvt_utc": app.gps.pvt.map(|p| format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", p.year, p.month, p.day, p.hour, p.min, p.sec)),
        "lat_deg": app.gps.pvt.map(|p| p.lat_e7 as f64 * 1e-7),
        "lon_deg": app.gps.pvt.map(|p| p.lon_e7 as f64 * 1e-7),
        "tim_tp": app.gps.tim_tp,
        "tim_tp_age_s": if app.gps.tim_tp.is_some() { Some(now_us.saturating_sub(app.gps.tim_tp_rx_us) as f64 / 1e6) } else { None },
        "tim_tp_next_pulse_utc": app.gps.tim_tp.and_then(|t| t.pulse_gps_ns()).and_then(|g| app.leap.gps_to_utc(g)).map(gpstime::format_rfc3339),
        "q_err_applied": false,
        "nav_timegps": app.gps.timegps,
        "nav_timeutc": app.gps.timeutc,
        "nav_timels": app.gps.timels,
        "configuration": app.gps.conf,
        "nmea": app.gps.nmea,
        "parser": app.gps.parser.stats,
        "tm2_messages": app.gps.tm2_count,
    })
}

fn gps_raw(app: &App, q: &str) -> Value {
    let since = param_u64(q, "since").unwrap_or(0);
    let v: Vec<Value> = app.gps.raw.since(since, 100).into_iter().map(|(s, r)| json!({"seq": s, "rx_us": r.rx_us, "class": r.class, "id": r.id, "len": r.len, "payload_hex": crate::app::hex(r.bytes())})).collect();
    json!({ "next": app.gps.raw.next_seq(), "frames": v })
}

pub fn event_json(app: &App, seq: Option<u64>, e: &FpgaEvent) -> Value {
    json!({
        "seq": seq,
        "type": kind_name(e.kind),
        "fpga_seq": e.fpga_seq,
        "flags": e.flags,
        "overflow_before": e.flags & 1 != 0,
        "tick": e.tick,
        "pps_count": e.pps_count,
        "gps_ns": e.gps_ns,
        "utc": app.timemark_utc(e.gps_ns),
        "uncertainty_ns": e.uncertainty_ns,
        "method": e.method,
        "final": e.final_time,
        "time_status": if e.gps_ns.is_none() { "relative" } else if e.final_time { "interpolated" } else { "provisional" },
        "drained_us": e.drained_us,
    })
}

pub fn timemark_json(app: &App, seq: u64, m: &TimeMark) -> Value {
    let t = &m.tm2;
    json!({
        "seq": seq,
        "rx_us": m.rx_us,
        "status": m.status,
        "channel": t.ch,
        "flags": t.flags,
        "time_base": t.time_base(),
        "time_valid": t.time_valid(),
        "new_rising": t.new_rising(),
        "new_falling": t.new_falling(),
        "count": t.count,
        "skipped_edges": m.skipped_edges,
        "rising": { "week": t.wn_r, "tow_ms": t.tow_ms_r, "sub_ns": t.tow_sub_ms_r_ns, "gps_ns": m.rising_gps_ns, "utc": app.timemark_utc(m.rising_gps_ns) },
        "falling": { "week": t.wn_f, "tow_ms": t.tow_ms_f, "sub_ns": t.tow_sub_ms_f_ns, "gps_ns": m.falling_gps_ns, "utc": app.timemark_utc(m.falling_gps_ns) },
        "acc_est_ns": t.acc_est_ns,
        "fpga": { "seq": m.fpga_seq, "tick": m.fpga_tick, "gps_ns": m.fpga_gps_ns, "utc": app.timemark_utc(m.fpga_gps_ns), "delta_ns": m.delta_ns },
    })
}

fn trig_out_json(app: &App) -> Value {
    json!({
        "armed": app.trig_out.armed,
        "plan": app.trig_out.plan,
        "at_utc": app.trig_out.plan.and_then(|p| app.timemark_utc(Some(p.at_gps_ns))),
        "pulses_seen": app.trig_out.pulses_seen,
        "last_error": app.trig_out.last_error,
        "fpga_enable": app.fpga.control.trig_out_enable,
    })
}

pub fn display_json(app: &App) -> Value {
    let d = &app.display;
    json!({
        "mode": d.mode,
        "code": d.code,
        "gray_supported": app.gray_supported(),
        "pattern": format!("0x{:04x}", d.pattern),
        "dac_code": d.dac_code,
        "dac_applied": app.dac_applied,
        "dac_errors": app.dac_errors,
        "led_vdd": d.led_vdd(),
        "brightness_pct": display::dac_to_percent(d.dac_code),
        "oled": d.oled_on,
        "oled_contrast": d.oled_contrast,
        "oled_mode": d.oled_mode,
        "pps_align": d.pps_align,
        "tz_mode": d.tz_mode,
        "utc_offset_min": d.utc_offset_min,
        "active_utc_offset_min": d.active_utc_offset_min(),
        "tz_label": d.tz_label(),
        "fpga_display_enabled": app.fpga.control.display_enable,
        "calibrated_display": app.fpga.control.display_enable && app.fpga.control.display_mode == DisplayMode::Time && app.seq.state == State::Run,
        "label": if app.fpga.control.display_enable && app.fpga.control.display_mode != DisplayMode::Time { "UNCALIBRATED TEST PATTERN" } else { "" },
    })
}

/// Parse and validate a `POST /api/display` patch against `app.display` without mutating `app`.
pub fn apply_display_patch(app: &App, body: &[u8]) -> Result<display::DisplaySettings, Response> {
    let b = parse_body(body)?;
    let mut d = app.display;
    if let Some(m) = b.get("mode") {
        match m.as_str().and_then(DisplayMode::parse) {
            Some(m) => d.mode = m,
            None => return Err(Response::err(400, "mode must be blank|time|pattern|walk")),
        }
    }
    if let Some(p) = b.get("pattern") {
        let v = match p {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => u64::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok(),
            _ => None,
        };
        match v.filter(|v| *v <= 0xFFFF) {
            Some(v) => d.pattern = v as u16,
            None => return Err(Response::err(400, "pattern must be 0..=0xFFFF")),
        }
    }
    if let Some(v) = b.get("brightness_pct").and_then(Value::as_f64) {
        d.dac_code = display::percent_to_dac(v);
    }
    if let Some(v) = b.get("dac_code").and_then(Value::as_u64) {
        if v > 4095 {
            return Err(Response::err(400, "dac_code must be 0..=4095"));
        }
        d.dac_code = v as u16;
    }
    if let Some(v) = b.get("led_vdd").and_then(Value::as_f64) {
        if !(2.85..=4.70).contains(&v) {
            return Err(Response::err(400, "led_vdd must be 2.89..4.67 V"));
        }
        d.dac_code = display::led_vdd_to_dac(v);
    }
    if let Some(v) = b.get("oled").and_then(Value::as_bool) {
        d.oled_on = v;
    }
    if let Some(v) = b.get("oled_contrast").and_then(Value::as_u64) {
        d.oled_contrast = v.min(255) as u8;
    }
    if let Some(v) = b.get("code") {
        match v.as_str().and_then(display::LedCode::parse) {
            Some(display::LedCode::Gray) if !app.gray_supported() => return Err(Response::err(409, "this FPGA image has no Gray-code display (needs ABI 1.1)")),
            Some(c) => d.code = c,
            None => return Err(Response::err(400, "code must be \"binary\" or \"gray\"")),
        }
    }
    if let Some(v) = b.get("oled_mode") {
        match v.as_str().and_then(display::OledMode::parse) {
            Some(m) => d.oled_mode = m,
            None => return Err(Response::err(400, "oled_mode must be \"clock\" or \"stack\"")),
        }
    }
    if let Some(v) = b.get("pps_align").and_then(Value::as_bool) {
        d.pps_align = v;
    }
    let has_tz_mode = b.get("tz_mode").is_some();
    if let Some(v) = b.get("utc_offset_min") {
        let Some(off) = v.as_i64().and_then(|n| i16::try_from(n).ok()) else {
            return Err(Response::err(400, "utc_offset_min must be an integer in -720..=840"));
        };
        if !display::UTC_OFFSET_MIN_RANGE.contains(&off) {
            return Err(Response::err(400, "utc_offset_min must be in -720..=840"));
        }
        d.utc_offset_min = off;
        if !has_tz_mode {
            d.tz_mode = if off == 0 { display::TzMode::Utc } else { display::TzMode::Local };
        }
    }
    if let Some(v) = b.get("tz_mode") {
        match v.as_str().and_then(display::TzMode::parse) {
            Some(m) => d.tz_mode = m,
            None => return Err(Response::err(400, "tz_mode must be \"utc\" or \"local\"")),
        }
    }
    Ok(d)
}

fn post_display(app: &mut App, req: &Request) -> Response {
    match apply_display_patch(app, req.body) {
        Ok(d) => {
            app.display = d;
            Response::json(200, &display_json(app))
        }
        Err(r) => r,
    }
}

pub fn calibration_json(app: &App) -> Value {
    let c = &app.cal;
    let hz = app.tm.nominal_hz();
    let preset_supported = app.align_preset_supported();
    let digital_ns = if hz == 0 {
        0.0
    } else {
        crate::cal::PPS_PCB_DELAY_NS + crate::cal::DISPLAY_PIPELINE_TICKS * (1e9 / hz as f64)
    };
    json!({
        "schema_version": c.schema_version,
        "source": c.source,
        "persisted": app.cal_persisted,
        "unit_serial": c.unit_serial,
        "measured_utc": c.measured_utc,
        "notes": c.notes,
        "ant_cable_delay_ns": c.ant_cable_delay_ns,
        "led_ton_ns": c.led_ton_ns,
        "led_toff_ns": c.led_toff_ns,
        "trig_out_delay_ns": c.trig_out_delay_ns,
        "trig_in_delay_ns": c.trig_in_delay_ns,
        "applied": {
            "gps_ant_cable_delay_ns": app.gps.conf.applied_ant_cable_delay_ns(),
            "gps_user_delay_ns": app.gps.conf.applied_user_delay_ns(),
            "gps_config_phase": app.gps.conf.phase,
            "align_preset_supported": preset_supported,
            "align_preset": app.fpga.align_preset,
            "display_advance_ns": if preset_supported { c.display_advance_ns(hz) } else { 0.0 },
            "led_mid_ns": c.led_mid_ns(),
            "expected_led_on_err_ns": if preset_supported { c.expected_led_on_err_ns(hz) } else { digital_ns + c.led_ton_ns as f64 },
            "expected_led_off_err_ns": if preset_supported { c.expected_led_off_err_ns(hz) } else { digital_ns + c.led_toff_ns as f64 },
            "trig_out_delay_ns": c.trig_out_delay_ns,
            "trig_in_delay_ns": c.trig_in_delay_ns,
        }
    })
}

/// Parse a full or partial JSON patch for `POST /api/calibration` and validate it
/// against [`Calibration::validate`]. Used by both [`handle`] and the device HTTP
/// wrapper (which persists the validated struct to NVS before committing).
pub fn apply_calibration_patch(app: &App, body: &[u8]) -> Result<Calibration, Response> {
    let b = parse_body(body)?;
    let Value::Object(obj) = &b else {
        return Err(Response::err(400, "calibration body must be a JSON object"));
    };
    let mut cal = app.cal;
    if let Some(v) = obj.get("schema_version") {
        let Some(ver) = v.as_u64() else {
            return Err(Response::err(400, "schema_version must be an integer"));
        };
        if ver != crate::cal::SCHEMA_VERSION as u64 {
            return Err(Response::err(400, "unsupported calibration schema_version"));
        }
        cal.schema_version = ver as u16;
    }
    if let Some(v) = obj.get("ant_cable_delay_ns") {
        let Some(n) = v.as_i64().and_then(|x| i16::try_from(x).ok()) else {
            return Err(Response::err(400, "ant_cable_delay_ns must be an integer in -10000..=10000"));
        };
        cal.ant_cable_delay_ns = n;
    }
    if let Some(v) = obj.get("led_ton_ns") {
        let Some(n) = v.as_i64().and_then(|x| i32::try_from(x).ok()) else {
            return Err(Response::err(400, "led_ton_ns must be an integer in -5000..=13000"));
        };
        cal.led_ton_ns = n;
    }
    if let Some(v) = obj.get("led_toff_ns") {
        let Some(n) = v.as_i64().and_then(|x| i32::try_from(x).ok()) else {
            return Err(Response::err(400, "led_toff_ns must be an integer in -5000..=13000"));
        };
        cal.led_toff_ns = n;
    }
    if let Some(v) = obj.get("trig_out_delay_ns") {
        let Some(n) = v.as_i64().and_then(|x| i32::try_from(x).ok()) else {
            return Err(Response::err(400, "trig_out_delay_ns must be an integer in -10000..=10000"));
        };
        cal.trig_out_delay_ns = n;
    }
    if let Some(v) = obj.get("trig_in_delay_ns") {
        let Some(n) = v.as_i64().and_then(|x| i32::try_from(x).ok()) else {
            return Err(Response::err(400, "trig_in_delay_ns must be an integer in -10000..=50000"));
        };
        cal.trig_in_delay_ns = n;
    }
    if let Some(v) = obj.get("unit_serial") {
        match v {
            Value::String(s) => cal.unit_serial = FixedStr::from_str_trunc(s),
            Value::Null => cal.unit_serial = FixedStr::new(),
            _ => return Err(Response::err(400, "unit_serial must be a string")),
        }
    }
    if let Some(v) = obj.get("measured_utc") {
        match v {
            Value::String(s) => cal.measured_utc = FixedStr::from_str_trunc(s),
            Value::Null => cal.measured_utc = FixedStr::new(),
            _ => return Err(Response::err(400, "measured_utc must be a string")),
        }
    }
    if let Some(v) = obj.get("notes") {
        match v {
            Value::String(s) => cal.notes = FixedStr::from_str_trunc(s),
            Value::Null => cal.notes = FixedStr::new(),
            _ => return Err(Response::err(400, "notes must be a string")),
        }
    }
    if let Some(v) = obj.get("source") {
        let Some(src) = v.as_str().and_then(CalSource::parse) else {
            return Err(Response::err(400, "source must be \"computed_default\" or \"measured\""));
        };
        cal.source = src;
    } else {
        cal.source = CalSource::Measured;
    }
    cal.validate().map_err(|e| Response::err(400, e))?;
    Ok(cal)
}

fn trigger_out(app: &mut App, now_us: u64, req: &Request) -> Response {
    let b = match parse_body(req.body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if req.method == "DELETE" || b.get("cancel").and_then(Value::as_bool) == Some(true) {
        app.trig_out.armed = false;
        app.trig_out.plan = None;
        return Response::json(200, &trig_out_json(app));
    }
    let allow_uncal = b.get("allow_uncalibrated").and_then(Value::as_bool).unwrap_or(false);
    if app.seq.state != State::Run && !allow_uncal {
        return Response::err(409, "not calibrated (state != RUN); pass allow_uncalibrated=true for test pulses");
    }
    if !app.fpga.ready {
        return Response::err(409, "FPGA not ready");
    }
    let Some(now) = app.time_now(now_us) else { return Response::err(409, "no time association") };
    let margin_ns = 50_000_000;
    let offset_ns = b.get("offset_ns").and_then(Value::as_f64).map(|v| libm::round(v) as i64).unwrap_or(0);
    let at_str = b.get("at").or_else(|| b.get("start")).and_then(Value::as_str);
    let target_gps = if at_str == Some("next") || b.get("next_second").and_then(Value::as_bool) == Some(true) {
        // next whole (GPS = UTC) second at least 50 ms ahead, plus offset_ns
        let mut s = now.gps_ns.div_euclid(NS_PER_S) + 1;
        if s * NS_PER_S + offset_ns < now.gps_ns + margin_ns {
            s += 1;
        }
        s * NS_PER_S + offset_ns
    } else if let Some(s) = at_str {
        match gpstime::parse_rfc3339(s).and_then(|u| app.leap.utc_to_gps(u)) {
            Some(g) => g + offset_ns,
            None => return Response::err(400, "at/start must be \"next\" or RFC 3339 UTC (YYYY-MM-DDTHH:MM:SS[.f]Z) with leap seconds known"),
        }
    } else if let Some(u) = b.get("at_unix_ns").and_then(Value::as_i64) {
        match app.leap.utc_to_gps(u) {
            Some(g) => g + offset_ns,
            None => return Response::err(409, "leap seconds unknown"),
        }
    } else if let Some(g) = b.get("at_gps_ns").and_then(Value::as_i64) {
        g + offset_ns
    } else if let Some(ms) = b.get("in_ms").and_then(Value::as_u64) {
        now.gps_ns + ms as i64 * 1_000_000
    } else {
        return Response::err(400, "one of at/start (RFC 3339 or \"next\"), at_unix_ns, at_gps_ns, in_ms, next_second required");
    };
    if target_gps < now.gps_ns + margin_ns {
        return Response::err(422, "requested time is in the past or within 50 ms");
    }
    if target_gps > now.gps_ns + 86_400 * NS_PER_S {
        return Response::err(422, "requested time more than 24 h ahead");
    }
    let tps = app.tm.ticks_per_second();
    let us = |k_us: &str, k_ns: &str, d: f64| b.get(k_ns).and_then(Value::as_f64).map(|ns| ns / 1e3).or_else(|| b.get(k_us).and_then(Value::as_f64)).unwrap_or(d);
    let width_us = us("width_us", "width_ns", 1000.0);
    let period_us = us("period_us", "period_ns", 0.0);
    let width_ticks = libm::round(width_us * tps / 1e6);
    let period_ticks = libm::round(period_us * tps / 1e6);
    if !(1.0..=u32::MAX as f64).contains(&width_ticks) {
        return Response::err(422, "width out of range");
    }
    if !(0.0..=u32::MAX as f64).contains(&period_ticks) || (period_ticks > 0.0 && period_ticks <= width_ticks) {
        return Response::err(422, "period must be 0 (one-shot) or longer than width and fit 32 bits of ticks");
    }
    // output starts at TRIG_OUT_AT, then incurs trig_out_delay_ns to the J7 SMA;
    // the model's ticks are input-capture ticks (INPUT_CAPTURE_LATENCY_TICKS behind)
    let Some(at_f) = app.tm.gps_to_tick_f(target_gps - app.cal.trig_out_delay_ns as i64) else { return Response::err(409, "no tick mapping") };
    let at_f = at_f - crate::fpga::INPUT_CAPTURE_LATENCY_TICKS;
    if at_f < 0.0 {
        return Response::err(422, "target before tick 0");
    }
    let at_tick = libm::round(at_f) as u64;
    let count = b.get("count").and_then(Value::as_u64).map(|c| c.clamp(1, u32::MAX as u64) as u32);
    let plan = TrigOutPlan { at_tick, at_gps_ns: target_gps, width_ticks: width_ticks as u32, period_ticks: period_ticks as u32, count: if period_ticks > 0.0 { count } else { None }, uncalibrated_ok: allow_uncal };
    app.trig_out.plan = Some(plan);
    app.trig_out.pending_write = true;
    app.trig_out.armed = false;
    app.trig_out.pulses_seen = 0;
    Response::json(
        202,
        &json!({
            "scheduled": plan,
            "at_utc": app.timemark_utc(Some(target_gps)),
            "calibrated": app.seq.state == State::Run,
            "trig_out_delay_ns": app.cal.trig_out_delay_ns,
            "lead_ms": (target_gps - now.gps_ns) as f64 / 1e6,
            "note": "pulse edges are generated by the FPGA in tick space; check /api/events type=trig_out",
        }),
    )
}

/// Session document with one page of its events (`offset`, at most `limit`), written
/// incrementally. A full 300-event session as one `Value` tree was ~100 KB.
pub fn session_json(app: &App, s: &Session, offset: usize, limit: usize) -> String {
    session_json_try(app, s, offset, limit).unwrap_or_else(|| "{\"error\":\"low memory\"}".into())
}

fn session_json_try(app: &App, s: &Session, offset: usize, limit: usize) -> Option<String> {
    let page = s.events.iter().enumerate().skip(offset).take(limit);
    let shown = s.events.len().saturating_sub(offset).min(limit);
    let mut o = JsonOut::try_new(1408 + shown * 320)?;
    o.field("id", &s.id)
        .field("name", &s.name)
        .field("edges", &s.edges)
        .field("active", &s.stopped_us.is_none())
        .field("started_uptime_s", &(s.started_us as f64 / 1e6))
        .field("stopped_uptime_s", &s.stopped_us.map(|t| t as f64 / 1e6))
        .field("calibrated", &s.calibrated)
        .field("complete", &s.complete())
        .field("discontinuities", &s.discontinuities)
        .field("fifo_overflow", &s.fifo_overflow)
        .field("truncated", &s.truncated)
        .field("pending_refinement", &s.pending())
        .field("meta", &serde_json::from_str::<Value>(&s.meta).unwrap_or(Value::Null))
        .field("firmware", app.cfg.fw_version)
        .field("fpga_build", &app.fpga.info.map(|i| format!("{:08x}", i.build_id)))
        .field("fpga_abi", &app.fpga.info.map(|i| format!("{:08x}", i.abi_version)))
        .field("bitstream_crc32", &format!("{:08x}", crate::ice40::crc32(app.cfg.bitstream)))
        .field("dac_code", &app.display.dac_code)
        .field("led_vdd", &app.display.led_vdd())
        .field("tick_hz", &app.tm.nominal_hz())
        .field("calibration", &app.cal)
        .field("count", &s.events.len())
        .field("offset", &offset)
        .field("next_offset", &((offset + shown < s.events.len()).then_some(offset + shown)));
    o.array(
        "events",
        page.map(|(i, e)| {
            json!({
                "index": i,
                "edge": if e.kind == EventKind::TrigRise { "rising" } else { "falling" },
                "fpga_seq": e.fpga_seq,
                "tick": e.tick,
                "gps_ns": e.gps_ns,
                "utc": app.timemark_utc(e.gps_ns),
                "unix_ns": e.gps_ns.and_then(|g| app.leap.gps_to_utc(g)).map(|u| u.unix_ns),
                "uncertainty_ns": e.uncertainty_ns,
                "method": e.method,
                "final": e.final_time,
            })
        }),
    );
    Some(o.finish())
}

fn post_session(app: &mut App, now_us: u64, req: &Request) -> Response {
    let b = match parse_body(req.body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    match b.get("action").and_then(Value::as_str) {
        Some("start") => {
            let edges = match b.get("edges").and_then(Value::as_str).map(Edges::parse) {
                None => Edges::Rising,
                Some(Some(e)) => e,
                Some(None) => return Response::err(400, "edges must be rising|falling|both"),
            };
            if edges != Edges::Rising {
                app.trig_in.both_edges = true;
            }
            let name = b.get("name").or_else(|| b.get("label")).and_then(Value::as_str).unwrap_or("session").chars().take(48).collect::<String>();
            // any other fields are kept verbatim as session metadata (camera, settings, ...)
            let mut meta = serde_json::Map::new();
            if let Value::Object(o) = &b {
                for (k, v) in o {
                    if !matches!(k.as_str(), "action" | "name" | "label" | "edges" | "max_events") {
                        meta.insert(k.clone(), v.clone());
                    }
                }
            }
            let meta = serde_json::to_string(&meta).unwrap_or_default();
            if meta.len() > 1024 {
                return Response::err(413, "session metadata larger than 1 KiB");
            }
            let max = b.get("max_events").and_then(Value::as_u64).map(|v| v as usize);
            let calibrated = app.seq.state == State::Run;
            match app.sessions.start(name, edges, max, now_us, app.tm.generation(), calibrated) {
                Ok(id) => {
                    if let Some(s) = app.sessions.active.as_mut() {
                        s.meta = meta;
                    }
                    Response::json(201, &json!({ "id": id, "calibrated": calibrated, "max_events": app.sessions.active.as_ref().map(|s| s.max_events) }))
                }
                Err(e @ crate::session::SessionError::NoMemory) => Response::json(503, &json!({ "error": e, "hint": "lower max_events" })),
                Err(e) => Response::json(409, &json!({ "error": e })),
            }
        }
        Some("stop") => match app.sessions.stop(now_us) {
            Ok(_) => {
                // borrow, don't clone (a full session is ~20 KB of records); first page only,
                // GET /api/calibration/session?offset=N for the rest
                let s = app.sessions.last.as_ref().expect("stop() just stored it");
                Response { status: 200, content_type: "application/json", body: session_json(app, s, 0, SESSION_PAGE_DEFAULT) }
            }
            Err(e) => Response::json(409, &json!({ "error": e })),
        },
        _ => Response::err(400, "action must be start|stop"),
    }
}

/// Server-sent-event frame for a time mark (used by the services crate).
pub fn sse_timemark(app: &App, seq: u64, m: &TimeMark) -> String {
    let mut s = String::from("id: ");
    s.push_str(&seq.to_string());
    s.push_str("\nevent: timemark\ndata: ");
    s.push_str(&serde_json::to_string(&timemark_json(app, seq, m)).unwrap_or_default());
    s.push_str("\n\n");
    s
}

pub fn sse_event(app: &App, seq: u64, e: &FpgaEvent) -> String {
    let mut s = String::from("id: e");
    s.push_str(&seq.to_string());
    s.push_str("\nevent: fpga\ndata: ");
    s.push_str(&serde_json::to_string(&event_json(app, Some(seq), e)).unwrap_or_default());
    s.push_str("\n\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, AppConfig};
    use crate::hal::Hal;
    use crate::power;
    use crate::sim::{SimBoard, SimConfig};

    fn running() -> (App, SimBoard) {
        let cfg = AppConfig { power: power::Config { ocxo_warmup_ms: 2_000, ..Default::default() }, simulated: true, ..Default::default() };
        let mut app = App::new(cfg);
        let mut board = SimBoard::new(SimConfig::default());
        app.init(&mut board);
        step(&mut app, &mut board, 25_000_000);
        assert_eq!(app.seq.state, State::Run);
        (app, board)
    }

    fn step(app: &mut App, board: &mut SimBoard, until: u64) {
        let mut t = board.now_us();
        while t < until {
            t += 10_000;
            board.advance(t);
            app.poll(board);
        }
    }

    fn call(app: &mut App, now: u64, m: &str, path: &str, body: &str) -> (u16, Value) {
        let (p, q) = path.split_once('?').unwrap_or((path, ""));
        match handle(app, now, &Request { method: m, path: p, query: q, body: body.as_bytes() }, false) {
            Outcome::Done(r) => (r.status, serde_json::from_str(&r.body).unwrap_or(Value::Null)),
            Outcome::Wait { .. } => panic!("wait"),
        }
    }

    #[test]
    fn status_time_gps() {
        let (mut app, board) = running();
        let now = board.now_us();
        let (s, v) = call(&mut app, now, "GET", "/api/status", "");
        assert_eq!(s, 200);
        assert_eq!(v["state"], "RUN");
        assert_eq!(v["fpga"]["info"]["id"], 0x4743_414C);
        let (_, t) = call(&mut app, now, "GET", "/api/time", "");
        assert_eq!(t["valid"], true);
        assert!(t["utc"].as_str().unwrap().starts_with("2026-10-20T12:00:"));
        assert!(t["uncertainty_ns"].as_f64().unwrap() < 10_000.0);
        let (_, g) = call(&mut app, now, "GET", "/api/gps", "");
        assert_eq!(g["nav_pvt"]["fix_type"], 3);
        assert!(g["tim_tp"]["week"].as_u64().unwrap() > 2000);
        let (s, _) = call(&mut app, now, "GET", "/api/nope", "");
        assert_eq!(s, 404);
    }

    #[test]
    fn timemarks_cursor_and_wait() {
        let (mut app, board) = running();
        let now = board.now_us();
        let (_, v) = call(&mut app, now, "GET", "/api/timemarks?since=0", "");
        let marks = v["timemarks"].as_array().unwrap();
        assert!(!marks.is_empty());
        assert!(marks.iter().any(|m| m["status"] == "matched" && m["fpga"]["delta_ns"].as_i64().unwrap().abs() < 500));
        let next = v["next"].as_u64().unwrap();
        let r = handle(&mut app, now, &Request { method: "GET", path: "/api/timemarks", query: &format!("since={next}&wait=5"), body: b"" }, true);
        assert_eq!(r, Outcome::Wait { wait_ms: 5_000 });
    }

    #[test]
    fn trigger_out_schedules_and_loops_back() {
        let (mut app, mut board) = running();
        let now = board.now_us();
        let (s, v) = call(&mut app, now, "POST", "/api/trigger/out", r#"{"in_ms": 700, "width_us": 100}"#);
        assert_eq!(s, 202, "{v}");
        let at_gps = v["scheduled"]["at_gps_ns"].as_i64().unwrap();
        step(&mut app, &mut board, now + 3_000_000);
        let (_, ev) = call(&mut app, board.now_us(), "GET", "/api/events?since=0&type=trig_out&limit=500", "");
        let outs = ev["events"].as_array().unwrap();
        assert_eq!(outs.len(), 1, "{ev}");
        let got = outs[0]["gps_ns"].as_i64().unwrap();
        assert!((got - at_gps).abs() < 100, "out at {got} vs {at_gps}");
        // loopback produced a trigger-in edge 30 ns later
        let (_, ev) = call(&mut app, board.now_us(), "GET", "/api/events?since=0&type=trig_rise&limit=500", "");
        assert!(ev["events"].as_array().unwrap().iter().any(|e| (e["gps_ns"].as_i64().unwrap() - at_gps - 30).abs() < 100));
        // late request rejected
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/trigger/out", r#"{"at_gps_ns": 5}"#);
        assert_eq!(s, 422);
    }

    #[test]
    fn periodic_output_with_count() {
        let (mut app, mut board) = running();
        let now = board.now_us();
        let (s, v) = call(&mut app, now, "POST", "/api/trigger/out", r#"{"next_second": true, "width_us": 1000, "period_us": 100000, "count": 5}"#);
        assert_eq!(s, 202, "{v}");
        step(&mut app, &mut board, now + 5_000_000);
        let (_, ev) = call(&mut app, board.now_us(), "GET", "/api/events?since=0&type=trig_out&limit=500", "");
        let n = ev["events"].as_array().unwrap().len();
        // firmware disarm happens at the next PPS after the 5th pulse: allow overshoot within that second
        assert!((5..=15).contains(&n), "{n}");
        let at = v["scheduled"]["at_gps_ns"].as_i64().unwrap();
        assert_eq!(at % NS_PER_S, 0, "aligned to a GPS second");
    }

    #[test]
    fn validation_plan_request_forms() {
        let (mut app, mut board) = running();
        let now = board.now_us();
        let (s, v) = call(&mut app, now, "POST", "/api/trigger/out", r#"{"start":"next","offset_ns":250000000,"width_ns":1e7,"period_ns":1e9,"count":2}"#);
        assert_eq!(s, 202, "{v}");
        let at = v["scheduled"]["at_gps_ns"].as_i64().unwrap();
        assert_eq!(at.rem_euclid(NS_PER_S), 250_000_000);
        assert_eq!(v["scheduled"]["width_ticks"], 100_000);
        assert_eq!(v["scheduled"]["period_ticks"], 10_000_000);
        let (s, v) = call(&mut app, now, "POST", "/api/calibration/session", r#"{"action":"start","label":"cam","camera":"C920","fps":120}"#);
        assert_eq!(s, 201, "{v}");
        step(&mut app, &mut board, now + 3_000_000);
        let (_, v) = call(&mut app, board.now_us(), "POST", "/api/calibration/session", r#"{"action":"stop"}"#);
        assert_eq!(v["name"], "cam");
        assert_eq!(v["meta"]["camera"], "C920");
        assert_eq!(v["tick_hz"], 10_000_000);
    }

    #[test]
    fn one_shot_then_periodic() {
        let (mut app, mut board) = running();
        let now = board.now_us();
        let (s, _) = call(&mut app, now, "POST", "/api/trigger/out", r#"{"in_ms": 300, "width_us": 200}"#);
        assert_eq!(s, 202);
        step(&mut app, &mut board, now + 1_000_000);
        let now = board.now_us();
        let (s, _) = call(&mut app, now, "POST", "/api/display", r#"{"mode":"pattern","pattern":"0x8001","brightness_pct":25}"#);
        assert_eq!(s, 200);
        step(&mut app, &mut board, now + 500_000);
        let now = board.now_us();
        call(&mut app, now, "POST", "/api/display", r#"{"mode":"time"}"#);
        let (s, v) = call(&mut app, now, "POST", "/api/trigger/out", r#"{"in_ms": 300, "width_us": 5000, "period_us": 250000, "count": 6}"#);
        assert_eq!(s, 202, "{v}");
        step(&mut app, &mut board, now + 3_000_000);
        let (_, ev) = call(&mut app, board.now_us(), "GET", "/api/events?since=0&type=trig_out&limit=500", "");
        assert_eq!(ev["events"].as_array().unwrap().len(), 7, "{ev} sim armed={} at={} ctrl={:?}", board.fpga.out_armed, board.fpga.out_at, board.fpga.ctrl());
    }

    #[test]
    fn gray_code_display() {
        let (mut app, mut board) = running();
        let (s, v) = call(&mut app, board.now_us(), "GET", "/api/display", "");
        assert_eq!((s, v["code"].as_str(), v["gray_supported"].as_bool()), (200, Some("binary"), Some(true)));
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"code":"gray"}"#);
        assert_eq!((s, v["code"].as_str()), (200, Some("gray")));
        let t = board.now_us() + 300_000;
        step(&mut app, &mut board, t);
        assert!(app.fpga.control.display_gray && app.fpga.control.display_enable);
        // the LEDs show the Gray code of the count: decode it and compare with the fraction of the second
        let shown = display::from_gray(board.fpga.display_word());
        let frac = (app.time_now(board.now_us()).unwrap().gps_ns.rem_euclid(1_000_000_000) as f64 / 1e9 * 65536.0) as i64;
        assert!((shown as i64 - frac).abs() < 200, "shown {shown} vs {frac}");
        // test patterns are never Gray-coded
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"mode":"pattern","pattern":"0xA5C3"}"#);
        assert_eq!(s, 200);
        let t = board.now_us() + 300_000;
        step(&mut app, &mut board, t);
        assert_eq!(board.fpga.display_word(), 0xA5C3);
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"code":"grey"}"#);
        assert_eq!(s, 400);
        // an FPGA image from before ABI 1.1 has no Gray bit: the setting is refused, not ignored
        app.fpga.info.as_mut().unwrap().abi_version = 0x0001_0000;
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"code":"gray"}"#);
        assert_eq!(s, 409, "{v}");
        let (_, v) = call(&mut app, board.now_us(), "GET", "/api/display", "");
        assert_eq!(v["gray_supported"].as_bool(), Some(false));
    }

    #[test]
    fn display_and_session() {
        let (mut app, mut board) = running();
        let now = board.now_us();
        let (s, v) = call(&mut app, now, "POST", "/api/display", r#"{"mode":"pattern","pattern":"0x8001","brightness_pct":100}"#);
        assert_eq!(s, 200);
        assert_eq!(v["pattern"], "0x8001");
        step(&mut app, &mut board, now + 100_000);
        assert_eq!(board.fpga.display_word(), 0x8001);
        assert_eq!(board.dac_code, Some(0));
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"mode":"disco"}"#);
        assert_eq!(s, 400);

        // Display timezone mode + GMT/UTC offset API
        let (s, v) = call(&mut app, board.now_us(), "GET", "/api/display", "");
        assert_eq!((s, v["tz_mode"].as_str(), v["utc_offset_min"].as_i64(), v["active_utc_offset_min"].as_i64(), v["tz_label"].as_str()), (200, Some("utc"), Some(0), Some(0), Some("UTC")));

        // Setting a non-zero offset without tz_mode switches to local mode automatically
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"utc_offset_min":-480}"#);
        assert_eq!((s, v["tz_mode"].as_str(), v["utc_offset_min"].as_i64(), v["active_utc_offset_min"].as_i64(), v["tz_label"].as_str()), (200, Some("local"), Some(-480), Some(-480), Some("UTC-8")));

        // Toggling back to UTC preserves the saved local offset
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"tz_mode":"utc"}"#);
        assert_eq!((s, v["tz_mode"].as_str(), v["utc_offset_min"].as_i64(), v["active_utc_offset_min"].as_i64(), v["tz_label"].as_str()), (200, Some("utc"), Some(-480), Some(0), Some("UTC")));

        // Toggling back to local restores the saved offset
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"tz_mode":"local"}"#);
        assert_eq!((s, v["tz_mode"].as_str(), v["utc_offset_min"].as_i64(), v["active_utc_offset_min"].as_i64(), v["tz_label"].as_str()), (200, Some("local"), Some(-480), Some(-480), Some("UTC-8")));

        // Half-hour zone
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/display", r#"{"tz_mode":"local","utc_offset_min":330}"#);
        assert_eq!((s, v["tz_label"].as_str(), v["active_utc_offset_min"].as_i64()), (200, Some("UTC+5:30"), Some(330)));

        // Validation rejections
        assert_eq!(call(&mut app, board.now_us(), "POST", "/api/display", r#"{"tz_mode":"mars"}"#).0, 400);
        assert_eq!(call(&mut app, board.now_us(), "POST", "/api/display", r#"{"utc_offset_min":-780}"#).0, 400);
        assert_eq!(call(&mut app, board.now_us(), "POST", "/api/display", r#"{"utc_offset_min":900}"#).0, 400);
        assert_eq!(call(&mut app, board.now_us(), "POST", "/api/display", r#"{"utc_offset_min":12.5}"#).0, 400);

        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/calibration/session", r#"{"action":"start","name":"cam0","edges":"both"}"#);
        assert_eq!(s, 201, "{v}");
        let t = board.now_us();
        step(&mut app, &mut board, t + 7_000_000);
        let (s, v) = call(&mut app, board.now_us(), "POST", "/api/calibration/session", r#"{"action":"stop"}"#);
        assert_eq!(s, 200);
        let evs = v["events"].as_array().unwrap();
        assert!(evs.len() >= 4, "{v}");
        assert!(evs.iter().any(|e| e["edge"] == "falling"));
        assert!(evs.iter().all(|e| e["utc"].as_str().is_some()));
        assert_eq!(v["calibrated"], true);
        // paging: the stop response is page 1; GET walks the rest with offset/next_offset
        let count = v["count"].as_u64().unwrap() as usize;
        assert_eq!(v["offset"], 0);
        let (s, p) = call(&mut app, board.now_us(), "GET", "/api/calibration/session?offset=1&limit=2", "");
        assert_eq!(s, 200);
        assert_eq!(p["events"].as_array().unwrap().len(), 2.min(count - 1));
        assert_eq!(p["events"][0]["index"], 1);
        assert_eq!(p["next_offset"], if count > 3 { serde_json::json!(3) } else { serde_json::Value::Null });
        assert_eq!(p["count"], count);
        let (_, p) = call(&mut app, board.now_us(), "GET", &alloc::format!("/api/calibration/session?offset={count}"), "");
        assert!(p["events"].as_array().unwrap().is_empty() && p["next_offset"].is_null());
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/calibration/session", r#"{"action":"stop"}"#);
        assert_eq!(s, 409);
    }

    #[test]
    fn uncalibrated_output_rejected_before_run() {
        let cfg = AppConfig { simulated: true, ..Default::default() };
        let mut app = App::new(cfg);
        let mut board = SimBoard::new(SimConfig::default());
        app.init(&mut board);
        step(&mut app, &mut board, 2_000_000);
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/trigger/out", r#"{"in_ms": 500}"#);
        assert_eq!(s, 409);
        let (_, t) = call(&mut app, board.now_us(), "GET", "/api/time", "");
        assert_eq!(t["valid"], false);
    }

    #[test]
    fn calibration_get_post_delete_and_hardware_sync() {
        let (mut app, mut board) = running();
        let (s, v) = call(&mut app, board.now_us(), "GET", "/api/calibration", "");
        assert_eq!(s, 200);
        assert_eq!(v["source"], "computed_default");
        assert_eq!(v["ant_cable_delay_ns"], 35);
        assert_eq!(v["led_ton_ns"], 87);
        assert_eq!(v["led_toff_ns"], 182);
        assert_eq!(v["trig_out_delay_ns"], 20);
        assert_eq!(v["trig_in_delay_ns"], 705);
        assert_eq!(v["applied"]["gps_ant_cable_delay_ns"], 35);
        assert_eq!(v["applied"]["align_preset_supported"], true);
        assert_eq!(v["applied"]["align_preset"], 179_018_085);
        assert_eq!(board.fpga.align_preset, 179_018_085);
        assert_eq!(board.rx.get(0x3005_0001), Some(35u64));

        // invalid value rejected with 400
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/calibration", r#"{"ant_cable_delay_ns": 99999}"#);
        assert_eq!(s, 400);
        let (s, _) = call(&mut app, board.now_us(), "POST", "/api/calibration", r#"{"source": "bogus"}"#);
        assert_eq!(s, 400);

        // partial POST updates fields, defaults source to "measured", and pushes live to FPGA + MAX-M10S
        let (s, v) = call(
            &mut app,
            board.now_us(),
            "POST",
            "/api/calibration",
            r#"{"unit_serial":"SZ-A-0003","ant_cable_delay_ns":48,"led_ton_ns":0,"led_toff_ns":0,"trig_out_delay_ns":25,"trig_in_delay_ns":680,"notes":"bench cal"}"#,
        );
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["source"], "measured");
        assert_eq!(v["unit_serial"], "SZ-A-0003");
        assert_eq!(v["ant_cable_delay_ns"], 48);
        assert_eq!(v["led_ton_ns"], 0);
        assert_eq!(v["led_toff_ns"], 0);
        assert_eq!(v["trig_out_delay_ns"], 25);
        assert_eq!(v["trig_in_delay_ns"], 680);

        let until = board.now_us() + 2_000_000;
        step(&mut app, &mut board, until);
        assert_eq!(app.seq.state, State::Run);
        // ALIGN_PRESET updated for led_mid = 0 (digital-only 501.5 ns -> 141_159_701)
        assert_eq!(board.fpga.align_preset, 141_159_701);
        // MAX-M10S CFG-TP-ANT_CABLEDELAY live-updated and read back
        assert_eq!(board.rx.get(0x3005_0001), Some(48u64));
        let (s, v) = call(&mut app, board.now_us(), "GET", "/api/calibration", "");
        assert_eq!(s, 200);
        assert_eq!(v["applied"]["gps_ant_cable_delay_ns"], 48);
        assert_eq!(v["applied"]["align_preset"], 141_159_701);

        // /api/status exposes compact calibration summary
        let (s, st) = call(&mut app, board.now_us(), "GET", "/api/status", "");
        assert_eq!(s, 200);
        assert_eq!(st["fpga"]["align_preset"], 141_159_701);
        assert_eq!(st["calibration"]["unit_serial"], "SZ-A-0003");
        assert_eq!(st["calibration"]["gps_ant_cable_delay_ns"], 48);

        // DELETE resets back to computed defaults and syncs hardware
        let (s, v) = call(&mut app, board.now_us(), "DELETE", "/api/calibration", "");
        assert_eq!(s, 200);
        assert_eq!(v["source"], "computed_default");
        assert_eq!(v["ant_cable_delay_ns"], 35);
        let until = board.now_us() + 2_000_000;
        step(&mut app, &mut board, until);
        assert_eq!(board.fpga.align_preset, 179_018_085);
        assert_eq!(board.rx.get(0x3005_0001), Some(35u64));
    }
}
