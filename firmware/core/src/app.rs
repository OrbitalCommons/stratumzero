//! Application orchestrator. One [`App::poll`] call per ~10 ms loop:
//!
//! 1. sample PD status (10 Hz, double reads) and switched current (20 Hz);
//! 2. configure the FPGA when the sequencer asks (switched rails off), verify ABI;
//! 3. service the FPGA: STATUS, watchdog kick (<= 250 ms), FIFO drain, tick/mono pairs;
//! 4. service the GPS UART: receiver configuration transaction, UBX/NMEA parsing,
//!    time-model association, TIM-TM2 joins;
//! 5. step the power sequencer and apply outputs in the safe order
//!    (blank/disarm -> UART hi-Z -> GPS off -> OCXO off -> display bus off -> load off;
//!    reverse for power-up);
//! 6. brightness DAC and OLED rendering (2 Hz).
//!
//! API handlers ([`crate::api`]) mutate only request fields here; all hardware
//! access happens in `poll`, so a single owner touches the buses.

use crate::cal::Calibration;
use crate::display::{self, DisplaySettings};
use crate::events::{FpgaEvent, JoinConfig, Joiner, TimeMark};
use crate::fpga::{self, Control, DisplayMode, EventKind, Fpga, FpgaError, FpgaInfo, PpsSnapshot, Status};
use crate::gps::{Action, Configurator};
use crate::gpstime::{self, LeapState, UtcTime, NS_PER_S};
use crate::hal::{Hal, HalSpi};
use crate::ice40::{LoadError, LoadReport};
use crate::nmea::NmeaStatus;
use crate::ntp;
use crate::oled::{self, Framebuffer};
use crate::pd::{self, CurrentCal, PdQualifier, PdRaw, PdStatus};
use crate::power::{self, Inputs, Outputs, Sequencer, State};
use crate::ring::SeqRing;
use crate::session::Sessions;
use crate::timemodel::{self, Anchor, Lock, Method, MonoMap, TimeModel};
use crate::ubx::{self, NavPvt, NavTimeGps, NavTimeLs, NavTimeUtc, Packet, Parser, TimTm2, TimTp};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub power: power::Config,
    pub time: timemodel::Config,
    pub join: JoinConfig,
    pub calibration: Calibration,
    /// True if `calibration` was loaded from durable non-volatile storage (NVS).
    pub calibration_persisted: bool,
    /// Initial display settings (e.g. persisted timezone mode/offset loaded from NVS).
    pub display: DisplaySettings,
    pub fw_version: &'static str,
    pub hw_tag: &'static str,
    pub bitstream: &'static [u8],
    pub simulated: bool,
    pub events_cap: usize,
    pub timemarks_cap: usize,
    pub session_cap: usize,
    pub raw_cap: usize,
    pub nominal_tick_hz: u32,
    /// Bench build: relaxed power policy for a partially populated board. Reported
    /// in /api/status so a bench image is never mistaken for a time reference.
    pub bench: bool,
    /// Minimum PD 5 V contract current to authorise power. The board asks for 3 A and
    /// takes what the source offers; 1.5 A covers the measured load with margin.
    pub pd_min_ma: u16,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            power: power::Config::default(),
            time: timemodel::Config::default(),
            join: JoinConfig::default(),
            calibration: Calibration::computed_default(),
            calibration_persisted: false,
            display: DisplaySettings::default(),
            fw_version: "dev",
            hw_tag: "gps-calibrator-rfc-v1",
            bitstream: &[],
            simulated: false,
            events_cap: 256,
            timemarks_cap: 128,
            session_cap: 512,
            raw_cap: 24,
            nominal_tick_hz: 10_000_000,
            bench: false,
            pd_min_ma: 1500,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FpgaRt {
    #[serde(skip)]
    pub loaded_for: u32,
    pub load: Option<Result<LoadReport, LoadError>>,
    pub info: Option<FpgaInfo>,
    pub verify_error: Option<FpgaError>,
    pub ready: bool,
    pub comm_ok: bool,
    pub comm_errors: u32,
    pub status: Status,
    pub control: Control,
    pub records: u64,
    pub overflows: u32,
    pub pps: PpsSnapshot,
    pub trig_count: u32,
    pub phase_inc: u32,
    pub align_preset: u32,
    pub display_word: u16,
    pub tick: u64,
    #[serde(skip)]
    last_kick_ms: u64,
    #[serde(skip)]
    last_sample_ms: u64,
    #[serde(skip)]
    last_id_ms: u64,
}

/// Clock-present mask kept after a diagnostic OCXO-off is released (start-up is ~27 ms).
pub const DIAG_RELEASE_GRACE_MS: u64 = 500;

/// Longest stored log line; longer lines are cut at a char boundary.
pub const LOG_LINE_MAX: usize = 120;

/// Fixed-size log line (the 48-entry log ring used to hold one heap `String` per line).
#[derive(Clone)]
pub struct LogLine {
    len: u8,
    buf: [u8; LOG_LINE_MAX],
}

impl LogLine {
    pub fn new() -> Self {
        LogLine { len: 0, buf: [0; LOG_LINE_MAX] }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }
    pub fn make_ascii_uppercase(&mut self) {
        self.buf[..self.len as usize].make_ascii_uppercase();
    }
}

