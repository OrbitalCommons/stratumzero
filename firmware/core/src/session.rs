//! Calibration capture sessions: an explicit start/stop window during which
//! every FPGA trigger-input edge is recorded with its UTC/GPS timestamp,
//! refined to retrospective interpolation once the following PPS is known.
//! Discontinuities (time-model generation change, FIFO overflow, power state
//! leaving RUN) are recorded and invalidate completeness rather than being
//! hidden.

use crate::events::FpgaEvent;
use crate::fpga::EventKind;
use crate::timemodel::Estimate;
use alloc::string::String;
use alloc::vec::Vec;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edges {
    Rising,
    Falling,
    Both,
}

impl Edges {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "rising" => Edges::Rising,
            "falling" => Edges::Falling,
            "both" => Edges::Both,
            _ => return None,
        })
    }
    fn accepts(&self, k: EventKind) -> bool {
        matches!((self, k), (Edges::Rising | Edges::Both, EventKind::TrigRise) | (Edges::Falling | Edges::Both, EventKind::TrigFall))
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Session {
    pub id: u32,
    pub name: String,
    pub edges: Edges,
    pub max_events: usize,
    pub started_us: u64,
    pub stopped_us: Option<u64>,
    pub start_generation: u32,
    /// Power/time state was calibrated (RUN) for the whole session.
    pub calibrated: bool,
    pub discontinuities: u32,
    pub fifo_overflow: bool,
    pub truncated: bool,
    /// Caller-supplied metadata (JSON object text, <= 1 KiB).
    pub meta: String,
    pub events: Vec<FpgaEvent>,
}

impl Session {
    pub fn complete(&self) -> bool {
        self.discontinuities == 0 && !self.fifo_overflow && !self.truncated
    }
    pub fn pending(&self) -> usize {
        self.events.iter().filter(|e| !e.final_time).count()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sessions {
    pub active: Option<Session>,
    pub last: Option<Session>,
    next_id: u32,
    pub cap: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionError {
    AlreadyActive,
    NotActive,
    /// The event buffer (`max_events` records) could not be reserved.
    NoMemory,
}

impl Sessions {
    pub fn new(cap: usize) -> Self {
        Sessions { cap, next_id: 1, ..Default::default() }
    }

    pub fn start(&mut self, name: String, edges: Edges, max_events: Option<usize>, now_us: u64, generation: u32, calibrated: bool) -> Result<u32, SessionError> {
        if self.active.is_some() {
            return Err(SessionError::AlreadyActive);
        }
        let max_events = max_events.unwrap_or(self.cap).min(self.cap);
        // Reserve the whole buffer now, fallibly: growing by doubling mid-capture needed
        // old + new buffers at once, and an allocation failure there aborts the firmware.
        // Free the previous session's records first; its summary is the API's job.
        self.last = None;
        let mut events = Vec::new();
        if events.try_reserve_exact(max_events).is_err() {
            return Err(SessionError::NoMemory);
        }
        let id = self.next_id;
        self.next_id += 1;
        self.active = Some(Session { id, name, edges, max_events, started_us: now_us, stopped_us: None, start_generation: generation, calibrated, discontinuities: 0, fifo_overflow: false, truncated: false, meta: String::new(), events });
        Ok(id)
    }

    pub fn stop(&mut self, now_us: u64) -> Result<&Session, SessionError> {
        let mut s = self.active.take().ok_or(SessionError::NotActive)?;
        s.stopped_us = Some(now_us);
        self.last = Some(s);
        Ok(self.last.as_ref().unwrap())
    }

    pub fn on_event(&mut self, ev: &FpgaEvent) {
        let Some(s) = self.active.as_mut() else { return };
        if ev.flags & crate::fpga::EventRecord::FLAG_OVERFLOW_BEFORE != 0 {
            s.fifo_overflow = true;
        }
        if let Some(g) = ev.generation {
            if g != s.start_generation {
                s.discontinuities += 1;
                s.start_generation = g;
            }
        }
        if !s.edges.accepts(ev.kind) {
            return;
        }
        if s.events.len() >= s.max_events {
            s.truncated = true;
            return;
        }
        s.events.push(*ev);
    }

    /// Re-evaluate non-final events (call after each PPS).
    pub fn refine_with(&mut self, f: impl Fn(u64) -> Option<Estimate>) {
        for s in [self.active.as_mut(), self.last.as_mut()].into_iter().flatten() {
            for e in s.events.iter_mut().filter(|e| !e.final_time) {
                e.refine(f(e.tick));
            }
        }
    }

    pub fn note_discontinuity(&mut self) {
        if let Some(s) = self.active.as_mut() {
            s.discontinuities += 1;
        }
    }

    pub fn note_uncalibrated(&mut self) {
        if let Some(s) = self.active.as_mut() {
            s.calibrated = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fpga::EventRecord;
    use crate::timemodel::Method;

    fn ev(kind: EventKind, seq: u32, method: Option<Method>) -> FpgaEvent {
        let rec = EventRecord { kind, type_code: kind.code(), flags: 0, seq, tick: seq as u64 * 100, pps_count: 1 };
        FpgaEvent::new(&rec, 0, method.map(|m| Estimate { gps_ns: seq as i64, uncertainty_ns: 10.0, method: m, generation: 0 }))
    }

    #[test]
    fn lifecycle_and_refinement() {
        let mut s = Sessions::new(4);
        let id = s.start("cam".into(), Edges::Rising, None, 5, 0, true).unwrap();
        assert_eq!(s.start("x".into(), Edges::Both, None, 6, 0, true), Err(SessionError::AlreadyActive));
        s.on_event(&ev(EventKind::TrigRise, 1, Some(Method::Extrapolated)));
        s.on_event(&ev(EventKind::TrigFall, 2, Some(Method::Interpolated)));
        s.on_event(&ev(EventKind::Pps, 3, Some(Method::Interpolated)));
        assert_eq!(s.active.as_ref().unwrap().events.len(), 1);
        assert_eq!(s.active.as_ref().unwrap().pending(), 1);
        s.refine_with(|t| Some(Estimate { gps_ns: t as i64 + 7, uncertainty_ns: 5.0, method: Method::Interpolated, generation: 0 }));
        assert_eq!(s.active.as_ref().unwrap().pending(), 0);
        assert_eq!(s.active.as_ref().unwrap().events[0].gps_ns, Some(107));
        for i in 0..10 {
            s.on_event(&ev(EventKind::TrigRise, 10 + i, None));
        }
        let done = s.stop(9).unwrap();
        assert_eq!(done.id, id);
        assert!(done.truncated && !done.complete());
        assert_eq!(done.events.len(), 4);
        assert_eq!(s.stop(10).unwrap_err(), SessionError::NotActive);
    }

    #[test]
    fn generation_change_is_discontinuity() {
        let mut s = Sessions::new(10);
        s.start("a".into(), Edges::Both, None, 0, 0, true).unwrap();
        let mut e = ev(EventKind::TrigRise, 1, Some(Method::Interpolated));
        e.generation = Some(1);
        s.on_event(&e);
        assert_eq!(s.active.as_ref().unwrap().discontinuities, 1);
    }
}
