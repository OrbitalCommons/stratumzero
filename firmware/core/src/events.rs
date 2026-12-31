//! FPGA event records and their join with receiver TIM-TM2 time marks.
//!
//! Rules (timing-and-displays.md "What to capture on an external trigger"):
//! join by **edge count and measured time**, never "the most recent serial
//! sentence". The receiver counts every rising edge (16-bit, wraps) but only
//! reports the last rising/falling edge per navigation epoch; the FPGA records
//! every edge with a 24-bit per-type sequence. The difference
//! `(fpga_rise_seq - tm2_count) mod 2^16` is constant within a continuous
//! session; it is learned from a time-coincident match and then required.
//! Records are emitted even without GNSS time, explicitly marked.

use crate::fpga::{EventKind, EventRecord};
use crate::timemodel::{Estimate, Method};
use crate::ubx::TimTm2;
use alloc::collections::VecDeque;
use serde::Serialize;

/// An FPGA FIFO record with its time assignment.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct FpgaEvent {
    pub kind: EventKind,
    pub fpga_seq: u32,
    pub flags: u8,
    pub tick: u64,
    pub pps_count: u32,
    /// Host monotonic time the record was drained (transport metadata only).
    pub drained_us: u64,
    pub gps_ns: Option<i64>,
    pub uncertainty_ns: Option<f64>,
    pub method: Option<Method>,
    pub generation: Option<u32>,
    /// False until a later PPS allows retrospective interpolation.
    pub final_time: bool,
}

impl FpgaEvent {
    pub fn new(r: &EventRecord, drained_us: u64, est: Option<Estimate>) -> Self {
        FpgaEvent {
            kind: r.kind,
            fpga_seq: r.seq,
            flags: r.flags,
            tick: r.tick,
            pps_count: r.pps_count,
            drained_us,
            gps_ns: est.map(|e| e.gps_ns),
            uncertainty_ns: est.map(|e| e.uncertainty_ns),
            method: est.map(|e| e.method),
            generation: est.map(|e| e.generation),
            final_time: est.is_some_and(|e| e.method == Method::Interpolated),
        }
    }

