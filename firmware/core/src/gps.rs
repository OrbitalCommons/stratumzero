//! MAX-M10S configuration transaction (timing-and-displays.md "Receiver
//! startup and command transaction rules"):
//!
//! 1. Detect with checksummed MON-VER at 38400, then the deliberate probe list.
//! 2. One RAM-layer VALSET at a time; require ACK-ACK for (0x06,0x8A), fail on NAK.
//! 3. VALGET each setting and compare; bounded retries.
//! 4. Switch to 115200 separately: send, drain TX, switch host; the ACK may be
//!    lost across the transition, so confirm with MON-VER + VALGET at the new
//!    rate and fall back to the old rate deterministically.
//! 5. Read (never write) the cable/user delay keys.
//!
//! Pure state machine: feed frames and time, apply returned [`Action`]s.

use crate::m10::{self, CfgItem};
use crate::ubx::{self, Ack, Frame, MonVer};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Send(Vec<u8>),
    SetBaud(u32),
    /// Wait for the UART TX FIFO to drain.
    Flush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Probe { baud_idx: usize, attempt: u8 },
    Set { idx: usize, attempt: u8 },
    Get { idx: usize, attempt: u8 },
    BaudSwitch { attempt: u8 },
    BaudVerify { attempt: u8 },
    BaudFallback { attempt: u8 },
    BaudReadback { attempt: u8 },
    ReadCal { idx: usize },
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CalValue {
    pub name: &'static str,
    pub key: u32,
    pub value: Option<u64>,
}

pub const PROBE_TIMEOUT_MS: u64 = 1_200;
pub const ACK_TIMEOUT_MS: u64 = 600;
pub const RETRIES: u8 = 3;
pub const BAUD_SETTLE_MS: u64 = 120;

#[derive(Clone, Debug, Serialize)]
pub struct Configurator {
    pub phase: Phase,
    pub baud: u32,
    pub deadline_ms: u64,
    pub mon_ver: Option<MonVer>,
    pub cal: Vec<CalValue>,
    pub failure: Option<String>,
    pub naks: u32,
    pub timeouts: u32,
    pub mismatches: u32,
    pub items_ok: usize,
    #[serde(skip)]
    items: &'static [CfgItem],
}

impl Default for Configurator {
    fn default() -> Self {
        Self::new()
    }
}

impl Configurator {
    pub fn new() -> Self {
        Configurator {
            phase: Phase::Idle,
            baud: m10::INITIAL_BAUD,
            deadline_ms: 0,
            mon_ver: None,
            cal: Vec::new(),
            failure: None,
            naks: 0,
            timeouts: 0,
            mismatches: 0,
            items_ok: 0,
            items: &m10::STARTUP,
        }
    }

