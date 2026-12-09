//! Bring-up / power-sequencing state machine (integration README "Bring-up
//! sequence" and power-control.md "Firmware sequencing contract").
//!
//! SAFE -> WAIT_POWER -> FPGA_SAFE -> POWER_AUTHORIZED -> LOAD_ON -> GPS_ON
//! -> OCXO_WARMING -> TIME_ACQUIRE -> RUN, with named FAULT states. The
//! machine is pure: the application gathers [`Inputs`], calls [`Sequencer::step`]
//! and applies the returned [`Outputs`] in the safe order (see `app.rs`).
//! Timeouts enter a fault rather than enabling loads on expiry. Conditions that
//! are legitimately open-ended (no adequate PD contract, no sky view) block with a
//! visible reason instead.

use alloc::collections::VecDeque;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    Safe,
    WaitPower,
    FpgaSafe,
    PowerAuthorized,
    LoadOn,
    GpsOn,
    OcxoWarming,
    TimeAcquire,
    Run,
    Fault,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    PdUnreadable,
    PdLost,
    PdOverVoltage,
    FpgaLoad,
    FpgaAbi,
    FpgaLost,
    OverCurrent,
    LoadRailAnomaly,
    GpsNoResponse,
    OcxoNoClock,
}

impl Fault {
    /// Faults that clear themselves once the cause is gone.
    pub fn auto_recover(&self) -> bool {
        matches!(self, Fault::PdLost | Fault::PdUnreadable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Config {
    pub pd_read_timeout_ms: u64,
    pub fpga_load_timeout_ms: u64,
    pub efuse_ramp_ms: u64,
    pub telemetry_settle_ms: u64,
    pub gps_startup_ms: u64,
    pub gps_config_timeout_ms: u64,
    pub gps_attempts: u8,
    pub gps_reset_pulse_ms: u64,
    pub ocxo_clock_timeout_ms: u64,
    pub ocxo_warmup_ms: u64,
    pub overcurrent_a: f64,
    /// Max switched current with only +3V3_LOGIC on (LOAD_ON sanity check).
    pub load_idle_max_a: f64,
    pub clock_loss_grace_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            pd_read_timeout_ms: 5_000,
            fpga_load_timeout_ms: 5_000,
            efuse_ramp_ms: 30,
            telemetry_settle_ms: 50,
            gps_startup_ms: 1_000,
            gps_config_timeout_ms: 20_000,
            gps_attempts: 3,
            gps_reset_pulse_ms: 5,
            ocxo_clock_timeout_ms: 2_000,
            ocxo_warmup_ms: 180_000,
            overcurrent_a: 1.0,
            load_idle_max_a: 0.5,
            clock_loss_grace_ms: 2_000,
        }
    }
}

/// Facts gathered by the application before each step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Inputs {
    pub pd_readable: bool,
    pub pd_attached: bool,
    pub pd_authorized: bool,
    pub pd_over_voltage: bool,
    pub current_a: Option<f64>,
    pub fpga_ready: bool,
    pub fpga_load_failed: bool,
    pub fpga_abi_failed: bool,
    /// Last SPI transaction succeeded and the ID still reads back.
    pub fpga_comm_ok: bool,
    pub fpga_watchdog_expired: bool,
    pub ocxo_ok: bool,
    pub pll_locked: bool,
    pub gps_configured: bool,
    pub time_qualified: bool,
    pub clear_fault: bool,
    pub shutdown: bool,
    pub start: bool,
}

