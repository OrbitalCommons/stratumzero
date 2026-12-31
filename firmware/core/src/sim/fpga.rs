//! Register-level model of the gateware implementing `docs/fpga-spi-abi.md`,
//! answering the exact SPI byte framing (so the real [`crate::fpga::Fpga`]
//! client is exercised). Timebase: the OCXO tick counter supplied by the board.

use crate::fpga::{reg, Control, DisplayMode, EventKind, EventRecord, ABI_VERSION, ID_VALUE, READ};
use alloc::collections::VecDeque;

pub const SIM_BUILD_ID: u32 = 0x5131_0001;
pub const FIFO_DEPTH: usize = 512;

pub struct FpgaModel {
    pub configured: bool,
    pub tick_hz: u32,
    pub control: u32,
    pub scratch: u32,
    pub pattern: u32,
    pub phase_inc: u32,
    pub align_preset: u32,
    pub phase_adj_total: i64,
    tick_hi_latch: u32,
    pps_hi_latch: u32,
    pub pps_count: u32,
    pub pps_tick: u64,
    pub pps_period: u32,
    pub pps_seen: bool,
    pub pps_last_us: u64,
    pub trig_count: u32,
    seq: [u32; 5],
    fifo: VecDeque<[u32; 4]>,
    pub fifo_overflow: bool,
    overflow_pending: bool,
    pub watchdog_expired: bool,
    pub last_kick_us: u64,
    pub out_at: u64,
    pub out_width: u32,
    pub out_period: u32,
    pub out_armed: bool,
    out_at_lo: u32,
    /// Ticks and status inputs provided by the board each access.
    pub now_tick: u64,
    pub now_us: u64,
    pub ocxo_running: bool,
    pub transactions: u64,
    cursor: usize,
}

impl FpgaModel {
    pub fn new(tick_hz: u32) -> Self {
        FpgaModel {
            configured: false,
            tick_hz,
            control: 0,
            scratch: 0,
            pattern: 0,
            phase_inc: 0,
            align_preset: 0,
            phase_adj_total: 0,
            tick_hi_latch: 0,
            pps_hi_latch: 0,
            pps_count: 0,
            pps_tick: 0,
            pps_period: 0,
            pps_seen: false,
            pps_last_us: 0,
            trig_count: 0,
            seq: [0; 5],
            fifo: VecDeque::new(),
            fifo_overflow: false,
            overflow_pending: false,
            watchdog_expired: false,
            last_kick_us: 0,
            out_at: 0,
            out_width: 1,
            out_period: 0,
            out_armed: false,
            out_at_lo: 0,
            now_tick: 0,
            now_us: 0,
            ocxo_running: false,
            transactions: 0,
            cursor: 0,
        }
    }

    /// Fresh configuration (SRAM load): all registers at reset values.
    pub fn configure(&mut self, now_us: u64) {
        let hz = self.tick_hz;
        *self = FpgaModel::new(hz);
        self.configured = true;
        self.last_kick_us = now_us;
        self.now_us = now_us;
    }

    pub fn unconfigure(&mut self) {
        self.configured = false;
    }

    pub fn ctrl(&self) -> Control {
        Control::from_bits(self.control)
    }

    fn push(&mut self, kind: EventKind, tick: u64) {
        let k = kind.code() as usize;
        let mut flags = 0u8;
        if self.overflow_pending {
            flags |= EventRecord::FLAG_OVERFLOW_BEFORE;
        }
        if self.pps_recent() {
            flags |= EventRecord::FLAG_PPS_RECENT;
        }
        let rec = EventRecord { kind, type_code: k as u8, flags, seq: self.seq[k] & 0xFF_FFFF, tick, pps_count: self.pps_count };
        self.seq[k] = self.seq[k].wrapping_add(1);
        if self.fifo.len() >= FIFO_DEPTH {
            self.fifo_overflow = true;
            self.overflow_pending = true;
            return;
        }
        self.overflow_pending = false;
        self.fifo.push_back(rec.to_words());
    }