    pub fn done(&self) -> bool {
        self.phase == Phase::Done
    }
    pub fn failed(&self) -> bool {
        self.phase == Phase::Failed
    }
    pub fn active(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Done | Phase::Failed)
    }

    fn mon_ver_poll() -> Vec<u8> {
        ubx::poll(ubx::class::MON, ubx::id::MON_VER)
    }

    /// Begin (or restart) the transaction.
    pub fn start(&mut self, now: u64) -> Vec<Action> {
        *self = Configurator::new();
        self.enter_probe(now, 0, 1)
    }

    fn enter_probe(&mut self, now: u64, baud_idx: usize, attempt: u8) -> Vec<Action> {
        let b = m10::PROBE_BAUDS[baud_idx];
        self.baud = b;
        self.phase = Phase::Probe { baud_idx, attempt };
        self.deadline_ms = now + PROBE_TIMEOUT_MS;
        vec![Action::SetBaud(b), Action::Send(Self::mon_ver_poll())]
    }

    fn enter_set(&mut self, now: u64, idx: usize, attempt: u8) -> Vec<Action> {
        if idx >= self.items.len() {
            return self.enter_baud_switch(now, 1);
        }
        self.phase = Phase::Set { idx, attempt };
        self.deadline_ms = now + ACK_TIMEOUT_MS;
        vec![Action::Send(self.items[idx].set_frame())]
    }

    fn enter_get(&mut self, now: u64, idx: usize, attempt: u8) -> Vec<Action> {
        self.phase = Phase::Get { idx, attempt };
        self.deadline_ms = now + ACK_TIMEOUT_MS;
        vec![Action::Send(self.items[idx].readback_frame())]
    }

    fn enter_baud_switch(&mut self, now: u64, attempt: u8) -> Vec<Action> {
        if self.baud == m10::TARGET_BAUD {
            // already at target (receiver retained BBR config): just confirm
            return self.enter_baud_readback(now, 1);
        }
        self.phase = Phase::BaudSwitch { attempt };
        self.deadline_ms = now + BAUD_SETTLE_MS;
        vec![Action::Send(m10::BAUD_ITEM.set_frame()), Action::Flush]
    }

    fn enter_baud_readback(&mut self, now: u64, attempt: u8) -> Vec<Action> {
        self.phase = Phase::BaudReadback { attempt };
        self.deadline_ms = now + ACK_TIMEOUT_MS;
        vec![Action::Send(m10::BAUD_ITEM.readback_frame())]
    }

    fn enter_cal(&mut self, now: u64, idx: usize) -> Vec<Action> {
        if idx >= m10::CALIBRATION_KEYS.len() {
            self.phase = Phase::Done;
            return Vec::new();
        }
        let (name, key) = m10::CALIBRATION_KEYS[idx];
        if self.cal.len() <= idx {
            self.cal.push(CalValue { name, key, value: None });
        }
        self.phase = Phase::ReadCal { idx };
        self.deadline_ms = now + ACK_TIMEOUT_MS;
        vec![Action::Send(ubx::cfg_valget(0, &[key]))]
    }

    fn fail(&mut self, why: String) -> Vec<Action> {
        self.failure = Some(why);
        self.phase = Phase::Failed;
        Vec::new()
    }

    pub fn on_frame(&mut self, now: u64, f: &Frame) -> Vec<Action> {
        let ack = Ack::decode(f);
        match self.phase {
            Phase::Probe { .. } | Phase::BaudVerify { .. } | Phase::BaudFallback { .. } => {
                if let Ok(mv) = MonVer::decode(f) {
                    self.mon_ver = Some(mv);
                    return match self.phase {
                        Phase::Probe { .. } => self.enter_set(now, 0, 1),
                        Phase::BaudVerify { .. } => self.enter_baud_readback(now, 1),
                        Phase::BaudFallback { attempt } => self.enter_baud_switch(now, attempt + 1),
                        _ => unreachable!(),
                    };
                }
            }
            Phase::Set { idx, attempt } => match ack {
                Some(Ack::Ack { class: 0x06, id: 0x8A }) => return self.enter_get(now, idx, attempt),
                Some(Ack::Nak { class: 0x06, id: 0x8A }) => {
                    self.naks += 1;
                    return self.fail(alloc::format!("NAK for {}", self.items[idx].name));
                }
                _ => {}
            },
            Phase::Get { idx, attempt } => {
                if let Ok(vals) = ubx::decode_valget_response(f) {
                    let item = self.items[idx];
                    if let Some(&(_, v)) = vals.iter().find(|(k, _)| *k == item.key) {
                        if v == item.value {
                            self.items_ok += 1;
                            return self.enter_set(now, idx + 1, 1);
                        }
                        self.mismatches += 1;
                        return self.retry_set(now, idx, attempt, "readback mismatch");
                    }
                } else if let Some(Ack::Nak { class: 0x06, id: 0x8B }) = ack {
                    self.naks += 1;
                    return self.fail(alloc::format!("VALGET NAK for {}", self.items[idx].name));
                }
            }
            Phase::BaudReadback { .. } => {
                if let Ok(vals) = ubx::decode_valget_response(f) {
                    if vals.iter().any(|&(k, v)| k == m10::BAUD_ITEM.key && v == m10::TARGET_BAUD as u64) {
                        return self.enter_cal(now, 0);
                    }
                    return self.fail("baud readback mismatch".into());
                }
            }
            Phase::ReadCal { idx } => {
                if let Ok(vals) = ubx::decode_valget_response(f) {
                    let key = m10::CALIBRATION_KEYS[idx].1;
                    if let Some(&(_, v)) = vals.iter().find(|(k, _)| *k == key) {
                        self.cal[idx].value = Some(v);
                    }
                    return self.enter_cal(now, idx + 1);
                }
                if let Some(Ack::Nak { .. }) = ack {
                    return self.enter_cal(now, idx + 1);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn retry_set(&mut self, now: u64, idx: usize, attempt: u8, why: &str) -> Vec<Action> {
        if attempt >= RETRIES {
            return self.fail(alloc::format!("{} for {} after {} attempts", why, self.items[idx].name, attempt));
        }
        self.enter_set(now, idx, attempt + 1)
    }

    /// Handle timeouts; call regularly.
    pub fn tick(&mut self, now: u64) -> Vec<Action> {
        if !self.active() || now < self.deadline_ms {
            return Vec::new();
        }
        match self.phase {
            Phase::Probe { baud_idx, attempt } => {
                self.timeouts += 1;
                if attempt < 2 {
                    self.enter_probe(now, baud_idx, attempt + 1)
                } else if baud_idx + 1 < m10::PROBE_BAUDS.len() {
                    self.enter_probe(now, baud_idx + 1, 1)
                } else {
                    self.fail("no checksummed MON-VER at any probe baud".into())
                }
            }
            Phase::Set { idx, attempt } => {
                self.timeouts += 1;
                self.retry_set(now, idx, attempt, "ACK timeout")
            }
            Phase::Get { idx, attempt } => {
                self.timeouts += 1;
                if attempt >= RETRIES {
                    return self.fail(alloc::format!("VALGET timeout for {}", self.items[idx].name));
                }
                self.enter_get(now, idx, attempt + 1)
            }
            Phase::BaudSwitch { attempt } => {
                // TX drained and settled: switch host side, confirm at new rate
                self.baud = m10::TARGET_BAUD;
                self.phase = Phase::BaudVerify { attempt };
                self.deadline_ms = now + PROBE_TIMEOUT_MS;
                vec![Action::SetBaud(m10::TARGET_BAUD), Action::Send(Self::mon_ver_poll())]
            }
            Phase::BaudVerify { attempt } => {
                self.timeouts += 1;
                // deterministic recovery: is it still at the old rate?
                self.baud = m10::INITIAL_BAUD;
                self.phase = Phase::BaudFallback { attempt };
                self.deadline_ms = now + PROBE_TIMEOUT_MS;
                vec![Action::SetBaud(m10::INITIAL_BAUD), Action::Send(Self::mon_ver_poll())]
            }
            Phase::BaudFallback { attempt } => {
                self.timeouts += 1;
                if attempt >= RETRIES {
                    return self.fail("receiver lost during baud change".into());
                }
                // try the new rate once more
                self.baud = m10::TARGET_BAUD;
                self.phase = Phase::BaudVerify { attempt: attempt + 1 };
                self.deadline_ms = now + PROBE_TIMEOUT_MS;
                vec![Action::SetBaud(m10::TARGET_BAUD), Action::Send(Self::mon_ver_poll())]
            }
            Phase::BaudReadback { attempt } => {
                self.timeouts += 1;
                if attempt >= RETRIES {
                    return self.fail("baud readback timeout".into());
                }
                self.enter_baud_readback(now, attempt + 1)
            }
            Phase::ReadCal { idx } => self.enter_cal(now, idx + 1),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::receiver::Receiver;
    use crate::ubx::{Packet, Parser};

    /// Drive configurator <-> simulated receiver over a "wire" honouring baud.
    fn run(rx: &mut Receiver, c: &mut Configurator, until: u64) -> u64 {
        let mut host_baud = 0;
        let mut parser = Parser::new();
        let mut now = 0;
        let mut acts = c.start(now);
        while now < until && c.active() {
            for a in acts.drain(..) {
                match a {
                    Action::SetBaud(b) => host_baud = b,
                    Action::Send(bytes) => rx.uart_in(&bytes, host_baud),
                    Action::Flush => {}
                }
            }
            let out = rx.uart_out(host_baud);
            let mut pk = Vec::new();
            parser.push_slice(&out, &mut pk);
            for p in pk {
                if let Packet::Ubx(f) = p {
                    acts.extend(c.on_frame(now, &f));
                }
            }
            now += 10;
            acts.extend(c.tick(now));
        }
        now
    }

    #[test]
    fn configures_fresh_receiver() {
        let mut rx = Receiver::new(38_400);
        let mut c = Configurator::new();
        run(&mut rx, &mut c, 60_000);
        assert!(c.done(), "{:?} {:?}", c.phase, c.failure);
        assert_eq!(c.items_ok, m10::STARTUP.len());
        assert_eq!(rx.baud, 115_200);
        assert!(c.mon_ver.as_ref().unwrap().protver().is_some());
        assert_eq!(c.cal.len(), 2);
        assert_eq!(c.cal[0].value, Some(50));
        for it in m10::STARTUP.iter() {
            assert_eq!(rx.get(it.key), Some(it.value), "{}", it.name);
        }
    }

    #[test]
    fn finds_receiver_already_at_115200() {
        let mut rx = Receiver::new(115_200);
        let mut c = Configurator::new();
        run(&mut rx, &mut c, 60_000);
        assert!(c.done(), "{:?} {:?}", c.phase, c.failure);
        assert!(c.timeouts >= 2, "probed 38400 twice first");
    }

    #[test]
    fn nak_fails_transaction() {
        let mut rx = Receiver::new(38_400);
        rx.nak_key = Some(0x2091_0179);
        let mut c = Configurator::new();
        run(&mut rx, &mut c, 60_000);
        assert!(c.failed());
        assert!(c.failure.as_ref().unwrap().contains("TIM_TM2"));
    }

    #[test]
    fn lost_ack_across_baud_change_recovers() {
        let mut rx = Receiver::new(38_400);
        rx.drop_baud_ack = true;
        let mut c = Configurator::new();
        run(&mut rx, &mut c, 60_000);
        assert!(c.done(), "{:?} {:?}", c.phase, c.failure);
    }

    #[test]
    fn silent_receiver_fails_after_probe_list() {
        let mut rx = Receiver::new(38_400);
        rx.mute = true;
        let mut c = Configurator::new();
        let t = run(&mut rx, &mut c, 60_000);
        assert!(c.failed());
        assert!(t >= PROBE_TIMEOUT_MS * 8);
    }
}