impl Default for LogLine {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Write for LogLine {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = LOG_LINE_MAX - self.len as usize;
        let mut n = s.len().min(room);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        self.buf[self.len as usize..self.len as usize + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n as u8;
        Ok(())
    }
}

impl core::fmt::Debug for LogLine {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

/// Largest kept raw payload (NAV-PVT is 92 B); longer frames are truncated (`len` keeps the
/// true length). Fixed storage: the ring used to hold a heap hex `String` per frame.
pub const RAW_MAX: usize = 96;

#[derive(Clone, Debug)]
pub struct RawFrame {
    pub rx_us: u64,
    pub class: u8,
    pub id: u8,
    pub len: u16,
    pub payload: [u8; RAW_MAX],
}

impl RawFrame {
    pub fn bytes(&self) -> &[u8] {
        &self.payload[..(self.len as usize).min(RAW_MAX)]
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct GpsRt {
    pub conf: Configurator,
    #[serde(skip)]
    conf_for: u32,
    pub uart_baud: Option<u32>,
    #[serde(skip)]
    pub parser: Parser,
    pub nmea: NmeaStatus,
    pub pvt: Option<NavPvt>,
    pub pvt_rx_us: u64,
    pub tim_tp: Option<TimTp>,
    pub tim_tp_rx_us: u64,
    pub timegps: Option<NavTimeGps>,
    pub timeutc: Option<NavTimeUtc>,
    pub timels: Option<NavTimeLs>,
    pub last_rx_us: u64,
    pub frames: u64,
    pub tm2_count: u64,
    #[serde(skip)]
    pub raw: SeqRing<RawFrame>,
    /// Reused packet list for the UART poll (no per-poll Vec).
    #[serde(skip)]
    pub pkts: Vec<Packet>,
    #[serde(skip)]
    timels_poll_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct TrigIn {
    pub enabled: bool,
    pub both_edges: bool,
}

/// Output-scheduler request prepared by the API (UTC already converted).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TrigOutPlan {
    pub at_tick: u64,
    pub at_gps_ns: i64,
    pub width_ticks: u32,
    pub period_ticks: u32,
    /// Stop after this many pulses (firmware disarm; None = one-shot/forever).
    pub count: Option<u32>,
    pub uncalibrated_ok: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TrigOutRt {
    pub plan: Option<TrigOutPlan>,
    pub armed: bool,
    #[serde(skip)]
    pub pending_write: bool,
    pub pulses_seen: u32,
    pub last_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Requests {
    pub clear_fault: bool,
    pub shutdown: bool,
    pub start: bool,
    pub gps_reconfigure: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct TimeNow {
    pub gps_ns: i64,
    pub utc: Option<UtcTime>,
    pub uncertainty_ns: f64,
    pub method: Method,
    pub lock: Lock,
}

pub struct App {
    pub cfg: AppConfig,
    pub cal: Calibration,
    pub cal_persisted: bool,
    pub seq: Sequencer,
    pub inputs: Inputs,
    pub outputs: Outputs,
    pub requests: Requests,
    pub pd_q: PdQualifier,
    pub pd_status: Option<PdStatus>,
    pub pd_readable: bool,
    pub pd_errors: u32,
    pub current_cal: CurrentCal,
    pub current_mv: Option<u32>,
    pub current_a: Option<f64>,
    pub current_peak_a: f64,
    pub fpga: FpgaRt,
    pub gps: GpsRt,
    pub tm: TimeModel,
    pub mono: MonoMap,
    pub leap: LeapState,
    pub joiner: Joiner,
    pub events: SeqRing<FpgaEvent>,
    pub timemarks: SeqRing<TimeMark>,
    pub sessions: Sessions,
    pub display: DisplaySettings,
    pub dac_applied: Option<u16>,
    /// Bring-up diagnostic: force OCXO_EN off while leaving every other rail as the
    /// sequencer has it. The clock is reported present to the sequencer meanwhile, so
    /// it does not fault or drop the other loads. The time model resets as on any
    /// OCXO stop. Cleared on reboot.
    pub diag_ocxo_off: bool,
    /// Bring-up diagnostic text that replaces OLED rows 6-7 while `Some` (fixed buffers).
    pub diag_rows: Option<[LogLine; 2]>,
    /// After `diag_ocxo_off` is released, the clock stays masked as present until this
    /// time (ms): the sequencer's "no clock" timeout counts from state entry, which may
    /// be long past while the mask held, so the first poll after release faulted before
    /// the OCXO's ~27 ms start-up (OCXO_NO_CLOCK 14 ms after release, 2026-10-23).
    diag_mask_until_ms: u64,
    diag_was_off: bool,
    /// Bring-up diagnostic: sample the switched-current ADC every control loop instead of every 50 ms.
    pub adc_fast: bool,
    /// Failed DAC writes since boot; each blanks the LEDs for one loop.
    pub dac_errors: u32,
    /// (code, attempts) of the requested code that keeps failing; retries stop at 3.
    dac_failing: Option<(u16, u8)>,
    dac_retry_at_us: u64,
    oled_retry_ms: u64,
    pub oled_ready: bool,
    pub oled_contrast_applied: Option<u8>,
    pub oled_on_applied: Option<bool>,
    last_oled_ms: u64,
    /// UTC second shown on the OLED, so it redraws once per second, on the edge.
    oled_shown_s: Option<i64>,
    /// Mode of the frame on the panel, so a mode change redraws at once.
    oled_mode_shown: Option<crate::display::OledMode>,
    /// Active UTC offset (minutes) of the frame on the panel, so a timezone change redraws at once.
    oled_offset_shown: Option<i16>,
    /// Duration of the last full OLED write (~95 ms at 100 kHz I2C); the redraw starts
    /// early by part of this so the digits change on the second edge, not after it.
    oled_write_us: u64,
    pub trig_in: TrigIn,
    pub trig_out: TrigOutRt,
    pub log: SeqRing<LogLine>,
    /// Bumped whenever events/timemarks/state change (wakes long-polls/SSE).
    pub data_seq: u64,
    pub net_line: String,
    pub boot_us: u64,
    pub loops: u64,
    pub max_loop_us: u64,
    next_pd_ms: u64,
    next_adc_ms: u64,
    last_state: State,
    pub pps_isr: (u32, u64),
    pub trig_isr: (u32, u64),
}

/// Time of an FPGA record referenced to the external SMA connectors (`J6` / `J7`):
/// - `TrigOut`: shifted by `INPUT_CAPTURE_LATENCY_TICKS`, plus `cal.trig_out_delay_ns`.
/// - `TrigRise`/`TrigFall`: input-capture tick space, minus `cal.trig_in_delay_ns`.
/// - `Pps`/`Unknown`: direct input-capture tick space.
pub fn event_estimate(tm: &TimeModel, cal: &Calibration, kind: EventKind, tick: u64) -> Option<timemodel::Estimate> {
    match kind {
        EventKind::TrigOut => {
            let mut e = tm.tick_to_gps_shifted(tick, fpga::INPUT_CAPTURE_LATENCY_TICKS)?;
            e.gps_ns += cal.trig_out_delay_ns as i64;
            Some(e)
        }
        EventKind::TrigRise | EventKind::TrigFall => {
            let mut e = tm.tick_to_gps(tick)?;
            e.gps_ns -= cal.trig_in_delay_ns as i64;
            Some(e)
        }
        EventKind::Pps | EventKind::Unknown => tm.tick_to_gps(tick),
    }
}

pub fn hex(b: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for &x in b {
        s.push(D[(x >> 4) as usize] as char);
        s.push(D[(x & 15) as usize] as char);
    }
    s
}

impl App {
    pub fn new(cfg: AppConfig) -> Self {
        let cal = cfg.calibration;
        let cal_persisted = cfg.calibration_persisted;
        App {
            cal,
            cal_persisted,
            seq: Sequencer::new(cfg.power),
            inputs: Inputs::default(),
            outputs: Outputs::default(),
            requests: Requests::default(),
            pd_q: PdQualifier::default(),
            pd_status: None,
            pd_readable: false,
            pd_errors: 0,
            current_cal: CurrentCal::default(),
            current_mv: None,
            current_a: None,
            current_peak_a: 0.0,
            fpga: FpgaRt::default(),
            gps: GpsRt { conf: Configurator::new(), conf_for: 0, uart_baud: None, parser: Parser::new(), nmea: NmeaStatus::default(), pvt: None, pvt_rx_us: 0, tim_tp: None, tim_tp_rx_us: 0, timegps: None, timeutc: None, timels: None, last_rx_us: 0, frames: 0, tm2_count: 0, raw: SeqRing::new(cfg.raw_cap), pkts: Vec::with_capacity(16), timels_poll_ms: 0 },
            tm: TimeModel::with_config(cfg.nominal_tick_hz, cfg.time),
            mono: MonoMap::default(),
            leap: LeapState::default(),
            joiner: Joiner::new(cfg.join),
            events: SeqRing::new(cfg.events_cap),
            timemarks: SeqRing::new(cfg.timemarks_cap),
            sessions: Sessions::new(cfg.session_cap),
            display: cfg.display,
            dac_applied: None,
            diag_ocxo_off: false,
            diag_rows: None,
            diag_mask_until_ms: 0,
            diag_was_off: false,
            adc_fast: false,
            dac_errors: 0,
            dac_failing: None,
            dac_retry_at_us: 0,
            oled_retry_ms: 0,
            oled_ready: false,
            oled_contrast_applied: None,
            oled_on_applied: None,
            last_oled_ms: 0,
            oled_shown_s: None,
            oled_mode_shown: None,
            oled_offset_shown: None,
            oled_write_us: 100_000,
            trig_in: TrigIn { enabled: true, both_edges: true },
            trig_out: TrigOutRt::default(),
            log: SeqRing::new(48),
            data_seq: 0,
            net_line: String::new(),
            boot_us: 0,
            loops: 0,
            max_loop_us: 0,
            next_pd_ms: 0,
            next_adc_ms: 0,
            last_state: State::Safe,
            pps_isr: (0, 0),
            trig_isr: (0, 0),
            cfg,
        }
    }

    /// BOOT_SAFE: latch every switched enable low, FPGA held in reset,
    /// UART and display bus released (high impedance).
    pub fn init<H: Hal>(&mut self, hal: &mut H) {
        hal.set_load_enable(false);
        hal.set_gps_enable(false);
        hal.set_ocxo_enable(false);
        hal.set_gps_reset(false);
        hal.gps_uart_detach();
        let _ = hal.display_bus_enable(false);
        hal.fpga_hold_reset();
        self.boot_us = hal.now_us();
        self.log_line(hal.now_us(), "BOOT_SAFE latched: enables low, FPGA in reset, UART/display bus hi-Z");
    }

    pub fn log_line(&mut self, now_us: u64, s: &str) {
        use core::fmt::Write as _;
        let mut l = LogLine::new();
        let _ = write!(l, "{:>10.3} {}", now_us as f64 / 1e6, s);
        self.log.push(l);
    }

    pub fn poll<H: Hal>(&mut self, hal: &mut H) {
        let t0 = hal.now_us();
        let now_ms = t0 / 1000;
        self.loops += 1;
        self.sample_power(hal, now_ms);
        if self.outputs.fpga_load && self.fpga.loaded_for != self.seq.fpga_load_id {
            self.load_fpga(hal);
        }
        if self.fpga.ready {
            self.service_fpga(hal);
        }
        self.service_gps(hal);

        self.inputs = self.gather_inputs(hal.now_us());
        let r = self.requests;
        self.requests = Requests::default();
        self.inputs.clear_fault = r.clear_fault;
        self.inputs.shutdown = r.shutdown;
        self.inputs.start = r.start;
        if r.gps_reconfigure && self.gps.conf_for == self.seq.gps_config_id {
            self.gps.conf_for = 0; // restart the transaction on next poll
            self.gps.conf = Configurator::new();
        }
        if self.diag_was_off && !self.diag_ocxo_off {
            self.diag_mask_until_ms = now_ms + DIAG_RELEASE_GRACE_MS;
        }
        self.diag_was_off = self.diag_ocxo_off;
        if now_ms < self.diag_mask_until_ms {
            self.inputs.ocxo_ok = true;
            self.inputs.pll_locked = true;
        }
        let mut o = self.seq.step(now_ms, &self.inputs);
        if self.diag_ocxo_off {
            o.ocxo_en = false;
        }
        if self.seq.state != self.last_state {
            let tr = self.seq.history.back().copied();
            if let Some(tr) = tr {
                self.log_line(t0, &format!("{:?} -> {:?} ({}){}", tr.from, tr.to, tr.reason, tr.fault.map(|f| format!(" fault={f:?}")).unwrap_or_default()));
            }
            if self.last_state == State::Run {
                self.sessions.note_uncalibrated();
            }
            self.last_state = self.seq.state;
            self.data_seq += 1;
        }
        self.apply_outputs(hal, o);
        self.service_display(hal, now_ms);
        self.pps_isr = hal.pps_isr();
        self.trig_isr = hal.trig_isr();
        let dt = hal.now_us().saturating_sub(t0);
        self.max_loop_us = self.max_loop_us.max(dt);
    }

    // ------------------------------------------------------------ power telemetry

    fn sample_power<H: Hal>(&mut self, hal: &mut H, now_ms: u64) {
        if now_ms >= self.next_pd_ms {
            self.next_pd_ms = now_ms + 100;
            let read = |hal: &mut H| -> Option<PdRaw> {
                Some(PdRaw { status0: hal.pd_read(pd::REG_PD_STATUS0).ok()?, status1: hal.pd_read(pd::REG_PD_STATUS1).ok()?, src_pdo_5v: hal.pd_read(pd::REG_SRC_PDO_5V).ok()? })
            };
            match (read(hal), read(hal)) {
                (Some(a), Some(b)) => {
                    self.pd_readable = true;
                    self.pd_q.feed_min(now_ms, a, b, self.cfg.pd_min_ma);
                    self.pd_status = Some(PdStatus::decode(a));
                }
                _ => {
                    self.pd_errors += 1;
                    self.pd_readable = false;
                    self.pd_q.reset();
                }
            }
        }
        if now_ms >= self.next_adc_ms {
            self.next_adc_ms = now_ms + if self.adc_fast { 0 } else { 50 };
            self.current_mv = hal.adc_current_mv();
            self.current_a = self.current_mv.map(|mv| self.current_cal.amps(mv));
            if let Some(a) = self.current_a {
                self.current_peak_a = self.current_peak_a.max(a);
            }
        }
    }

    // ------------------------------------------------------------ FPGA

    fn load_fpga<H: Hal>(&mut self, hal: &mut H) {
        self.fpga.loaded_for = self.seq.fpga_load_id;
        self.fpga.ready = false;
        self.fpga.verify_error = None;
        let now = hal.now_us();
        let r = hal.fpga_load(self.cfg.bitstream);
        self.fpga.load = Some(r);
        match r {
            Ok(rep) => {
                self.log_line(now, &format!("FPGA configured: {} bytes crc32={:08x}", rep.bytes, rep.crc32));
                let mut f = Fpga::new(HalSpi(hal));
                // safe outputs before anything else, then the ABI checks
                let _ = f.set_control(Control::safe());
                match f.verify() {
                    Ok(info) => {
                        let _ = f.kick_watchdog();
                        self.fpga.info = Some(info);
                        self.fpga.ready = true;
                        self.fpga.comm_ok = true;
                        self.fpga.control = Control::safe();
                        self.fpga.phase_inc = 0;
                        self.fpga.align_preset = 0;
                        if info.abi_version >= fpga::ABI_ALIGN_PRESET {
                            let preset = self.cal.display_align_preset(info.tick_hz);
                            if f.write(fpga::reg::ALIGN_PRESET, preset).is_ok() {
                                self.fpga.align_preset = preset;
                            }
                        }
                        self.tm.set_nominal_hz(info.tick_hz);
                        self.tm.reset();
                        self.mono.clear();
                        self.joiner.reset();
                        self.sessions.note_discontinuity();
                        self.log_line(now, &format!("FPGA ABI {:08x} build {:08x} tick_hz {} align_preset {}", info.abi_version, info.build_id, info.tick_hz, self.fpga.align_preset));
                    }
                    Err(e) => {
                        self.fpga.verify_error = Some(e);
                        self.log_line(now, &format!("FPGA verify failed: {e:?}"));
                        hal.fpga_hold_reset();
                    }
                }
            }
            Err(e) => {
                self.log_line(now, &format!("FPGA load failed: {e:?}"));
                hal.fpga_hold_reset();
            }
        }
    }

    fn service_fpga<H: Hal>(&mut self, hal: &mut H) {
        let now_us = hal.now_us();
        let now_ms = now_us / 1000;
        let mut f = Fpga::new(HalSpi(hal));
        let mut ok = true;
        let was_running = self.fpga.status.ocxo_ok && self.fpga.status.pll_locked;
        match f.status() {
            Ok(s) => self.fpga.status = s,
            Err(_) => ok = false,
        }
        if ok && was_running && !(self.fpga.status.ocxo_ok && self.fpga.status.pll_locked) {
            // gateware resets the whole timebase domain on clock loss (TICK restarts at 0,
            // FIFO cleared, trigger-out disarmed): a new session for every consumer
            self.tm.reset();
            self.mono.clear();
            self.joiner.reset();
            self.sessions.note_discontinuity();
            self.fpga.phase_inc = 0;
            self.trig_out.armed = false;
            self.log_line(now_us, "FPGA timebase lost (ocxo_ok/pll_locked low): time model reset");
        }
        if ok && now_ms >= self.fpga.last_kick_ms + fpga::WATCHDOG_KICK_MS {
            ok &= f.kick_watchdog().is_ok();
            self.fpga.last_kick_ms = now_ms;
        }
        if ok && now_ms >= self.fpga.last_id_ms + 2_000 {
            self.fpga.last_id_ms = now_ms;
            ok &= matches!(f.read(fpga::reg::ID), Ok(fpga::ID_VALUE));
        }
        if ok && self.align_preset_supported() {
            let desired = self.cal.display_align_preset(self.tm.nominal_hz());
            if desired != self.fpga.align_preset && f.write(fpga::reg::ALIGN_PRESET, desired).is_ok() {
                self.fpga.align_preset = desired;
            }
        }
        // drain the FIFO (bounded per loop)
        let mut drained = Vec::new();
        for _ in 0..4 {
            match f.read_fifo(32) {
                Ok(v) => {
                    let n = v.len();
                    drained.extend(v);
                    if n < 32 {
                        break;
                    }
                }
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && self.fpga.status.fifo_overflow {
            self.fpga.overflows += 1;
            let _ = f.clear_overflow(self.fpga.control);
        }
        // tick <-> monotonic pairing for "now" (NTP, /api/time)
        if ok && now_ms >= self.fpga.last_sample_ms + 100 && self.fpga.status.ocxo_ok {
            self.fpga.last_sample_ms = now_ms;
            let a = f.spi.0.now_us();
            if let Ok(t) = f.tick() {
                let b = f.spi.0.now_us();
                self.fpga.tick = t;
                self.mono.add((a + b) / 2, t, self.tm.nominal_hz());
            }
            if let Ok(c) = f.read(fpga::reg::TRIG_COUNT) {
                self.fpga.trig_count = c;
            }
            if let Ok(w) = f.read(fpga::reg::DISPLAY_WORD) {
                self.fpga.display_word = w as u16;
            }
        }
        if !self.fpga.status.ocxo_ok {
            self.mono.clear();
        }
        self.fpga.comm_ok = ok;
        if !ok {
            self.fpga.comm_errors += 1;
        }
        let mut new_pps = false;
        for r in drained {
            self.fpga.records += 1;
            if r.overflow_before() {
                self.joiner.reset();
            }
            if r.kind == EventKind::Pps {
                self.tm.on_pps(r.pps_count, r.tick);
                new_pps = true;
            }
            if r.kind == EventKind::TrigOut {
                self.trig_out.pulses_seen += 1;
            }
            let est = event_estimate(&self.tm, &self.cal, r.kind, r.tick);
            let ev = FpgaEvent::new(&r, now_us, est);
            self.joiner.on_fpga(&ev);
            self.sessions.on_event(&ev);
            self.events.push(ev);
            self.data_seq += 1;
        }
        if new_pps {
            let tm = &self.tm;
            let cal = &self.cal;
            self.joiner.refine_with(|t| event_estimate(tm, cal, EventKind::TrigRise, t));
            self.sessions.refine_with(|t| event_estimate(tm, cal, EventKind::TrigRise, t));
            for (_, e) in self.events.iter_mut() {
                if !e.final_time {
                    e.refine(event_estimate(tm, cal, e.kind, e.tick));
                }
            }
            // optical phase increment from the filtered tick rate
            let mut f = Fpga::new(HalSpi(hal));
            if let Ok(p) = f.pps() {
                self.fpga.pps = p;
            }
            if self.tm.stats().anchors >= 2 {
                let inc = fpga::phase_inc(self.tm.ticks_per_second());
                if inc != self.fpga.phase_inc && f.write(fpga::reg::PHASE_INC, inc).is_ok() {
                    self.fpga.phase_inc = inc;
                }
            }
            // firmware-side pulse count limit
            if let Some(plan) = self.trig_out.plan {
                if let Some(n) = plan.count {
                    if self.trig_out.armed && self.trig_out.pulses_seen >= n {
                        self.trig_out.armed = false;
                    }
                }
            }
        }
        if let Some(plan) = self.trig_out.plan {
            if let Some(n) = plan.count {
                if self.trig_out.armed && self.trig_out.pulses_seen >= n {
                    self.trig_out.armed = false;
                }
            }
        }
    }

    // ------------------------------------------------------------ GPS

    fn apply_gps_actions<H: Hal>(&mut self, hal: &mut H, acts: Vec<Action>) {
        for a in acts {
            match a {
                Action::Send(b) => {
                    let _ = hal.gps_uart_write(&b);
                }
                Action::SetBaud(baud) => {
                    if self.gps.uart_baud != Some(baud) && hal.gps_uart_attach(baud).is_ok() {
                        self.gps.uart_baud = Some(baud);
                        self.gps.parser.reset();
                    }
                }
                Action::Flush => hal.gps_uart_flush(),
            }
        }
    }

    fn service_gps<H: Hal>(&mut self, hal: &mut H) {
        if self.gps.uart_baud.is_none() {
            return;
        }
        let now_us = hal.now_us();
        let now_ms = now_us / 1000;
        if self.outputs.gps_configure && self.gps.conf_for != self.seq.gps_config_id {
            self.gps.conf_for = self.seq.gps_config_id;
            let acts = self.gps.conf.start_with_cable_delay(now_ms, Some(self.cal.ant_cable_delay_ns));
            self.log_line(now_us, &format!("GPS: configuration transaction started (cable_delay={} ns)", self.cal.ant_cable_delay_ns));
            self.apply_gps_actions(hal, acts);
        } else if self.gps.conf.done() && self.gps.conf.target_ant_cable_delay_ns != Some(self.cal.ant_cable_delay_ns) {
            let acts = self.gps.conf.apply_cable_delay(now_ms, self.cal.ant_cable_delay_ns);
            self.log_line(now_us, &format!("GPS: applying live cable delay {} ns", self.cal.ant_cable_delay_ns));
            self.apply_gps_actions(hal, acts);
        }
        let mut buf = [0u8; 512];
        let mut packets = core::mem::take(&mut self.gps.pkts);
        packets.clear();
        for _ in 0..8 {
            let n = hal.gps_uart_read(&mut buf);
            if n == 0 {
                break;
            }
            self.gps.last_rx_us = now_us;
            self.gps.parser.push_slice(&buf[..n], &mut packets);
        }
        for p in packets.drain(..) {
            match p {
                Packet::Nmea(s) => {
                    self.gps.nmea.feed(&s);
                    self.gps.parser.recycle_nmea(s);
                }
                Packet::Ubx(f) => {
                    self.gps.frames += 1;
                    if self.gps.conf.active() {
                        let acts = self.gps.conf.on_frame(now_ms, &f);
                        self.apply_gps_actions(hal, acts);
                        if self.gps.conf.done() {
                            self.log_line(now_us, &format!("GPS configured: {} items verified, cal {:?}", self.gps.conf.items_ok, self.gps.conf.cal));
                        } else if self.gps.conf.failed() {
                            self.log_line(now_us, &format!("GPS configuration failed: {:?}", self.gps.conf.failure));
                        }
                    }
                    self.handle_frame(hal, &f, now_us);
                    self.gps.parser.recycle(f);
                }
            }
        }
        self.gps.pkts = packets;
        let acts = self.gps.conf.tick(now_ms);
        if !acts.is_empty() {
            self.apply_gps_actions(hal, acts);
        }
        if self.gps.conf.done() && now_ms >= self.gps.timels_poll_ms {
            self.gps.timels_poll_ms = now_ms + 60_000;
            let _ = hal.gps_uart_write(&ubx::poll(ubx::class::NAV, ubx::id::NAV_TIMELS));
        }
    }

    fn gps_time_valid(&self, now_us: u64) -> bool {
        let fresh = |rx: u64| now_us.saturating_sub(rx) < 3_000_000;
        self.gps.pvt.is_some_and(|p| p.date_time_valid() && p.fully_resolved() && p.gnss_fix_ok() && fresh(self.gps.pvt_rx_us))
    }

    fn handle_frame<H: Hal>(&mut self, hal: &mut H, f: &ubx::Frame, now_us: u64) {
        let keep_raw = matches!((f.class, f.id), (ubx::class::TIM, _) | (ubx::class::NAV, ubx::id::NAV_PVT) | (ubx::class::NAV, ubx::id::NAV_TIMEGPS) | (ubx::class::NAV, ubx::id::NAV_TIMELS));
        if keep_raw {
            let mut payload = [0u8; RAW_MAX];
            let n = f.payload.len().min(RAW_MAX);
            payload[..n].copy_from_slice(&f.payload[..n]);
            self.gps.raw.push(RawFrame { rx_us: now_us, class: f.class, id: f.id, len: f.payload.len().min(u16::MAX as usize) as u16, payload });
        }
        match (f.class, f.id) {
            (ubx::class::NAV, ubx::id::NAV_PVT) => {
                if let Ok(p) = NavPvt::decode(f) {
                    self.gps.pvt = Some(p);
                    self.gps.pvt_rx_us = now_us;
                    if p.date_time_valid() {
                        self.tm.receiver_tacc_ns = p.t_acc_ns.min(1_000_000_000);
                    }
                }
            }
            (ubx::class::NAV, ubx::id::NAV_TIMEGPS) => {
                if let Ok(g) = NavTimeGps::decode(f) {
                    if g.leap_valid() {
                        self.leap.current = Some(g.leap_s);
                    }
                    self.gps.timegps = Some(g);
                }
            }
            (ubx::class::NAV, ubx::id::NAV_TIMEUTC) => {
                if let Ok(u) = NavTimeUtc::decode(f) {
                    self.gps.timeutc = Some(u);
                }
            }
            (ubx::class::NAV, ubx::id::NAV_TIMELS) => {
                if let Ok(ls) = NavTimeLs::decode(f) {
                    if ls.curr_ls_valid() {
                        self.leap.current = Some(ls.curr_ls);
                    }
                    self.leap.pending = None;
                    if ls.event_valid() && ls.ls_change != 0 && ls.time_to_ls_event_s > 0 {
                        if let Some(g) = self.gps.timegps.filter(|g| g.week_valid()) {
                            let now_s = g.week as i64 * gpstime::SECONDS_PER_WEEK + ls.itow_ms as i64 / 1000;
                            self.leap.pending = Some((ls.ls_change, now_s + ls.time_to_ls_event_s as i64));
                        }
                    }
                    self.gps.timels = Some(ls);
                }
            }
            (ubx::class::TIM, ubx::id::TIM_TP) => {
                if let Ok(tp) = TimTp::decode(f) {
                    self.gps.tim_tp = Some(tp);
                    self.gps.tim_tp_rx_us = now_us;
                    let valid = tp.tp_locked() && self.gps_time_valid(now_us);
                    if let (Some(pulse), true) = (tp.pulse_gps_ns(), self.fpga.ready) {
                        let mut fp = Fpga::new(HalSpi(hal));
                        let snap = (|| -> Option<(u64, PpsSnapshot)> {
                            let now_tick = fp.tick().ok()?;
                            let p = fp.pps().ok()?;
                            Some((now_tick, p))
                        })();
                        if let Some((now_tick, p)) = snap {
                            let latest = (p.tick != 0 || p.count != 0).then_some(Anchor { count: p.count, tick: p.tick });
                            let was = self.tm.is_associated();
                            self.tm.on_tim_tp(pulse, tp.q_err_valid().then_some(tp.q_err_ps), now_tick, latest, valid);
                            if !was && self.tm.is_associated() {
                                self.log_line(now_us, &format!("PPS epoch associated: offset {:?}", self.tm.stats().offset));
                                let tm = &self.tm;
                                let cal = &self.cal;
                                self.joiner.refine_with(|t| event_estimate(tm, cal, EventKind::TrigRise, t));
                            }
                        }
                    }
                }
            }
            (ubx::class::TIM, ubx::id::TIM_TM2) => {
                if let Ok(t) = TimTm2::decode(f) {
                    self.gps.tm2_count += 1;
                    let m = self.joiner.on_tm2_calibrated(t, now_us, self.cal.trig_in_delay_ns as i64);
                    self.timemarks.push(m);
                    self.data_seq += 1;
                }
            }
            (ubx::class::MON, ubx::id::MON_VER) => {
                if let Ok(mv) = ubx::MonVer::decode(f) {
                    self.gps.conf.mon_ver = Some(mv);
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ sequencing

    fn gather_inputs(&self, now_us: u64) -> Inputs {
        let st = self.pd_status.unwrap_or_default();
        let time_ok = self.tm.qualified() && self.gps_time_valid(now_us) && self.leap.current.is_some() && self.tm.lock(self.fpga.tick.max(self.mono.tick_at(now_us).unwrap_or(0))) == Lock::Locked;
        Inputs {
            pd_readable: self.pd_readable,
            pd_attached: st.attached,
            pd_authorized: self.pd_q.authorized(),
            pd_over_voltage: st.over_voltage(),
            current_a: self.current_a,
            fpga_ready: self.fpga.ready,
            fpga_load_failed: matches!(self.fpga.load, Some(Err(_))),
            fpga_abi_failed: self.fpga.verify_error.is_some(),
            fpga_comm_ok: self.fpga.comm_ok,
            fpga_watchdog_expired: self.fpga.status.watchdog_expired,
            ocxo_ok: self.fpga.status.ocxo_ok || self.diag_ocxo_off,
            pll_locked: self.fpga.status.pll_locked || self.diag_ocxo_off,
            gps_configured: self.gps.conf.done() && self.gps.conf_for == self.seq.gps_config_id,
            time_qualified: time_ok,
            ..Default::default()
        }
    }

    /// Whether the loaded FPGA image can Gray-code the time word (ABI 1.1+).
    pub fn gray_supported(&self) -> bool {
        self.fpga.info.is_some_and(|i| i.abi_version >= fpga::ABI_DISPLAY_GRAY)
    }

    /// Whether the loaded FPGA image supports `ALIGN_PRESET` (ABI 1.2+).
    pub fn align_preset_supported(&self) -> bool {
        self.fpga.info.is_some_and(|i| i.abi_version >= fpga::ABI_ALIGN_PRESET)
    }

    /// Replace the active calibration artifact. On the next poll, `ALIGN_PRESET`
    /// and MAX-M10S `CFG-TP-ANT_CABLEDELAY` are synced automatically if changed.
    pub fn set_calibration(&mut self, cal: Calibration, persisted: bool) {
        self.cal = cal;
        self.cal_persisted = persisted;
        self.data_seq += 1;
    }

    fn desired_control(&self, o: &Outputs) -> Control {
        let mut c = Control::safe();
        if !self.fpga.ready {
            return c;
        }
        let allowed = match self.display.mode {
            DisplayMode::Time => o.display_allowed,
            DisplayMode::Pattern | DisplayMode::Walk => o.test_display_allowed,
            DisplayMode::Blank => false,
        };
        if allowed {
            c.display_enable = true;
            c.display_mode = self.display.mode;
        }
        c.pps_align = self.display.pps_align;
        // only on gateware that has the bit; post_display refuses the setting otherwise
        c.display_gray = self.display.code == crate::display::LedCode::Gray && self.gray_supported();
        c.trig_in_enable = o.trig_in_available && self.trig_in.enabled;
        c.trig_in_both_edges = self.trig_in.both_edges;
        let out_ok = o.trig_out_allowed || self.trig_out.plan.is_some_and(|p| p.uncalibrated_ok && o.test_display_allowed);
        c.trig_out_enable = self.trig_out.armed && out_ok;
        c
    }

    fn write_control<H: Hal>(&mut self, hal: &mut H, c: Control) {
        if !self.fpga.ready || c == self.fpga.control {
            return;
        }
        let mut f = Fpga::new(HalSpi(hal));
        if c.display_mode == DisplayMode::Pattern {
            let _ = f.write(fpga::reg::PATTERN, self.display.pattern as u32);
        }
        if f.set_control(c).is_ok() {
            self.fpga.control = c;
        } else {
            self.fpga.comm_ok = false;
        }
    }

    fn apply_outputs<H: Hal>(&mut self, hal: &mut H, o: Outputs) {
        let p = self.outputs;
        let now_us = hal.now_us();
        let desired = self.desired_control(&o);
        // 1. blank / disarm first if anything is being withdrawn
        let cur = self.fpga.control.bits();
        if cur & !desired.bits() != 0 {
            let safe = Control::from_bits(cur & desired.bits());
            self.write_control(hal, safe);
        }
        // 2-7. turn-offs in the safe order
        if p.gps_uart && !o.gps_uart || (self.gps.uart_baud.is_some() && !o.gps_uart) {
            hal.gps_uart_detach();
            self.gps.uart_baud = None;
        }
        if o.gps_reset != p.gps_reset {
            hal.set_gps_reset(o.gps_reset);
        }
        if p.gps_en && !o.gps_en {
            hal.set_gps_enable(false);
        }
        if p.ocxo_en && !o.ocxo_en {
            // mark clock/time invalid before stopping the oscillator
            self.tm.reset();
            self.mono.clear();
            self.joiner.reset();
            self.sessions.note_discontinuity();
            hal.set_ocxo_enable(false);
        }
        if p.display_bus && !o.display_bus {
            let _ = hal.display_bus_enable(false);
            self.oled_ready = false;
            self.dac_applied = None;
            self.oled_contrast_applied = None;
            self.oled_on_applied = None;
        }
        if p.load_en && !o.load_en {
            hal.set_load_enable(false);
            self.log_line(now_us, "switched loads off");
        }
        // turn-ons in the safe order
        if o.load_en && !p.load_en {
            hal.set_load_enable(true);
            self.log_line(now_us, "GPIO4 load enable on");
        }
        if o.display_bus && !p.display_bus
            && hal.display_bus_enable(true).is_err() {
                self.log_line(now_us, "display bus enable failed");
            }
        if o.gps_en && !p.gps_en {
            hal.set_gps_enable(true);
            self.log_line(now_us, "GPIO6 GPS enable on (UART stays hi-Z during startup)");
        }
        if o.gps_uart && self.gps.uart_baud.is_none() && !o.gps_reset {
            let b = if self.gps.conf.done() { self.gps.conf.baud } else { crate::m10::INITIAL_BAUD };
            if hal.gps_uart_attach(b).is_ok() {
                self.gps.uart_baud = Some(b);
                self.gps.parser.reset();
            }
        }
        if o.ocxo_en && !p.ocxo_en {
            hal.set_ocxo_enable(true);
            self.log_line(now_us, "GPIO5 OCXO enable on");
        }
        if !self.fpga.ready && p.fpga_load && !o.fpga_load {
            hal.fpga_hold_reset();
        }
        self.outputs = o;
        // Brightness change: one MCP4725 fast write. The LEDs are not blanked around it:
        // the write is a single monotonic step (no intermediate codes) and LED_VDD slews
        // through ~800 uF of bulk capacitance, whereas a ~1 ms blank of all 64 LEDs was a
        // visible flicker on every step.
        // A failing DAC is retried 3 times, 500 ms apart, then left alone until a new
        // code is requested: retrying every loop blanked the LEDs at 100 Hz (flicker).
        let code = self.display.dac_code;
        let gave_up = self.dac_failing.is_some_and(|(c, n)| c == code && n >= 3);
        if o.display_bus && self.dac_applied != Some(code) && !gave_up && now_us >= self.dac_retry_at_us {
            if hal.display_i2c_write(display::DAC_ADDR, &display::mcp4725_fast_write(code)).is_ok() {
                self.dac_applied = Some(code);
                self.dac_failing = None;
            } else {
                self.dac_errors += 1;
                let n = match self.dac_failing {
                    Some((c, n)) if c == code => n + 1,
                    _ => 1,
                };
                self.dac_failing = Some((code, n));
                self.dac_retry_at_us = now_us + 500_000;
                if n >= 3 {
                    self.log_line(now_us, &format!("DAC write failed 3x for code {code}; brightness left at {:?}", self.dac_applied));
                }
            }
        }
        // Disable the previous schedule, enable the permitted output, then commit
        // the new AT_HI arm toggle. The tick domain discards an arm received while
        // disabled; enabling only after schedule_output loses the request in CDC.
        if self.trig_out.pending_write && self.fpga.ready {
            if let Some(plan) = self.trig_out.plan {
                let mut f = Fpga::new(HalSpi(hal));
                let mut c = self.fpga.control;
                c.trig_out_enable = false;
                let allowed = o.trig_out_allowed || (plan.uncalibrated_ok && o.test_display_allowed);
                let result = f.set_control(c).and_then(|_| {
                    // Disable has cleared the old arm/periodic state. Enabling
                    // alone cannot start a pulse; AT_HI is the commit below.
                    c.trig_out_enable = allowed;
                    f.set_control(c)?;
                    f.schedule_output(plan.at_tick, plan.width_ticks, plan.period_ticks)
                });
                self.fpga.control = c;
                match result {
                    Ok(()) if allowed => {
                        self.trig_out.armed = true;
                        self.trig_out.pulses_seen = 0;
                        self.trig_out.last_error = None;
                    }
                    Ok(()) => {
                        self.trig_out.armed = false;
                        self.trig_out.last_error = Some("trigger output no longer allowed".into());
                    }
                    Err(e) => {
                        self.trig_out.armed = false;
                        self.trig_out.last_error = Some(format!("SPI error {}", e.0));
                    }
                }
            }
            self.trig_out.pending_write = false;
        }
        // final control word (enables after rails are up)
        let desired = self.desired_control(&o);
        if desired.display_mode == DisplayMode::Pattern && self.fpga.ready {
            let mut f = Fpga::new(HalSpi(hal));
            let _ = f.write(fpga::reg::PATTERN, self.display.pattern as u32);
        }
        self.write_control(hal, desired);
    }

    // ------------------------------------------------------------ OLED

    fn service_display<H: Hal>(&mut self, hal: &mut H, now_ms: u64) {
        if !self.outputs.display_bus {
            return;
        }
        if !self.oled_ready {
            // Absent or unanswering OLED (it is fitted by hand): retry the init every 5 s,
            // not every 10 ms loop. Every failed transfer costs heap in the IDF I2C error path.
            if now_ms < self.oled_retry_ms {
                return;
            }
            self.oled_retry_ms = now_ms + 5_000;
            // module power-up delay is covered by the LOAD_ON settle time
            let mut ok = oled::with_command(&oled::INIT, |c| hal.display_i2c_write(oled::ADDR, c).is_ok());
            let fb = Framebuffer::default();
            fb.for_each_write(|w| {
                ok &= hal.display_i2c_write(oled::ADDR, w).is_ok();
                true // write every page even after a failure, as before
            });
            self.oled_ready = ok;
            self.oled_on_applied = None;
            if !ok {
                return;
            }
        }
        if self.oled_on_applied != Some(self.display.oled_on) || self.oled_contrast_applied != Some(self.display.oled_contrast) {
            let cmd = [0x81, self.display.oled_contrast, if self.display.oled_on { oled::DISPLAY_ON } else { oled::DISPLAY_OFF }];
            if oled::with_command(&cmd, |c| hal.display_i2c_write(oled::ADDR, c).is_ok()) {
                self.oled_on_applied = Some(self.display.oled_on);
                self.oled_contrast_applied = Some(self.display.oled_contrast);
            }
        }
        if !self.display.oled_on {
            return;
        }
        // Once per second. With valid UTC, render the coming second and start the write
        // early: the digit pages (the first 6 of 8) land centred on the second edge.
        let at_us = hal.now_us() + self.oled_write_us * 3 / 8;
        let shown = self.time_now(at_us).and_then(|t| t.utc).map(|u| u.unix_ns.div_euclid(NS_PER_S));
        let active_offset = self.display.active_utc_offset_min();
        let mode_changed = self.oled_mode_shown != Some(self.display.oled_mode) || self.oled_offset_shown != Some(active_offset);
        match shown {
            _ if mode_changed => {}
            Some(s) if self.oled_shown_s == Some(s) => return,
            None if now_ms < self.last_oled_ms + 1_000 => return,
            _ => {}
        }
        self.last_oled_ms = now_ms;
        self.oled_shown_s = shown;
        self.oled_mode_shown = Some(self.display.oled_mode);
        self.oled_offset_shown = Some(active_offset);
        let fb = self.render_oled(at_us);
        let t0 = hal.now_us();
        if !fb.for_each_write(|w| hal.display_i2c_write(oled::ADDR, w).is_ok()) {
            self.oled_ready = false;
            return;
        }
        self.oled_write_us = hal.now_us().saturating_sub(t0).clamp(5_000, 400_000);
    }

    /// 128x64 OLED: `hh:mm:ss` (UTC or configured local offset) in seven-segment digits over
    /// the top 48 rows, and two text rows below that rotate through the other readouts every
    /// 3 s. A fault pins row 6 (inverted) and row 7 then rotates one line at a time.
    pub fn render_oled(&self, now_us: u64) -> Framebuffer {
        use core::fmt::Write as _;
        // Every line is formatted into a fixed LogLine on the stack: no heap per refresh.
        let mut fb = Framebuffer::default();
        let tn = self.time_now(now_us);
        let st = self.seq.state;
        let valid = matches!(st, State::Run | State::TimeAcquire);
        let utc = tn.and_then(|t| t.utc.map(|u| (t, u))).filter(|_| valid);
        let tz_off = self.display.active_utc_offset_min();
        let mut tz_tag = LogLine::new();
        let _ = display::write_tz_label(&mut tz_tag, tz_off);
        let warming = self.seq.fault.is_none()
            && (matches!(st, State::WaitPower | State::FpgaSafe | State::PowerAuthorized | State::LoadOn | State::GpsOn | State::OcxoWarming)
                || (st == State::TimeAcquire && utc.is_none()));
        if self.display.oled_mode == crate::display::OledMode::Stack {
            // hh:mm:ss in the 5x7 font on all eight rows, two per row (21 columns): 16 copies.
            let mut l = LogLine::new();
            let _ = match utc {
                Some((_, u)) => {
                    let c = gpstime::civil_with_offset(u, tz_off);
                    write!(l, " {0:02}:{1:02}:{2:02}   {0:02}:{1:02}:{2:02}", c.hour, c.min, c.sec)
                }
                None => write!(l, " --:--:--   --:--:--"),
            };
            for r in 0..oled::PAGES {
                fb.text(0, r, l.as_str());
            }
            if let Some(f) = self.seq.fault {
                // a fault still takes the bottom row
                let mut l = LogLine::new();
                let _ = write!(l, "FAULT {f:?}");
                fb.buf[7 * oled::WIDTH..].fill(0);
                fb.text(0, 7, l.as_str());
                fb.invert_row(7);
            }
            return fb;
        }
        fb.big_clock(utc.map(|(_, u)| {
            let c = gpstime::civil_with_offset(u, tz_off);
            (c.hour, c.min, c.sec)
        }));

        let mut lines: [LogLine; 8] = core::array::from_fn(|_| LogLine::new());
        let mut n = 0;
        let mut push = |args: core::fmt::Arguments<'_>| {
            let _ = lines[n].write_fmt(args);
            n += 1;
        };
        match (st, utc) {
            (_, Some((t, u))) => {
                let c = gpstime::civil_with_offset(u, tz_off);
                let lbl = match t.lock {
                    Lock::Holdover => "HOLDOVER",
                    _ if st == State::Run => tz_tag.as_str(),
                    _ => "ACQUIRING",
                };
                push(format_args!("{:04}-{:02}-{:02} {}", c.year, c.month, c.day, tz_tag.as_str()));
                // fixed-width label and value (21 OLED columns): "ACQUIRING +-123.45 us"
                push(format_args!("{lbl:<9} +-{}", gpstime::FixedDur(t.uncertainty_ns)));
            }
            // start-up: one pinned "WARMING UP" row (below) instead of state and blocked notices
            _ if warming => {}
            _ => push(format_args!("NO VALID TIME")),
        }
        if !warming {
            let mut l = LogLine::new();
            let _ = write!(l, "{}{:?}", if self.cfg.bench { "BENCH " } else { "" }, st);
            l.make_ascii_uppercase();
            push(format_args!("{}", l.as_str()));
        }
        let ocxo = if self.fpga.status.ocxo_ok { "OCXO" } else { "----" };
        match self.gps.pvt {
            Some(p) => push(format_args!("GPS {}D {}sv {ocxo}", p.fix_type, p.num_sv)),
            None => push(format_args!("GPS -- {ocxo}")),
        }
        // borrow, don't clone: the ring holds ~100 records
        match self.events.iter().rev().find(|(_, e)| e.kind == EventKind::TrigRise) {
            Some((_, e)) => match e.gps_ns {
                Some(g) => push(format_args!("IN #{} +{:.6}s", e.fpga_seq, g.rem_euclid(NS_PER_S) as f64 / 1e9)),
                None => push(format_args!("IN #{} rel", e.fpga_seq)),
            },
            None => push(format_args!("IN --")),
        }
        match (self.pd_status, self.current_a) {
            (Some(s), Some(a)) => push(format_args!("{}V/{:.1}A sw {a:.2}A", s.voltage_mv / 1000, s.current_ma as f64 / 1000.0)),
            (Some(s), None) => push(format_args!("{}V/{:.1}A", s.voltage_mv / 1000, s.current_ma as f64 / 1000.0)),
            (None, Some(a)) => push(format_args!("PD ? sw {a:.2}A")),
            (None, None) => push(format_args!("PD ?")),
        }
        if !self.net_line.is_empty() {
            push(format_args!("{}", self.net_line));
        }
        if let Some(b) = self.seq.blocked.filter(|b| !(warming && *b == "OCXO warming")) {
            push(format_args!("{b}"));
        } else if self.cfg.simulated {
            push(format_args!("SIMULATED HARDWARE"));
        }

        if let Some([a, b]) = &self.diag_rows {
            fb.text(0, 6, a.as_str());
            fb.text(0, 7, b.as_str());
            fb.invert_row(6);
            return fb;
        }
        let step = (now_us.saturating_sub(self.boot_us) / 3_000_000) as usize;
        if let Some(f) = self.seq.fault {
            let mut l = LogLine::new();
            let _ = write!(l, "FAULT {f:?}");
            fb.text(0, 6, l.as_str());
            fb.invert_row(6);
            fb.text(0, 7, lines[step % n].as_str());
        } else if warming {
            // ETA: the rest of the fixed OCXO warm-up (all of it before the clock starts);
            // none once warm and waiting for GPS time
            let mut l = LogLine::new();
            let _ = write!(l, "WARMING UP");
            if st != State::TimeAcquire {
                let now_ms = now_us / 1000;
                let left_ms = self.seq.warmup_started_ms.map_or(self.seq.cfg.ocxo_warmup_ms, |t0| self.seq.cfg.ocxo_warmup_ms.saturating_sub(now_ms.saturating_sub(t0)));
                let left_s = left_ms.div_ceil(1000);
                let _ = write!(l, "  ETA {}:{:02}", left_s / 60, left_s % 60);
            }
            fb.text(0, 6, l.as_str());
            fb.text(0, 7, lines[step % n].as_str());
        } else {
            let k = 2 * (step % n.div_ceil(2));
            fb.text(0, 6, lines[k].as_str());
            if k + 1 < n {
                fb.text(0, 7, lines[k + 1].as_str());
            }
        }
        fb
    }

    // ------------------------------------------------------------ queries

    /// Current GPS/UTC time estimate for monotonic `now_us`.
    pub fn time_now(&self, now_us: u64) -> Option<TimeNow> {
        let tick = self.mono.tick_at(now_us)?;
        let e = self.tm.tick_to_gps(tick)?;
        let age_s = self.mono.age_us(now_us).unwrap_or(0) as f64 / 1e6;
        // host clock interpolation error: fit residual + 50 ppm over the sample age
        let host_ns = self.mono.residual_us * 1000.0 + age_s * 50_000.0 + 1_000.0;
        Some(TimeNow { gps_ns: e.gps_ns, utc: self.leap.gps_to_utc(e.gps_ns), uncertainty_ns: e.uncertainty_ns + host_ns, method: e.method, lock: self.tm.lock(tick) })
    }

    pub fn ntp_clock(&self, now_us: u64) -> ntp::ServerClock {
        let tn = self.time_now(now_us);
        let synced = tn.is_some_and(|t| t.utc.is_some() && matches!(t.lock, Lock::Locked | Lock::Holdover) && t.uncertainty_ns < 1e6);
        let ref_ts = self
            .tm
            .last_anchor()
            .and_then(|a| self.tm.pps_gps_second(a.count))
            .and_then(|s| self.leap.gps_to_utc(s * NS_PER_S))
            .map(|u| gpstime::unix_ns_to_ntp(u.unix_ns))
            .unwrap_or(0);
        ntp::ServerClock {
            synchronized: synced,
            leap_indicator: tn.map(|t| self.leap.ntp_leap_indicator(t.gps_ns)).unwrap_or(0),
            dispersion_s: tn.map(|t| t.uncertainty_ns * 1e-9).unwrap_or(16.0),
            precision: -20,
            ref_ts,
        }
    }

    /// NTP timestamp for a monotonic instant (falls back to 0 if no time).
    pub fn ntp_ts(&self, mono_us: u64) -> u64 {
        self.time_now(mono_us).and_then(|t| t.utc).map(|u| gpstime::unix_ns_to_ntp(u.unix_ns)).unwrap_or(0)
    }

    /// Build an NTP reply for a request received at `rx_us`.
    pub fn ntp_reply(&self, req: &[u8], rx_us: u64, tx_us: u64) -> Option<[u8; ntp::PACKET_LEN]> {
        let clock = self.ntp_clock(rx_us);
        ntp::respond(req, &clock, self.ntp_ts(rx_us), self.ntp_ts(tx_us)).ok()
    }

    pub fn uptime_s(&self, now_us: u64) -> f64 {
        now_us.saturating_sub(self.boot_us) as f64 / 1e6
    }

    pub fn timemark_utc(&self, gps_ns: Option<i64>) -> Option<String> {
        gps_ns.and_then(|g| self.leap.gps_to_utc(g)).map(gpstime::format_rfc3339)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{SimBoard, SimConfig};

    pub(crate) fn sim_app() -> (App, SimBoard) {
        let cfg = AppConfig { power: power::Config { ocxo_warmup_ms: 3_000, ..Default::default() }, simulated: true, ..Default::default() };
        let mut app = App::new(cfg);
        let mut board = SimBoard::new(SimConfig::default());
        app.init(&mut board);
        (app, board)
    }

    pub(crate) fn run(app: &mut App, board: &mut SimBoard, until_us: u64) {
        let mut t = board.now_us();
        while t < until_us {
            t += 10_000;
            board.advance(t);
            app.poll(board);
        }
    }

    #[test]
    fn releasing_diag_ocxo_off_does_not_fault_on_startup() {
        // As on the carrier: the mask holds from boot, so the sequencer enters OCXO_WARMING
        // with the clock reported present and sits there (long warm-up). Its "no clock"
        // timeout counts from state entry, so on release the first poll would fault before
        // the OCXO's start-up (~50 ms in the sim, ~27 ms measured) without the grace window.
        let cfg = AppConfig { power: power::Config { ocxo_warmup_ms: 120_000, ..Default::default() }, simulated: true, ..Default::default() };
        let mut app = App::new(cfg);
        let mut board = SimBoard::new(SimConfig::default());
        app.init(&mut board);
        app.diag_ocxo_off = true;
        run(&mut app, &mut board, 40_000_000);
        assert_eq!(app.seq.state, State::OcxoWarming, "{:?}", app.log.since(0, 100));
        assert!(!board.ocxo_en, "diag mask must keep the OCXO off");
        app.diag_ocxo_off = false;
        let t = board.now_us();
        run(&mut app, &mut board, t + 5_000_000);
        assert!(board.ocxo_en);
        assert_eq!(app.seq.fault, None, "faulted after release: {:?}", app.log.since(0, 100));
        assert!(app.fpga.status.ocxo_ok);
    }

    #[test]
    fn simulated_board_reaches_run_with_time() {
        let (mut app, mut board) = sim_app();
        run(&mut app, &mut board, 30_000_000);
        let states: Vec<State> = app.seq.history.iter().map(|t| t.to).collect();
        assert_eq!(states, [State::WaitPower, State::FpgaSafe, State::PowerAuthorized, State::LoadOn, State::GpsOn, State::OcxoWarming, State::TimeAcquire, State::Run], "{:?}", app.log.since(0, 100));
        assert!(app.gps.conf.done());
        assert_eq!(app.gps.uart_baud, Some(115_200));
        // time agrees with the simulated truth within 1 µs
        let now = board.now_us();
        let tn = app.time_now(now).unwrap();
        let truth = board.cfg.gps_ns_at_boot + now as i64 * 1000;
        assert!((tn.gps_ns - truth).abs() < 1_000, "err {} ns", tn.gps_ns - truth);
        assert!(tn.utc.is_some());
        // FPGA control: display on in time mode, PPS aligned
        assert!(app.fpga.control.display_enable && app.fpga.control.pps_align);
        assert_eq!(app.fpga.control.display_mode, DisplayMode::Time);
        assert!(board.fpga.phase_inc > 3_500_000);
        // OLED initialised and showing something; DAC written once
        assert!(board.oled_on);
        assert_eq!(board.dac_code, Some(display::DAC_POWERUP_CODE));
    }

    #[test]
    fn trigger_events_are_timestamped_and_joined() {
        let (mut app, mut board) = sim_app();
        run(&mut app, &mut board, 40_000_000);
        let evs: Vec<FpgaEvent> = app.events.since(0, 1000).into_iter().map(|(_, e)| e).collect();
        let rises: Vec<&FpgaEvent> = evs.iter().filter(|e| e.kind == EventKind::TrigRise && e.final_time).collect();
        assert!(rises.len() >= 3, "{}", rises.len());
        // synthetic triggers are at multiples of 2.3 s after boot
        for e in &rises {
            let mono_ns = e.gps_ns.unwrap() - board.cfg.gps_ns_at_boot;
            let k = (mono_ns as f64 / 2.3e9).round();
            assert!((mono_ns as f64 - k * 2.3e9).abs() < 200.0, "{e:?}");
        }
        let marks: Vec<TimeMark> = app.timemarks.since(0, 1000).into_iter().map(|(_, m)| m).collect();
        let matched = marks.iter().filter(|m| m.status == crate::events::JoinStatus::Matched).count();
        assert!(matched >= 3, "{marks:?}");
        for m in marks.iter().filter(|m| m.status == crate::events::JoinStatus::Matched) {
            assert!(m.delta_ns.unwrap().abs() < 200, "{m:?}");
        }
    }

    #[test]
    fn ntp_reply_is_stratum1_and_accurate() {
        let (mut app, mut board) = sim_app();
        run(&mut app, &mut board, 25_000_000);
        let now = board.now_us();
        let req = ntp::client_request(0x1234);
        let r = app.ntp_reply(&req, now, now + 50).unwrap();
        let p = ntp::Packet::decode(&r).unwrap();
        assert_eq!(p.stratum, 1);
        assert_eq!(&p.ref_id, b"GPS\0");
        let truth_unix = board.cfg.gps_ns_at_boot + now as i64 * 1000 - 18 * NS_PER_S + gpstime::GPS_EPOCH_UNIX_S * NS_PER_S;
        let got = gpstime::ntp_to_unix_ns(p.receive_ts, truth_unix);
        assert!((got - truth_unix).abs() < 2_000, "{}", got - truth_unix);
    }

    #[test]
    fn pd_loss_sheds_loads_in_order() {
        let (mut app, mut board) = sim_app();
        run(&mut app, &mut board, 25_000_000);
        assert_eq!(app.seq.state, State::Run);
        board.cfg.pd.status1 = 0; // detach
        run(&mut app, &mut board, 25_300_000);
        assert_eq!(app.seq.fault, Some(power::Fault::PdLost));
        assert!(!board.load_en && !board.gps_en && !board.ocxo_en && !board.display_bus);
        assert!(!app.fpga.control.display_enable && !app.fpga.control.trig_out_enable);
        // recovers when the contract returns
        board.cfg.pd.status1 = 0x4C;
        run(&mut app, &mut board, 60_000_000);
        assert_eq!(app.seq.state, State::Run, "{:?}", app.log.since(0, 100));
        assert!(board.loads >= 2, "FPGA reloaded with rails off");
    }

    #[test]
    fn low_pd_contract_keeps_loads_off() {
        let cfg = AppConfig { simulated: true, ..Default::default() };
        let mut app = App::new(cfg);
        // 5 V / 1 A: below the 1.5 A floor
        let mut board = SimBoard::new(SimConfig { pd: PdRaw { status0: 0x12, status1: 0x4C, src_pdo_5v: 0x82 }, ..Default::default() });
        app.init(&mut board);
        run(&mut app, &mut board, 10_000_000);
        assert_eq!(app.seq.state, State::PowerAuthorized);
        assert!(!board.load_en && !board.display_bus);
        assert!(board.fpga.configured, "FPGA loaded while switched rails are off");
    }

    #[test]
    fn pd_contract_of_1500_ma_is_enough() {
        let cfg = AppConfig { simulated: true, ..Default::default() };
        let mut app = App::new(cfg);
        let mut board = SimBoard::new(SimConfig { pd: PdRaw { status0: 0x14, status1: 0x4C, src_pdo_5v: 0x84 }, ..Default::default() });
        app.init(&mut board);
        run(&mut app, &mut board, 10_000_000);
        assert!(board.load_en, "loads on at 5 V / 1.5 A: {:?}", app.seq.state);
        assert_ne!(app.seq.state, State::PowerAuthorized);
    }

    #[test]
    fn log_line_truncates_on_char_boundary() {
        use core::fmt::Write as _;
        let mut l = LogLine::new();
        let long = "é".repeat(LOG_LINE_MAX);
        let _ = write!(l, "{long}");
        assert!(l.as_str().len() <= LOG_LINE_MAX && l.as_str().chars().all(|c| c == 'é'));
        let mut s = LogLine::new();
        let msg = "hi";
        let _ = write!(s, "{:>10.3} {msg}", 1.5);
        assert_eq!(s.as_str(), "     1.500 hi");
    }

    #[test]
    fn watchdog_expires_if_app_stops_polling() {
        let (mut app, mut board) = sim_app();
        run(&mut app, &mut board, 25_000_000);
        assert!(board.fpga.ctrl().display_enable);
        board.advance(28_000_000); // app hung for 3 s
        assert!(board.fpga.watchdog_expired);
        assert!(!board.fpga.ctrl().display_enable);
        run(&mut app, &mut board, 28_100_000);
        assert_eq!(app.seq.fault, Some(power::Fault::FpgaLost));
    }

    #[test]
    fn oled_respects_local_utc_offset() {
        let (mut app, mut board) = sim_app();
        run(&mut app, &mut board, 25_000_000);
        assert_eq!(app.seq.state, State::Run);
        let now = board.now_us();
        let u = app.time_now(now).and_then(|t| t.utc).unwrap();

        // Clock mode: UTC vs UTC-8 produces different big_clock digits and date/label rows
        let fb_utc = app.render_oled(now);
        app.display.utc_offset_min = -480;
        // Still in UTC mode: frame must match UTC identically
        assert_eq!(app.render_oled(now).buf, fb_utc.buf);
        // Switching to Local mode shifts the OLED clock by -8 hours
        app.display.tz_mode = display::TzMode::Local;
        let fb_pst = app.render_oled(now);
        assert_ne!(fb_pst.buf, fb_utc.buf);

        // Verify exact Stack mode framebuffer pixels against expected shifted hh:mm:ss
        app.display.oled_mode = display::OledMode::Stack;
        let fb_stack = app.render_oled(now);
        let c = gpstime::civil_with_offset(u, -480);
        let mut want = oled::Framebuffer::default();
        let line = alloc::format!(" {0:02}:{1:02}:{2:02}   {0:02}:{1:02}:{2:02}", c.hour, c.min, c.sec);
        for r in 0..oled::PAGES {
            want.text(0, r, &line);
        }
        assert_eq!(fb_stack.buf, want.buf);
    }
}