    fn pps_recent(&self) -> bool {
        self.pps_seen && self.now_us.saturating_sub(self.pps_last_us) < 1_500_000
    }

    /// Synchronised PPS edge at `tick`.
    pub fn pps_edge(&mut self, tick: u64, now_us: u64) {
        if !self.configured || !self.ocxo_running {
            return;
        }
        if self.pps_seen {
            self.pps_period = tick.saturating_sub(self.pps_tick).min(u32::MAX as u64) as u32;
        }
        self.pps_count = self.pps_count.wrapping_add(1);
        self.pps_tick = tick;
        self.pps_seen = true;
        self.pps_last_us = now_us;
        self.push(EventKind::Pps, tick);
    }

    /// Conditioned trigger input edge.
    pub fn trig_edge(&mut self, rising: bool, tick: u64) {
        if !self.configured || !self.ocxo_running {
            return;
        }
        let c = self.ctrl();
        if !c.trig_in_enable {
            return;
        }
        if rising {
            self.trig_count = self.trig_count.wrapping_add(1);
            self.push(EventKind::TrigRise, tick);
        } else if c.trig_in_both_edges {
            self.push(EventKind::TrigFall, tick);
        }
    }

    /// Output pulse start if armed and due; returns the pulse tick.
    pub fn take_output(&mut self, until_tick: u64) -> Option<u64> {
        if !self.configured || !self.out_armed || until_tick < self.out_at {
            return None;
        }
        let t = self.out_at;
        let enabled = self.ctrl().trig_out_enable;
        if enabled {
            self.push(EventKind::TrigOut, t);
        }
        if self.out_period > 0 {
            self.out_at += self.out_period as u64;
        } else {
            self.out_armed = false;
        }
        // starts while disabled are suppressed (gateware ABI-NOTES "Trigger out")
        enabled.then_some(t)
    }

    /// Clock loss: the gateware resets the whole timebase domain.
    pub fn timebase_reset(&mut self) {
        self.pps_count = 0;
        self.pps_tick = 0;
        self.pps_period = 0;
        self.trig_count = 0;
        self.seq = [0; 5];
        self.fifo.clear();
        self.cursor = 0;
        self.out_armed = false;
    }

    pub fn check_watchdog(&mut self, now_us: u64) {
        if self.configured && now_us.saturating_sub(self.last_kick_us) > 2_000_000 && !self.watchdog_expired {
            self.watchdog_expired = true;
            self.control &= !(1 | (1 << 5));
        }
    }

    pub fn status(&self) -> u32 {
        let c = self.ctrl();
        let display_valid = c.display_enable && c.display_mode == DisplayMode::Time && self.ocxo_running && self.pps_seen;
        (self.ocxo_running as u32)
            | ((self.ocxo_running as u32) << 1)
            | ((self.pps_seen as u32) << 2)
            | ((self.fifo_overflow as u32) << 3)
            | ((display_valid as u32) << 4)
            | ((self.watchdog_expired as u32) << 5)
            | ((self.pps_recent() as u32) << 6)
    }

    pub fn display_word(&self) -> u16 {
        let c = self.ctrl();
        if !c.display_enable || !self.ocxo_running {
            return 0;
        }
        match c.display_mode {
            DisplayMode::Blank => 0,
            DisplayMode::Pattern => self.pattern as u16,
            DisplayMode::Walk => 1 << ((self.now_tick / (self.tick_hz as u64 / 8).max(1)) % 16),
            DisplayMode::Time => {
                let since = self.now_tick.saturating_sub(self.pps_tick) as u128;
                let preset = if c.pps_align { self.align_preset as u128 } else { 0 };
                let acc = preset + since * self.phase_inc as u128 + (self.phase_adj_total.max(0) as u128) * 65536;
                let w = ((acc >> 32) & 0xFFFF) as u16;
                if c.display_gray {
                    w ^ (w >> 1)
                } else {
                    w
                }
            }
        }
    }

