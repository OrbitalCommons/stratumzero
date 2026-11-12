//! PPS / OCXO discipline and the FPGA tick <-> GPS time model.
//!
//! There is no oscillator control line: the model estimates **digital**
//! frequency and phase from PPS captures in the FPGA's free-running 64-bit tick
//! counter (timing-and-displays.md "FPGA timebase").
//!
//! - Each PPS record `(pps_count, tick)` is an anchor. Intervals are checked
//!   against the nominal `TICK_HZ`; a least-squares fit over the window gives
//!   the tick rate, its uncertainty and the PPS jitter.
//! - The absolute second of each anchor comes from TIM-TP, which describes the
//!   **next** pulse. When TIM-TP is processed less than `max_assoc_phase_s`
//!   after the latest PPS edge, it names pulse `last_count + 1`; otherwise the
//!   message is ambiguous (±1 s) and ignored. The offset
//!   `gps_second - pps_count` must be confirmed by `agree_needed` consecutive
//!   messages before time is declared; persistent disagreement re-associates
//!   and bumps `generation` (a discontinuity that closes sessions).
//! - Events between two anchors use the retrospective interpolation
//!   `t = epoch(C0) + (Cevent - C0) / (C1 - C0)`; later events are
//!   extrapolated with the fitted rate and carry growing (holdover) uncertainty.