/// Desired hardware state. Applied by the app in a safe order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Outputs {
    pub load_en: bool,
    pub gps_en: bool,
    pub ocxo_en: bool,
    pub display_bus: bool,
    pub gps_uart: bool,
    pub gps_reset: bool,
    /// Request (re)configuration of the FPGA (edge: app loads once per request id).
    pub fpga_load: bool,
    /// Run the receiver configuration transaction.
    pub gps_configure: bool,
    /// Calibrated optical display may be enabled.
    pub display_allowed: bool,
    /// Test patterns may be shown (rails up, FPGA verified, explicitly UNCALIBRATED).
    pub test_display_allowed: bool,
    pub trig_out_allowed: bool,
    /// U7 translator is powered (needs +3V3_GPS).
    pub trig_in_available: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Transition {
    pub at_ms: u64,
    pub from: State,
    pub to: State,
    pub fault: Option<Fault>,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sequencer {
    pub cfg: Config,
    pub state: State,
    pub fault: Option<Fault>,
    pub blocked: Option<&'static str>,
    entered_ms: u64,
    gps_attempt: u8,
    gps_attempt_ms: u64,
    clock_lost_ms: Option<u64>,
    pub fpga_load_id: u32,
    pub gps_config_id: u32,
    pub history: VecDeque<Transition>,
    pub warmup_started_ms: Option<u64>,
}

impl Sequencer {
    pub fn new(cfg: Config) -> Self {
        Sequencer {
            cfg,
            state: State::Safe,
            fault: None,
            blocked: None,
            entered_ms: 0,
            gps_attempt: 0,
            gps_attempt_ms: 0,
            clock_lost_ms: None,
            fpga_load_id: 0,
            gps_config_id: 0,
            history: VecDeque::new(),
            warmup_started_ms: None,
        }
    }

    pub fn time_in_state_ms(&self, now: u64) -> u64 {
        now.saturating_sub(self.entered_ms)
    }

    fn go(&mut self, now: u64, to: State, fault: Option<Fault>, reason: &'static str) {
        if to == self.state && fault == self.fault {
            return;
        }
        self.history.push_back(Transition { at_ms: now, from: self.state, to, fault, reason });
        while self.history.len() > 32 {
            self.history.pop_front();
        }
        self.state = to;
        self.fault = fault;
        self.entered_ms = now;
        self.blocked = None;
        match to {
            State::FpgaSafe => self.fpga_load_id += 1,
            State::GpsOn => {
                self.gps_attempt = 1;
                self.gps_attempt_ms = now;
                self.gps_config_id += 1;
            }
            State::OcxoWarming
                if self.warmup_started_ms.is_none() => {
                    self.warmup_started_ms = Some(now);
                }
            _ => {}
        }
        if matches!(to, State::Fault | State::Shutdown | State::Safe | State::WaitPower) {
            self.warmup_started_ms = None;
        }
    }

    fn fault(&mut self, now: u64, f: Fault, reason: &'static str) {
        self.go(now, State::Fault, Some(f), reason);
    }

    fn rank(s: State) -> u8 {
        match s {
            State::Safe => 0,
            State::WaitPower => 1,
            State::FpgaSafe => 2,
            State::PowerAuthorized => 3,
            State::LoadOn => 4,
            State::GpsOn => 5,
            State::OcxoWarming => 6,
            State::TimeAcquire => 7,
            State::Run => 8,
            State::Fault | State::Shutdown => 0,
        }
    }

    /// Advance the machine and return the desired outputs.
    pub fn step(&mut self, now: u64, i: &Inputs) -> Outputs {
        let t = self.time_in_state_ms(now);
        let rank = Self::rank(self.state);

        if i.shutdown && self.state != State::Shutdown {
            self.go(now, State::Shutdown, None, "shutdown requested");
        }

        // ---- global guards, strongest first ----
        if rank >= 2 && i.pd_over_voltage {
            self.fault(now, Fault::PdOverVoltage, "PD contract above 5 V");
        } else if rank >= 4 && (!i.pd_attached || !i.pd_authorized) {
            self.fault(now, Fault::PdLost, "PD contract lost or downgraded");
        } else if rank >= 4 && i.current_a.is_some_and(|a| a > self.cfg.overcurrent_a) {
            self.fault(now, Fault::OverCurrent, "switched current above limit");
        } else if rank >= 3 && (!i.fpga_comm_ok || i.fpga_watchdog_expired) {
            self.fault(now, Fault::FpgaLost, "FPGA link or watchdog failure");
        }

        let t = if Self::rank(self.state) == rank { t } else { 0 };
        match self.state {
            State::Safe => self.go(now, State::WaitPower, None, "boot safe state latched"),
            State::WaitPower => {
                if i.pd_readable {
                    self.go(now, State::FpgaSafe, None, "PD controller readable");
                } else if t > self.cfg.pd_read_timeout_ms {
                    self.fault(now, Fault::PdUnreadable, "HUSB238 not answering");
                } else {
                    self.blocked = Some("waiting for HUSB238 status");
                }
            }
            State::FpgaSafe => {
                if i.fpga_load_failed {
                    self.fault(now, Fault::FpgaLoad, "bitstream load failed");
                } else if i.fpga_abi_failed {
                    self.fault(now, Fault::FpgaAbi, "ID/ABI/self-test failed");
                } else if i.fpga_ready {
                    self.go(now, State::PowerAuthorized, None, "FPGA loaded, ABI verified");
                } else if t > self.cfg.fpga_load_timeout_ms {
                    self.fault(now, Fault::FpgaLoad, "FPGA load timeout");
                }
            }
            State::PowerAuthorized => {
                if i.pd_authorized {
                    self.go(now, State::LoadOn, None, "stable PD 5V contract");
                } else {
                    self.blocked = Some("waiting for a stable PD 5V contract of 1.5A or more (low-load diagnostics)");
                }
            }
            State::LoadOn => {
                if t >= self.cfg.efuse_ramp_ms + self.cfg.telemetry_settle_ms {
                    if i.current_a.is_some_and(|a| a > self.cfg.load_idle_max_a) {
                        self.fault(now, Fault::LoadRailAnomaly, "unexpected current with only logic rail on");
                    } else {
                        self.go(now, State::GpsOn, None, "load rail settled");
                    }
                }
            }
            State::GpsOn => {
                if i.gps_configured {
                    self.go(now, State::OcxoWarming, None, "receiver configured");
                } else if now.saturating_sub(self.gps_attempt_ms) > self.cfg.gps_startup_ms + self.cfg.gps_config_timeout_ms {
                    if self.gps_attempt >= self.cfg.gps_attempts {
                        self.fault(now, Fault::GpsNoResponse, "receiver did not configure");
                    } else {
                        self.gps_attempt += 1;
                        self.gps_attempt_ms = now;
                        self.gps_config_id += 1;
                    }
                } else {
                    self.blocked = Some("configuring receiver");
                }
            }
            State::OcxoWarming => {
                let clock = i.ocxo_ok && i.pll_locked;
                let warm = now.saturating_sub(self.warmup_started_ms.unwrap_or(now)) >= self.cfg.ocxo_warmup_ms;
                if !clock && t > self.cfg.ocxo_clock_timeout_ms {
                    self.fault(now, Fault::OcxoNoClock, "no 10 MHz clock / PLL lock");
                } else if clock && warm {
                    self.go(now, State::TimeAcquire, None, "OCXO warm");
                } else {
                    self.blocked = Some(if clock { "OCXO warming" } else { "waiting for OCXO clock" });
                }
            }
            State::TimeAcquire | State::Run => {
                let clock = i.ocxo_ok && i.pll_locked;
                if !clock {
                    let since = *self.clock_lost_ms.get_or_insert(now);
                    if now - since > self.cfg.clock_loss_grace_ms {
                        self.clock_lost_ms = None;
                        self.go(now, State::OcxoWarming, None, "clock lost: disarmed");
                    }
                } else {
                    self.clock_lost_ms = None;
                }
                if self.state == State::TimeAcquire {
                    if i.time_qualified && clock {
                        self.go(now, State::Run, None, "time qualified");
                    } else {
                        self.blocked = Some("waiting for valid GNSS time + stable PPS");
                    }
                } else if self.state == State::Run && !i.time_qualified {
                    self.go(now, State::TimeAcquire, None, "time disqualified: display blanked");
                }
            }
            State::Fault => {
                let f = self.fault.unwrap_or(Fault::FpgaLost);
                if i.clear_fault || (f.auto_recover() && i.pd_readable && i.pd_authorized && t > 2_000) {
                    self.go(now, State::WaitPower, None, "fault cleared");
                } else {
                    self.blocked = Some("fault latched: loads off");
                }
            }
            State::Shutdown => {
                if i.start {
                    self.go(now, State::WaitPower, None, "start requested");
                } else {
                    self.blocked = Some("shut down");
                }
            }
        }
        self.outputs(now)
    }

    pub fn outputs(&self, now: u64) -> Outputs {
        let r = Self::rank(self.state);
        let mut o = Outputs { fpga_load: r >= 2, ..Default::default() };
        if r >= 4 {
            o.load_en = true;
            // OLED/DAC bus only after the eFuse ramp brought +3V3_LOGIC up
            o.display_bus = self.state != State::LoadOn || self.time_in_state_ms(now) >= self.cfg.efuse_ramp_ms;
        }
        if r >= 5 {
            o.gps_en = true;
            o.trig_in_available = true;
            let since_attempt = now.saturating_sub(self.gps_attempt_ms);
            if self.state == State::GpsOn {
                // reset pulse at the start of retries, then wait for startup
                o.gps_reset = self.gps_attempt > 1 && since_attempt < self.cfg.gps_reset_pulse_ms;
                o.gps_uart = since_attempt >= self.cfg.gps_startup_ms;
                o.gps_configure = o.gps_uart;
            } else {
                o.gps_uart = true;
            }
        }
        if r >= 6 {
            o.ocxo_en = true;
            o.test_display_allowed = true;
        }
        if self.state == State::Run {
            o.display_allowed = true;
            o.trig_out_allowed = true;
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn good() -> Inputs {
        Inputs { pd_readable: true, pd_attached: true, pd_authorized: true, current_a: Some(0.1), fpga_ready: true, fpga_comm_ok: true, ocxo_ok: true, pll_locked: true, gps_configured: true, time_qualified: true, ..Default::default() }
    }

    fn cfg() -> Config {
        Config { ocxo_warmup_ms: 1_000, ..Default::default() }
    }

    #[test]
    fn full_bringup_order() {
        let mut s = Sequencer::new(cfg());
        let mut seen = Vec::new();
        let mut now = 0;
        let i = good();
        while now < 10_000 {
            s.step(now, &i);
            if seen.last() != Some(&s.state) {
                seen.push(s.state);
            }
            now += 10;
        }
        assert_eq!(seen, [State::WaitPower, State::FpgaSafe, State::PowerAuthorized, State::LoadOn, State::GpsOn, State::OcxoWarming, State::TimeAcquire, State::Run]);
        let o = s.outputs(now);
        assert!(o.load_en && o.gps_en && o.ocxo_en && o.display_allowed && o.trig_out_allowed);
    }

    #[test]
    fn loads_stay_off_until_pd_authorized() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        i.pd_authorized = false;
        for t in (0..60_000).step_by(10) {
            let o = s.step(t, &i);
            assert!(!o.load_en && !o.gps_en && !o.ocxo_en && !o.display_bus);
        }
        assert_eq!(s.state, State::PowerAuthorized);
        assert!(s.blocked.unwrap().contains("PD"));
    }

    #[test]
    fn gps_uart_waits_for_startup_and_retries_with_reset() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        i.gps_configured = false;
        let mut now = 0;
        while s.state != State::GpsOn {
            s.step(now, &i);
            now += 10;
        }
        let entered = now - 10;
        let o = s.step(entered + 500, &i);
        assert!(o.gps_en && !o.gps_uart, "UART stays hi-Z during receiver startup");
        let o = s.step(entered + 1_100, &i);
        assert!(o.gps_uart && o.gps_configure);
        // first attempt times out -> attempt 2 begins with a reset pulse
        let t2 = entered + 1_000 + 20_000 + 20;
        s.step(t2, &i);
        let o = s.outputs(t2 + 1);
        assert!(o.gps_reset && !o.gps_uart);
        let o = s.outputs(t2 + 10);
        assert!(!o.gps_reset);
        // exhaust attempts -> named fault, everything off
        let mut t = t2;
        while s.state == State::GpsOn {
            t += 100;
            s.step(t, &i);
        }
        assert_eq!((s.state, s.fault), (State::Fault, Some(Fault::GpsNoResponse)));
        let o = s.outputs(t);
        assert!(!o.load_en && !o.gps_en && !o.ocxo_en && !o.gps_uart);
    }

    #[test]
    fn pd_loss_faults_then_recovers() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        let mut now = 0;
        while s.state != State::Run {
            s.step(now, &i);
            now += 10;
        }
        i.pd_authorized = false;
        let o = s.step(now, &i);
        assert_eq!(s.fault, Some(Fault::PdLost));
        assert!(!o.load_en);
        i.pd_authorized = true;
        s.step(now + 1_000, &i);
        assert_eq!(s.state, State::Fault);
        s.step(now + 2_500, &i);
        assert_eq!(s.state, State::WaitPower);
    }

    #[test]
    fn overcurrent_is_latched() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        let mut now = 0;
        while s.state != State::Run {
            s.step(now, &i);
            now += 10;
        }
        i.current_a = Some(2.5);
        s.step(now, &i);
        assert_eq!(s.fault, Some(Fault::OverCurrent));
        i.current_a = Some(0.1);
        s.step(now + 60_000, &i);
        assert_eq!(s.state, State::Fault, "latched until cleared");
        i.clear_fault = true;
        s.step(now + 60_010, &i);
        assert_eq!(s.state, State::WaitPower);
    }

    #[test]
    fn clock_loss_demotes_and_time_loss_blanks() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        let mut now = 0;
        while s.state != State::Run {
            s.step(now, &i);
            now += 10;
        }
        i.time_qualified = false;
        let o = s.step(now, &i);
        assert_eq!(s.state, State::TimeAcquire);
        assert!(!o.display_allowed && !o.trig_out_allowed);
        i.ocxo_ok = false;
        s.step(now + 100, &i);
        assert_eq!(s.state, State::TimeAcquire, "grace period");
        s.step(now + 2_200, &i);
        assert_eq!(s.state, State::OcxoWarming);
        s.step(now + 5_000, &i);
        assert_eq!(s.fault, Some(Fault::OcxoNoClock));
    }

    #[test]
    fn fpga_failures_are_named() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        i.fpga_ready = false;
        i.fpga_abi_failed = true;
        for t in (0..100).step_by(10) {
            s.step(t, &i);
        }
        assert_eq!(s.fault, Some(Fault::FpgaAbi));
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        i.fpga_ready = false;
        for t in (0..6_000).step_by(10) {
            s.step(t, &i);
        }
        assert_eq!(s.fault, Some(Fault::FpgaLoad));
    }

    #[test]
    fn shutdown_and_start() {
        let mut s = Sequencer::new(cfg());
        let mut i = good();
        let mut now = 0;
        while s.state != State::Run {
            s.step(now, &i);
            now += 10;
        }
        i.shutdown = true;
        let o = s.step(now, &i);
        assert_eq!(s.state, State::Shutdown);
        assert_eq!(o, Outputs::default());
        i.shutdown = false;
        i.start = true;
        s.step(now + 10, &i);
        assert_eq!(s.state, State::WaitPower);
    }
}