    fn read_reg(&mut self, a: u8) -> u32 {
        match a {
            reg::ID => ID_VALUE,
            reg::ABI_VERSION => ABI_VERSION,
            reg::BUILD_ID => SIM_BUILD_ID,
            reg::STATUS => self.status(),
            reg::CONTROL => self.control,
            reg::TICK_LO => {
                self.tick_hi_latch = (self.now_tick >> 32) as u32;
                self.now_tick as u32
            }
            reg::TICK_HI => self.tick_hi_latch,
            reg::TICK_HZ => self.tick_hz,
            reg::PPS_COUNT => self.pps_count,
            reg::PPS_TICK_LO => {
                self.pps_hi_latch = (self.pps_tick >> 32) as u32;
                self.pps_tick as u32
            }
            reg::PPS_TICK_HI => self.pps_hi_latch,
            reg::PPS_PERIOD => self.pps_period,
            reg::TRIG_COUNT => self.trig_count,
            reg::PATTERN => self.pattern,
            reg::PHASE_INC => self.phase_inc,
            reg::DISPLAY_WORD => self.display_word() as u32,
            reg::ALIGN_PRESET => self.align_preset,
            reg::TRIG_OUT_AT_LO => self.out_at as u32,
            reg::TRIG_OUT_AT_HI => (self.out_at >> 32) as u32,
            reg::TRIG_OUT_WIDTH => self.out_width,
            reg::TRIG_OUT_PERIOD => self.out_period,
            reg::FIFO_LEVEL => self.fifo.len() as u32,
            reg::SCRATCH => self.scratch,
            _ => 0,
        }
    }

    fn write_reg(&mut self, a: u8, v: u32) {
        match a {
            reg::CONTROL => {
                if v & Control::CLEAR_OVERFLOW != 0 {
                    self.fifo_overflow = false;
                }
                if v & (1 << 5) == 0 {
                    self.out_armed = false; // clearing trig_out_enable disarms
                }
                self.control = v & 0x17F;
            }
            reg::PATTERN => self.pattern = v & 0xFFFF,
            reg::PHASE_INC => self.phase_inc = v,
            reg::ALIGN_PRESET => self.align_preset = v,
            reg::PHASE_ADJ => self.phase_adj_total += v as i32 as i64,
            reg::TRIG_OUT_AT_LO => self.out_at_lo = v,
            reg::TRIG_OUT_AT_HI => {
                self.out_at = (v as u64) << 32 | self.out_at_lo as u64;
                // The tick-domain disable rule overrides an arm toggle while
                // output is disabled (timebase.v). Enabling later cannot revive it.
                self.out_armed = self.ctrl().trig_out_enable;
            }
            reg::TRIG_OUT_WIDTH => self.out_width = v.max(1),
            reg::TRIG_OUT_PERIOD => self.out_period = v,
            reg::SCRATCH => self.scratch = v,
            reg::WATCHDOG => {
                self.last_kick_us = self.now_us;
                self.watchdog_expired = false;
            }
            _ => {}
        }
    }

    /// One CS-framed SPI transaction (ABI byte framing).
    pub fn spi(&mut self, buf: &mut [u8]) {
        self.transactions += 1;
        if !self.configured || buf.is_empty() {
            buf.fill(0xFF);
            return;
        }
        let cmd = buf[0];
        let a = cmd & 0x7F;
        if cmd & READ != 0 {
            buf[0] = 0;
            if buf.len() > 1 {
                buf[1] = 0;
            }
            let mut i = 2;
            while i + 4 <= buf.len() {
                let v = if a == reg::FIFO_DATA { self.pop_word() } else { self.read_reg(a) };
                buf[i..i + 4].copy_from_slice(&v.to_be_bytes());
                i += 4;
            }
        } else if buf.len() >= 5 {
            let v = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]);
            self.write_reg(a, v);
        }
    }

    fn pop_word(&mut self) -> u32 {
        // the FIFO pops one word per 4 bytes clocked
        let Some(front) = self.fifo.front() else { return 0 };
        let w = front[self.cursor];
        self.cursor += 1;
        if self.cursor == 4 {
            self.cursor = 0;
            self.fifo.pop_front();
        }
        w
    }
}