use crate::gpstime::NS_PER_S;
use alloc::collections::VecDeque;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Anchor {
    pub count: u32,
    pub tick: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Config {
    pub tol_ppm: f64,
    pub window: usize,
    pub agree_needed: u8,
    pub max_assoc_phase_s: f64,
    pub holdover_after_s: f64,
    /// Consecutive acceptable intervals required for qualification.
    pub qualify_intervals: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config { tol_ppm: 100.0, window: 64, agree_needed: 3, max_assoc_phase_s: 0.9, holdover_after_s: 2.5, qualify_intervals: 10 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lock {
    NoPps,
    Unassociated,
    Locked,
    Holdover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Interpolated,
    Extrapolated,
    Holdover,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Estimate {
    pub gps_ns: i64,
    pub uncertainty_ns: f64,
    pub method: Method,
    /// Association generation; differs across discontinuities.
    pub generation: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub nominal_hz: u32,
    pub est_hz: f64,
    pub freq_offset_ppb: f64,
    pub freq_sigma_ppb: f64,
    pub jitter_rms_ns: f64,
    pub last_period_ticks: u64,
    pub consecutive_good: u32,
    pub total_pps: u64,
    pub rejected_intervals: u32,
    pub missed_pps: u32,
    pub ambiguous_tp: u32,
    pub assoc_agree: u8,
    pub offset: Option<i64>,
    pub generation: u32,
    pub anchors: usize,
    pub last_q_err_ps: Option<i32>,
    pub receiver_tacc_ns: u32,
}

#[derive(Clone, Debug)]
pub struct TimeModel {
    pub cfg: Config,
    anchors: VecDeque<Anchor>,
    nominal_hz: u32,
    slope: f64,
    slope_sigma_ppb: f64,
    jitter_rms_ticks: f64,
    consecutive_good: u32,
    total_pps: u64,
    rejected: u32,
    missed: u32,
    ambiguous: u32,
    last_period: u64,
    offset: Option<i64>,
    agree: u8,
    conflicts: u8,
    pending_offset: Option<i64>,
    generation: u32,
    pub last_q_err_ps: Option<i32>,
    /// Receiver time accuracy estimate (NAV-PVT tAcc), ns.
    pub receiver_tacc_ns: u32,
}

impl TimeModel {
    pub fn new(nominal_hz: u32) -> Self {
        Self::with_config(nominal_hz, Config::default())
    }

    pub fn with_config(nominal_hz: u32, cfg: Config) -> Self {
        TimeModel {
            // sized once: growing on the 33rd PPS while HTTP held the heap aborted the
            // firmware (OOM in on_pps, 2026-11-01)
            anchors: VecDeque::with_capacity(cfg.window + 1),
            cfg,
            nominal_hz,
            slope: nominal_hz as f64,
            slope_sigma_ppb: 1e5,
            jitter_rms_ticks: 0.0,
            consecutive_good: 0,
            total_pps: 0,
            rejected: 0,
            missed: 0,
            ambiguous: 0,
            last_period: 0,
            offset: None,
            agree: 0,
            conflicts: 0,
            pending_offset: None,
            generation: 0,
            last_q_err_ps: None,
            receiver_tacc_ns: 0,
        }
    }

    pub fn set_nominal_hz(&mut self, hz: u32) {
        if hz != self.nominal_hz {
            *self = Self::with_config(hz, self.cfg);
        }
    }

    pub fn nominal_hz(&self) -> u32 {
        self.nominal_hz
    }
    pub fn ticks_per_second(&self) -> f64 {
        self.slope
    }
    pub fn generation(&self) -> u32 {
        self.generation
    }
    pub fn consecutive_good(&self) -> u32 {
        self.consecutive_good
    }
    pub fn last_anchor(&self) -> Option<Anchor> {
        self.anchors.back().copied()
    }
    pub fn is_associated(&self) -> bool {
        self.offset.is_some() && self.agree >= self.cfg.agree_needed
    }
    /// Qualified: associated, enough consecutive good intervals.
    pub fn qualified(&self) -> bool {
        self.is_associated() && self.consecutive_good >= self.cfg.qualify_intervals
    }

    /// Full reset (FPGA reload / clock loss): bumps the generation.
    pub fn reset(&mut self) {
        let g = self.generation + 1;
        *self = Self::with_config(self.nominal_hz, self.cfg);
        self.generation = g;
    }

    fn discontinuity(&mut self) {
        self.anchors.clear();
        self.offset = None;
        self.agree = 0;
        self.conflicts = 0;
        self.pending_offset = None;
        self.consecutive_good = 0;
        self.generation += 1;
    }

    /// Feed a PPS capture from the FPGA FIFO.
    pub fn on_pps(&mut self, count: u32, tick: u64) {
        self.total_pps += 1;
        if let Some(last) = self.anchors.back().copied() {
            if count == last.count && tick == last.tick {
                return; // duplicate (e.g. snapshot + FIFO)
            }
            if count <= last.count || tick <= last.tick {
                self.discontinuity();
            } else {
                let dc = (count - last.count) as u64;
                let period = (tick - last.tick) / dc;
                self.last_period = period;
                let err_ppm = (period as f64 / self.nominal_hz as f64 - 1.0) * 1e6;
                if libm::fabs(err_ppm) > self.cfg.tol_ppm {
                    self.rejected += 1;
                    self.consecutive_good = 0;
                    // keep the count->second mapping, restart the rate window
                    self.anchors.clear();
                } else if dc > 1 {
                    self.missed += (dc - 1) as u32;
                    self.consecutive_good = 0;
                } else {
                    self.consecutive_good += 1;
                }
            }
        }
        self.anchors.push_back(Anchor { count, tick });
        while self.anchors.len() > self.cfg.window {
            self.anchors.pop_front();
        }
        self.refit();
    }

    fn refit(&mut self) {
        let n = self.anchors.len();
        if n < 2 {
            return;
        }
        let a0 = self.anchors[0];
        let (mut sx, mut sy) = (0.0, 0.0);
        for a in &self.anchors {
            sx += (a.count - a0.count) as f64;
            sy += (a.tick - a0.tick) as f64;
        }
        let (mx, my) = (sx / n as f64, sy / n as f64);
        let (mut sxx, mut sxy) = (0.0, 0.0);
        for a in &self.anchors {
            let dx = (a.count - a0.count) as f64 - mx;
            let dy = (a.tick - a0.tick) as f64 - my;
            sxx += dx * dx;
            sxy += dx * dy;
        }
        if sxx <= 0.0 {
            return;
        }
        let slope = sxy / sxx;
        let icpt = my - slope * mx;
        let mut ss = 0.0;
        for a in &self.anchors {
            let r = (a.tick - a0.tick) as f64 - (icpt + slope * (a.count - a0.count) as f64);
            ss += r * r;
        }
        self.slope = slope;
        if n > 2 {
            let var = ss / (n - 2) as f64;
            self.jitter_rms_ticks = libm::sqrt(var);
            // standard error of the slope, floor at one tick over the span
            let se = libm::sqrt(var / sxx).max(1.0 / libm::sqrt(sxx) / libm::sqrt(sxx));
            self.slope_sigma_ppb = se / slope * 1e9;
        } else {
            self.jitter_rms_ticks = 0.0;
            self.slope_sigma_ppb = 1.0 / slope * 1e9; // one tick per second
        }
    }

    /// Feed a TIM-TP describing the next pulse at GPS second `next_pulse_gps_ns`
    /// (must be an integer second), processed when the FPGA tick was `now_tick`.
    /// `latest` is the FPGA's most recent PPS (`PPS_COUNT`/`PPS_TICK` registers
    /// read together with `now_tick`); `None` uses the newest FIFO anchor.
    /// `valid`: receiver time valid/resolved and pulse locked.
    pub fn on_tim_tp(&mut self, next_pulse_gps_ns: i64, q_err_ps: Option<i32>, now_tick: u64, latest: Option<Anchor>, valid: bool) {
        self.last_q_err_ps = q_err_ps;
        if !valid || next_pulse_gps_ns.rem_euclid(NS_PER_S) != 0 {
            return;
        }
        let Some(last) = latest.or_else(|| self.anchors.back().copied()) else { return };
        // input captures are recorded a couple of ticks after the edge, so a
        // tick read immediately after the PPS may be marginally "before" it
        if now_tick + 16 < last.tick {
            self.ambiguous += 1;
            return;
        }
        let phase_s = now_tick.saturating_sub(last.tick) as f64 / self.slope;
        if phase_s >= self.cfg.max_assoc_phase_s {
            self.ambiguous += 1;
            return;
        }
        let cand = next_pulse_gps_ns / NS_PER_S - (last.count as i64 + 1);
        match self.offset {
            Some(o) if o == cand => {
                self.agree = self.agree.saturating_add(1).min(250);
                self.conflicts = 0;
                self.pending_offset = None;
            }
            Some(_) if self.agree >= self.cfg.agree_needed => {
                // established association contradicted: require persistence
                if self.pending_offset == Some(cand) {
                    self.conflicts += 1;
                } else {
                    self.pending_offset = Some(cand);
                    self.conflicts = 1;
                }
                if self.conflicts >= self.cfg.agree_needed {
                    self.generation += 1;
                    self.offset = Some(cand);
                    self.agree = self.conflicts;
                    self.conflicts = 0;
                    self.pending_offset = None;
                }
            }
            _ => {
                self.offset = Some(cand);
                self.agree = 1;
            }
        }
    }

    /// GPS second of a PPS with the given count, once associated.
    pub fn pps_gps_second(&self, count: u32) -> Option<i64> {
        if !self.is_associated() {
            return None;
        }
        Some(count as i64 + self.offset?)
    }

    fn base_uncertainty_ns(&self) -> f64 {
        let q = 1e9 / self.slope; // one tick
        let j = self.jitter_rms_ticks * 1e9 / self.slope;
        let r = self.receiver_tacc_ns as f64;
        libm::sqrt(q * q + j * j + r * r)
    }

    /// Map an FPGA tick to GPS time.
    pub fn tick_to_gps(&self, tick: u64) -> Option<Estimate> {
        if !self.is_associated() {
            return None;
        }
        let off = self.offset?;
        let first = *self.anchors.front()?;
        let last = *self.anchors.back()?;
        let base = self.base_uncertainty_ns();
        let gps_of = |a: &Anchor| (a.count as i64 + off) * NS_PER_S;
        if tick >= first.tick && tick < last.tick && self.anchors.len() >= 2 {
            // retrospective interpolation between bracketing anchors
            let idx = self.anchors.partition_point(|a| a.tick <= tick);
            let c0 = self.anchors[idx - 1];
            let c1 = self.anchors[idx];
            let span_ns = (c1.count - c0.count) as i128 * NS_PER_S as i128;
            let frac = (tick - c0.tick) as i128 * span_ns / (c1.tick - c0.tick) as i128;
            return Some(Estimate { gps_ns: gps_of(&c0) + frac as i64, uncertainty_ns: base, method: Method::Interpolated, generation: self.generation });
        }
        let (a, dt_ticks) = if tick >= last.tick { (last, (tick - last.tick) as f64) } else { (first, -((first.tick - tick) as f64)) };
        let dt_ns = dt_ticks * 1e9 / self.slope;
        let age_s = libm::fabs(dt_ns) / 1e9;
        let sigma_ppb = self.slope_sigma_ppb.max(1.0);
        // linear growth from rate uncertainty plus a small quadratic aging term
        let unc = base + age_s * sigma_ppb + age_s * age_s * 1e-3;
        let method = if age_s > self.cfg.holdover_after_s { Method::Holdover } else { Method::Extrapolated };
        Some(Estimate { gps_ns: gps_of(&a) + libm::round(dt_ns) as i64, uncertainty_ns: unc, method, generation: self.generation })
    }

    /// Inverse mapping used by the output scheduler (extrapolates from the
    /// newest anchor).
    pub fn gps_to_tick(&self, gps_ns: i64) -> Option<u64> {
        self.gps_to_tick_f(gps_ns).filter(|t| *t >= 0.0).map(|t| libm::round(t) as u64)
    }

    /// Fractional-tick inverse mapping.
    pub fn gps_to_tick_f(&self, gps_ns: i64) -> Option<f64> {
        if !self.is_associated() {
            return None;
        }
        let last = *self.anchors.back()?;
        let last_ns = (last.count as i64 + self.offset?) * NS_PER_S;
        let dt_ticks = (gps_ns - last_ns) as f64 * self.slope / 1e9;
        Some(last.tick as f64 + dt_ticks)
    }

    /// Time of a tick shifted by `ticks` (e.g. output pulses vs input captures).
    pub fn tick_to_gps_shifted(&self, tick: u64, ticks: f64) -> Option<Estimate> {
        let mut e = self.tick_to_gps(tick)?;
        e.gps_ns += libm::round(ticks * 1e9 / self.slope) as i64;
        Some(e)
    }

    pub fn lock(&self, now_tick: u64) -> Lock {
        let Some(last) = self.anchors.back() else { return Lock::NoPps };
        if !self.is_associated() {
            return Lock::Unassociated;
        }
        let age = now_tick.saturating_sub(last.tick) as f64 / self.slope;
        if age > self.cfg.holdover_after_s { Lock::Holdover } else { Lock::Locked }
    }

    pub fn stats(&self) -> Stats {
        Stats {
            nominal_hz: self.nominal_hz,
            est_hz: self.slope,
            freq_offset_ppb: (self.slope / self.nominal_hz.max(1) as f64 - 1.0) * 1e9,
            freq_sigma_ppb: self.slope_sigma_ppb,
            jitter_rms_ns: self.jitter_rms_ticks * 1e9 / self.slope,
            last_period_ticks: self.last_period,
            consecutive_good: self.consecutive_good,
            total_pps: self.total_pps,
            rejected_intervals: self.rejected,
            missed_pps: self.missed,
            ambiguous_tp: self.ambiguous,
            assoc_agree: self.agree,
            offset: self.offset,
            generation: self.generation,
            anchors: self.anchors.len(),
            last_q_err_ps: self.last_q_err_ps,
            receiver_tacc_ns: self.receiver_tacc_ns,
        }
    }
}

/// Linear map between the host monotonic clock (µs) and FPGA ticks, from
/// paired samples (tick read bracketed by two monotonic reads). Used by the
/// NTP server and `/api/time` to timestamp "now" and packet arrival.
#[derive(Clone, Debug, Default)]
pub struct MonoMap {
    pts: VecDeque<(u64, u64)>,
    slope: f64, // ticks per µs
    pub residual_us: f64,
}

impl MonoMap {
    const N: usize = 16;

    pub fn clear(&mut self) {
        self.pts.clear();
        self.slope = 0.0;
    }

    pub fn add(&mut self, mono_us: u64, tick: u64, nominal_hz: u32) {
        if let Some(&(m, t)) = self.pts.back() {
            if mono_us <= m || tick <= t {
                self.pts.clear();
            }
        }
        self.pts.push_back((mono_us, tick));
        while self.pts.len() > Self::N {
            self.pts.pop_front();
        }
        let n = self.pts.len();
        if n < 2 {
            self.slope = nominal_hz as f64 / 1e6;
            return;
        }
        let (m0, t0) = self.pts[0];
        let (mx, my) = self.pts.iter().fold((0.0, 0.0), |(a, b), &(m, t)| (a + (m - m0) as f64, b + (t - t0) as f64));
        let (mx, my) = (mx / n as f64, my / n as f64);
        let (mut sxx, mut sxy) = (0.0, 0.0);
        for &(m, t) in &self.pts {
            let dx = (m - m0) as f64 - mx;
            sxx += dx * dx;
            sxy += dx * ((t - t0) as f64 - my);
        }
        if sxx > 0.0 {
            self.slope = sxy / sxx;
        }
        let icpt = my - self.slope * mx;
        let mut ss = 0.0;
        for &(m, t) in &self.pts {
            let r = (t - t0) as f64 - (icpt + self.slope * (m - m0) as f64);
            ss += r * r;
        }
        self.residual_us = libm::sqrt(ss / n as f64) / self.slope.max(1e-9);
        // re-anchor the newest point on the fit for extrapolation stability
    }

    pub fn tick_at(&self, mono_us: u64) -> Option<u64> {
        let &(m, t) = self.pts.back()?;
        let dt = (mono_us as f64 - m as f64) * self.slope;
        let v = t as f64 + dt;
        (v >= 0.0).then(|| libm::round(v) as u64)
    }

    pub fn age_us(&self, mono_us: u64) -> Option<u64> {
        self.pts.back().map(|&(m, _)| mono_us.saturating_sub(m))
    }

    pub fn ready(&self) -> bool {
        self.pts.len() >= 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ: u32 = 80_000_000;

    /// Model with PPS at a true rate `hz_true`, GPS second of count c = base + c.
    fn feed(m: &mut TimeModel, hz_true: f64, base_s: i64, from: u32, to: u32, tick0: u64) {
        for c in from..to {
            let tick = tick0 + libm::round(c as f64 * hz_true) as u64;
            m.on_pps(c, tick);
            // TIM-TP for the next pulse arrives 200 ms after this PPS
            let now = tick + (0.2 * hz_true) as u64;
            m.on_tim_tp((base_s + c as i64 + 1) * NS_PER_S, Some(-120), now, None, true);
        }
    }

    #[test]
    fn association_and_interpolation() {
        let hz = 80_000_004.0; // +50 ppb
        let mut m = TimeModel::new(HZ);
        feed(&mut m, hz, 1_400_000_000, 0, 20, 1_000);
        assert!(m.is_associated());
        assert!(m.qualified());
        let s = m.stats();
        assert!((s.freq_offset_ppb - 50.0).abs() < 1.0, "{s:?}");
        // event 0.25 s after PPS #10 -> interpolated exactly
        let t = 1_000 + libm::round(10.25 * hz) as u64;
        let e = m.tick_to_gps(t).unwrap();
        assert_eq!(e.method, Method::Interpolated);
        assert!((e.gps_ns - (1_400_000_010 * NS_PER_S + 250_000_000)).abs() <= 13, "{e:?}");
        // extrapolated 0.5 s after the last PPS (#19)
        let t = 1_000 + libm::round(19.5 * hz) as u64;
        let e = m.tick_to_gps(t).unwrap();
        assert_eq!(e.method, Method::Extrapolated);
        assert!((e.gps_ns - (1_400_000_019 * NS_PER_S + 500_000_000)).abs() <= 13, "{e:?}");
        // inverse
        let tick = m.gps_to_tick(1_400_000_021 * NS_PER_S).unwrap();
        let expect = 1_000 + libm::round(21.0 * hz) as u64;
        assert!((tick as i64 - expect as i64).abs() <= 2);
        assert_eq!(m.lock(expect - 100), Lock::Locked);
        assert_eq!(m.lock(expect + 5 * HZ as u64), Lock::Holdover);
    }

    #[test]
    fn needs_agreement_before_time() {
        let mut m = TimeModel::new(HZ);
        m.on_pps(0, 100);
        m.on_tim_tp(1_000 * NS_PER_S, None, 100 + HZ as u64 / 5, None, true);
        assert!(m.tick_to_gps(200).is_none());
        m.on_pps(1, 100 + HZ as u64);
        m.on_tim_tp(1_001 * NS_PER_S, None, 100 + HZ as u64 + HZ as u64 / 5, None, true);
        m.on_pps(2, 100 + 2 * HZ as u64);
        assert!(!m.is_associated());
        m.on_tim_tp(1_002 * NS_PER_S, None, 100 + 2 * HZ as u64 + 1000, None, true);
        assert!(m.is_associated());
        assert_eq!(m.pps_gps_second(2), Some(1_001));
    }

    #[test]
    fn late_tim_tp_is_ambiguous_not_misassociated() {
        let mut m = TimeModel::new(HZ);
        feed(&mut m, HZ as f64, 5_000, 0, 5, 0);
        let off = m.stats().offset;
        // a TIM-TP delayed past 0.9 s after the last PPS must be ignored
        let last = m.last_anchor().unwrap();
        m.on_tim_tp(999 * NS_PER_S, None, last.tick + (0.95 * HZ as f64) as u64, None, true);
        assert_eq!(m.stats().offset, off);
        assert_eq!(m.stats().ambiguous_tp, 1);
        // non-integer pulse time ignored
        m.on_tim_tp(5_006 * NS_PER_S + 1, None, last.tick + 10, None, true);
        assert_eq!(m.stats().offset, off);
    }

    #[test]
    fn persistent_conflict_reassociates_with_new_generation() {
        let mut m = TimeModel::new(HZ);
        feed(&mut m, HZ as f64, 5_000, 0, 5, 0);
        let g = m.generation();
        // receiver jumps by one second (e.g. after reset)
        feed(&mut m, HZ as f64, 5_001, 5, 6, 0);
        assert_eq!(m.stats().offset, Some(5_000), "single conflict tolerated");
        feed(&mut m, HZ as f64, 5_001, 6, 9, 0);
        assert_eq!(m.stats().offset, Some(5_001));
        assert!(m.generation() > g);
    }

    #[test]
    fn bad_intervals_and_gaps() {
        let mut m = TimeModel::new(HZ);
        feed(&mut m, HZ as f64, 0, 0, 12, 0);
        assert_eq!(m.consecutive_good(), 11);
        // missed PPS #12, next is #13
        m.on_pps(13, 13 * HZ as u64);
        assert_eq!(m.stats().missed_pps, 1);
        assert_eq!(m.consecutive_good(), 0);
        // a glitch 1000 ppm off is rejected
        m.on_pps(14, 14 * HZ as u64 + 80_000);
        assert_eq!(m.stats().rejected_intervals, 1);
        // counter went backwards: discontinuity
        let g = m.generation();
        m.on_pps(3, 20 * HZ as u64);
        assert!(m.generation() > g);
        assert!(!m.is_associated());
    }

    #[test]
    fn jitter_reflected_in_uncertainty() {
        let mut m = TimeModel::new(HZ);
        for c in 0..30u32 {
            let jitter = if c % 2 == 0 { 4 } else { -4 }; // ±50 ns
            let tick = (c as i64 * HZ as i64 + jitter) as u64 + 1_000_000;
            m.on_pps(c, tick);
            m.on_tim_tp((100 + c as i64 + 1) * NS_PER_S, None, tick + 1000, None, true);
        }
        let s = m.stats();
        assert!(s.jitter_rms_ns > 30.0 && s.jitter_rms_ns < 70.0, "{s:?}");
    }

    #[test]
    fn mono_map() {
        let mut mm = MonoMap::default();
        for i in 0..10u64 {
            mm.add(1_000 + i * 100_000, 5_000 + i * 8_000_000, HZ);
        }
        assert_eq!(mm.tick_at(1_000 + 950_000), Some(5_000 + 76_000_000));
        assert!(mm.residual_us < 0.01);
    }
}