    pub fn refine(&mut self, est: Option<Estimate>) {
        if self.final_time {
            return;
        }
        if let Some(e) = est {
            self.gps_ns = Some(e.gps_ns);
            self.uncertainty_ns = Some(e.uncertainty_ns);
            self.method = Some(e.method);
            self.generation = Some(e.generation);
            self.final_time = e.method == Method::Interpolated;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinStatus {
    /// Count-consistent and time-coincident with an FPGA rising edge.
    Matched,
    /// Count-consistent, but FPGA time unavailable (not associated).
    MatchedByCount,
    /// No FPGA rising edge within tolerance / with the expected count.
    Unmatched,
    /// Time-coincident edge exists but the count offset disagrees.
    CountMismatch,
    /// TM2 had no new valid rising edge in the GNSS time base.
    NoValidTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TimeMark {
    pub rx_us: u64,
    pub tm2: TimTm2,
    pub rising_gps_ns: Option<i64>,
    pub falling_gps_ns: Option<i64>,
    pub status: JoinStatus,
    pub fpga_seq: Option<u32>,
    pub fpga_tick: Option<u64>,
    pub fpga_gps_ns: Option<i64>,
    /// fpga_gps_ns - rising_gps_ns
    pub delta_ns: Option<i64>,
    /// TM2 rising-edge counts skipped since the previous mark (decimation).
    pub skipped_edges: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct JoinConfig {
    pub tolerance_ns: i64,
    pub keep: usize,
}

impl Default for JoinConfig {
    fn default() -> Self {
        JoinConfig { tolerance_ns: 100_000, keep: 64 }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct JoinStats {
    pub matched: u32,
    pub matched_by_count: u32,
    pub unmatched: u32,
    pub count_mismatch: u32,
    pub no_valid_time: u32,
    pub count_offset: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct Joiner {
    pub cfg: JoinConfig,
    rises: VecDeque<FpgaEvent>,
    pub stats: JoinStats,
    last_count: Option<u16>,
    generation: Option<u32>,
}

impl Joiner {
    pub fn new(cfg: JoinConfig) -> Self {
        Joiner { cfg, rises: VecDeque::new(), stats: JoinStats::default(), last_count: None, generation: None }
    }

    /// Discontinuity (FPGA reload, receiver reset, overflow): forget the
    /// learned count offset.
    pub fn reset(&mut self) {
        self.rises.clear();
        self.stats.count_offset = None;
        self.last_count = None;
        self.generation = None;
    }

    pub fn on_fpga(&mut self, ev: &FpgaEvent) {
        if ev.kind != EventKind::TrigRise {
            return;
        }
        if ev.flags & EventRecord::FLAG_OVERFLOW_BEFORE != 0 {
            // FIFO lost records: count continuity can no longer be trusted
            self.stats.count_offset = None;
        }
        self.rises.push_back(*ev);
        while self.rises.len() > self.cfg.keep {
            self.rises.pop_front();
        }
    }

    /// Update stored rising events' times (after a later PPS arrives).
    pub fn refine_with(&mut self, f: impl Fn(u64) -> Option<Estimate>) {
        for e in self.rises.iter_mut() {
            e.refine(f(e.tick));
        }
    }

    pub fn on_tm2(&mut self, tm2: TimTm2, rx_us: u64) -> TimeMark {
        self.on_tm2_calibrated(tm2, rx_us, 0)
    }

    pub fn on_tm2_calibrated(&mut self, tm2: TimTm2, rx_us: u64, trig_in_delay_ns: i64) -> TimeMark {
        let rising = tm2.rising_gps_ns().map(|g| g - trig_in_delay_ns);
        let falling = tm2.falling_gps_ns().map(|g| g - trig_in_delay_ns);
        let skipped = self.last_count.map(|c| tm2.count.wrapping_sub(c).wrapping_sub(1));
        if tm2.new_rising() {
            self.last_count = Some(tm2.count);
        }
        let mut m = TimeMark { rx_us, tm2, rising_gps_ns: rising, falling_gps_ns: falling, status: JoinStatus::NoValidTime, fpga_seq: None, fpga_tick: None, fpga_gps_ns: None, delta_ns: None, skipped_edges: if tm2.new_rising() { skipped } else { None } };
        let Some(r) = rising else {
            self.stats.no_valid_time += 1;
            return m;
        };
        let expect_seq_lo = self.stats.count_offset.map(|o| tm2.count.wrapping_add(o));
        // time-coincident candidates
        let near = |e: &FpgaEvent| e.gps_ns.map(|g| (g - r).abs() <= self.cfg.tolerance_ns).unwrap_or(false);
        let by_time: alloc::vec::Vec<FpgaEvent> = self.rises.iter().filter(|e| near(e)).copied().collect();
        let by_count = expect_seq_lo.and_then(|lo| self.rises.iter().rev().find(|e| e.fpga_seq as u16 == lo).copied());

        let chosen = match (by_count, by_time.len()) {
            (Some(c), _) if c.gps_ns.is_none() => {
                m.status = JoinStatus::MatchedByCount;
                self.stats.matched_by_count += 1;
                Some(c)
            }
            (Some(c), _) if near(&c) => {
                m.status = JoinStatus::Matched;
                self.stats.matched += 1;
                Some(c)
            }
            (Some(_), n) if n > 0 => {
                m.status = JoinStatus::CountMismatch;
                self.stats.count_mismatch += 1;
                None
            }
            (None, 1) if self.stats.count_offset.is_none() => {
                // learn the offset from an unambiguous coincidence
                let c = by_time[0];
                self.stats.count_offset = Some((c.fpga_seq as u16).wrapping_sub(tm2.count));
                m.status = JoinStatus::Matched;
                self.stats.matched += 1;
                Some(c)
            }
            (None, n) if n > 0 && self.stats.count_offset.is_some() => {
                m.status = JoinStatus::CountMismatch;
                self.stats.count_mismatch += 1;
                None
            }
            _ => {
                m.status = JoinStatus::Unmatched;
                self.stats.unmatched += 1;
                None
            }
        };
        if let Some(c) = chosen {
            m.fpga_seq = Some(c.fpga_seq);
            m.fpga_tick = Some(c.tick);
            m.fpga_gps_ns = c.gps_ns;
            m.delta_ns = c.gps_ns.map(|g| g - r);
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ubx::TimTm2;

    fn rise(seq: u32, gps_ns: Option<i64>) -> FpgaEvent {
        FpgaEvent { kind: EventKind::TrigRise, fpga_seq: seq, flags: 0, tick: seq as u64 * 1000, pps_count: 0, drained_us: 0, gps_ns, uncertainty_ns: Some(20.0), method: Some(Method::Interpolated), generation: Some(0), final_time: true }
    }

    fn tm2(count: u16, gps_ns: i64) -> TimTm2 {
        let (wn, ms, sub) = crate::gpstime::ns_to_week_tow(gps_ns);
        TimTm2 { ch: 0, flags: 0x80 | 0x40 | 0x20 | 0x08, count, wn_r: wn, tow_ms_r: ms, tow_sub_ms_r_ns: sub, acc_est_ns: 20, ..Default::default() }
    }

    const T0: i64 = 1_400_000_000_000_000_000;

    #[test]
    fn learns_offset_then_requires_count() {
        let mut j = Joiner::new(JoinConfig::default());
        j.on_fpga(&rise(10, Some(T0 + 100)));
        let m = j.on_tm2(tm2(3, T0), 0);
        assert_eq!(m.status, JoinStatus::Matched);
        assert_eq!(m.delta_ns, Some(100));
        assert_eq!(j.stats.count_offset, Some(7));
        // decimation: edges 11,12 not reported, 13 is
        for s in 11..=13 {
            j.on_fpga(&rise(s, Some(T0 + (s as i64 - 10) * 100_000_000)));
        }
        let m = j.on_tm2(tm2(6, T0 + 300_000_000 + 50), 0);
        assert_eq!(m.status, JoinStatus::Matched);
        assert_eq!(m.fpga_seq, Some(13));
        assert_eq!(m.skipped_edges, Some(2));
    }

    #[test]
    fn coincident_but_wrong_count_is_flagged() {
        let mut j = Joiner::new(JoinConfig::default());
        j.on_fpga(&rise(10, Some(T0)));
        j.on_tm2(tm2(3, T0), 0);
        j.on_fpga(&rise(11, Some(T0 + 1_000_000_000)));
        // receiver claims count 5 (would need fpga seq 12) at the time of seq 11
        let m = j.on_tm2(tm2(5, T0 + 1_000_000_000), 0);
        assert_eq!(m.status, JoinStatus::CountMismatch);
        assert_eq!(m.fpga_seq, None);
    }

    #[test]
    fn match_by_count_without_fpga_time() {
        let mut j = Joiner::new(JoinConfig::default());
        j.on_fpga(&rise(10, Some(T0)));
        j.on_tm2(tm2(3, T0), 0);
        j.on_fpga(&rise(11, None));
        let m = j.on_tm2(tm2(4, T0 + 10), 0);
        assert_eq!(m.status, JoinStatus::MatchedByCount);
        assert_eq!(m.fpga_seq, Some(11));
    }

    #[test]
    fn invalid_tm2_is_recorded_not_joined() {
        let mut j = Joiner::new(JoinConfig::default());
        j.on_fpga(&rise(1, Some(T0)));
        let mut t = tm2(1, T0);
        t.flags &= !0x40; // time not valid
        let m = j.on_tm2(t, 0);
        assert_eq!(m.status, JoinStatus::NoValidTime);
        let m = j.on_tm2(tm2(9, T0 + 5_000_000_000), 0);
        assert_eq!(m.status, JoinStatus::Unmatched);
    }

    #[test]
    fn overflow_forgets_offset() {
        let mut j = Joiner::new(JoinConfig::default());
        j.on_fpga(&rise(10, Some(T0)));
        j.on_tm2(tm2(3, T0), 0);
        let mut e = rise(20, Some(T0 + 1_000_000_000));
        e.flags = EventRecord::FLAG_OVERFLOW_BEFORE;
        j.on_fpga(&e);
        assert_eq!(j.stats.count_offset, None);
    }
}
