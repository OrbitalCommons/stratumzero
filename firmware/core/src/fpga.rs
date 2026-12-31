//! Client for the FPGA <-> ESP32 SPI register ABI v1.0 (`docs/fpga-spi-abi.md`).
//!
//! Generic over [`SpiTransport`]: one call = one CS-low transaction, full
//! duplex, mode 0, MSB first. All registers are 32-bit big-endian.

use crate::hal::BusError;
use alloc::vec;
use alloc::vec::Vec;
use serde::Serialize;

/// One chip-select framed, full-duplex transfer (in place: `buf` is sent and
/// overwritten with the received bytes).
pub trait SpiTransport {
    fn transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError>;
}

impl<T: SpiTransport + ?Sized> SpiTransport for &mut T {
    fn transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError> {
        (**self).transfer(buf)
    }
}

pub mod reg {
    pub const ID: u8 = 0x00;
    pub const ABI_VERSION: u8 = 0x01;
    pub const BUILD_ID: u8 = 0x02;
    pub const STATUS: u8 = 0x03;
    pub const CONTROL: u8 = 0x04;
    pub const TICK_LO: u8 = 0x05;
    pub const TICK_HI: u8 = 0x06;
    pub const TICK_HZ: u8 = 0x07;
    pub const PPS_COUNT: u8 = 0x08;
    pub const PPS_TICK_LO: u8 = 0x09;
    pub const PPS_TICK_HI: u8 = 0x0A;
    pub const PPS_PERIOD: u8 = 0x0B;
    pub const TRIG_COUNT: u8 = 0x0C;
    pub const PATTERN: u8 = 0x10;
    pub const PHASE_INC: u8 = 0x11;
    pub const PHASE_ADJ: u8 = 0x12;
    pub const DISPLAY_WORD: u8 = 0x13;
    pub const ALIGN_PRESET: u8 = 0x14;
    pub const TRIG_OUT_AT_LO: u8 = 0x18;
    pub const TRIG_OUT_AT_HI: u8 = 0x19;
    pub const TRIG_OUT_WIDTH: u8 = 0x1A;
    pub const TRIG_OUT_PERIOD: u8 = 0x1B;
    pub const FIFO_LEVEL: u8 = 0x20;
    pub const FIFO_DATA: u8 = 0x21;
    pub const SCRATCH: u8 = 0x30;
    pub const WATCHDOG: u8 = 0x31;
}

pub const ID_VALUE: u32 = 0x4743_414C; // "GCAL"
pub const ABI_VERSION: u32 = 0x0001_0002;
/// First ABI with CONTROL bit 8 (`display_gray`).
pub const ABI_DISPLAY_GRAY: u32 = 0x0001_0001;
/// First ABI with `ALIGN_PRESET` (0x14).
pub const ABI_ALIGN_PRESET: u32 = 0x0001_0002;
pub const ABI_MAJOR: u16 = 1;
pub const READ: u8 = 0x80;
pub const RECORD_WORDS: usize = 4;
pub const RECORD_BYTES: usize = RECORD_WORDS * 4;
/// Gateware v1 (`gateware/ABI-NOTES.md` "Capture latency"): input captures
/// (PPS, trigger-in) record the counter value 2 ticks after the pin edge; the
/// unbiased edge is at `tick - 1.5`. Trigger-out pulses start exactly at
/// `TRIG_OUT_AT` and their type-4 record carries that value. The time model
/// works in input-capture tick space (PPS anchors), so output ticks are shifted
/// by this amount when scheduling and when timestamping type-4 records.
pub const INPUT_CAPTURE_LATENCY_TICKS: f64 = 1.5;

/// Kick at least this often (ABI: every <= 500 ms; FPGA expires at 2 s).
pub const WATCHDOG_KICK_MS: u64 = 250;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Status {
    pub raw: u32,
    pub ocxo_ok: bool,
    pub pll_locked: bool,
    pub pps_seen: bool,
    pub fifo_overflow: bool,
    pub display_valid: bool,
    pub watchdog_expired: bool,
    pub pps_recent: bool,
}

impl Status {
    pub fn from_raw(raw: u32) -> Self {
        let b = |n: u32| raw & (1 << n) != 0;
        Status { raw, ocxo_ok: b(0), pll_locked: b(1), pps_seen: b(2), fifo_overflow: b(3), display_valid: b(4), watchdog_expired: b(5), pps_recent: b(6) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    #[default]
    Blank = 0,
    Time = 1,
    Pattern = 2,
    Walk = 3,
}

impl DisplayMode {
    pub fn from_bits(b: u32) -> Self {
        match b & 3 {
            1 => DisplayMode::Time,
            2 => DisplayMode::Pattern,
            3 => DisplayMode::Walk,
            _ => DisplayMode::Blank,
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "blank" | "off" => DisplayMode::Blank,
            "time" => DisplayMode::Time,
            "pattern" => DisplayMode::Pattern,
            "walk" | "walking_one" => DisplayMode::Walk,
            _ => return None,
        })
    }
}

/// CONTROL register (0x04).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Control {
    pub display_enable: bool,
    pub display_mode: DisplayMode,
    pub trig_in_enable: bool,
    pub trig_in_both_edges: bool,
    pub trig_out_enable: bool,
    pub pps_align: bool,
    /// Show the time word in reflected Gray code (CONTROL bit 8, ABI 1.1+).
    pub display_gray: bool,
}

impl Control {
    pub const CLEAR_OVERFLOW: u32 = 1 << 7;
    pub fn bits(&self) -> u32 {
        (self.display_enable as u32)
            | ((self.display_mode as u32) << 1)
            | ((self.trig_in_enable as u32) << 3)
            | ((self.trig_in_both_edges as u32) << 4)
            | ((self.trig_out_enable as u32) << 5)
            | ((self.pps_align as u32) << 6)
            | ((self.display_gray as u32) << 8)
    }
    pub fn from_bits(b: u32) -> Self {
        Control {
            display_enable: b & 1 != 0,
            display_mode: DisplayMode::from_bits(b >> 1),
            trig_in_enable: b & (1 << 3) != 0,
            trig_in_both_edges: b & (1 << 4) != 0,
            trig_out_enable: b & (1 << 5) != 0,
            pps_align: b & (1 << 6) != 0,
            display_gray: b & (1 << 8) != 0,
        }
    }
    /// The safe state: everything off (reset value).
    pub fn safe() -> Self {
        Control::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Pps,
    TrigRise,
    TrigFall,
    TrigOut,
    Unknown,
}

impl EventKind {
    pub fn from_code(c: u8) -> Self {
        match c {
            1 => EventKind::Pps,
            2 => EventKind::TrigRise,
            3 => EventKind::TrigFall,
            4 => EventKind::TrigOut,
            _ => EventKind::Unknown,
        }
    }
    pub fn code(&self) -> u8 {
        match self {
            EventKind::Pps => 1,
            EventKind::TrigRise => 2,
            EventKind::TrigFall => 3,
            EventKind::TrigOut => 4,
            EventKind::Unknown => 0,
        }
    }
}

/// One FIFO record (4 words).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct EventRecord {
    pub kind: EventKind,
    pub type_code: u8,
    pub flags: u8,
    /// 24-bit per-type sequence (wraps).
    pub seq: u32,
    pub tick: u64,
    pub pps_count: u32,
}

impl EventRecord {
    pub const FLAG_OVERFLOW_BEFORE: u8 = 1;
    pub const FLAG_PPS_RECENT: u8 = 2;

    pub fn from_words(w: [u32; 4]) -> Self {
        let type_code = (w[0] >> 28) as u8;
        EventRecord { kind: EventKind::from_code(type_code), type_code, flags: ((w[0] >> 24) & 0xF) as u8, seq: w[0] & 0x00FF_FFFF, tick: (w[2] as u64) << 32 | w[1] as u64, pps_count: w[3] }
    }
    pub fn to_words(&self) -> [u32; 4] {
        [((self.type_code as u32) << 28) | ((self.flags as u32 & 0xF) << 24) | (self.seq & 0x00FF_FFFF), self.tick as u32, (self.tick >> 32) as u32, self.pps_count]
    }
    pub fn overflow_before(&self) -> bool {
        self.flags & Self::FLAG_OVERFLOW_BEFORE != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FpgaError {
    Bus { code: i32 },
    BadId { got: u32 },
    AbiMismatch { got: u32 },
    ScratchMismatch { wrote: u32, read: u32 },
}

impl From<BusError> for FpgaError {
    fn from(e: BusError) -> Self {
        FpgaError::Bus { code: e.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FpgaInfo {
    pub id: u32,
    pub abi_version: u32,
    pub build_id: u32,
    pub tick_hz: u32,
}

/// PPS snapshot registers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PpsSnapshot {
    pub count: u32,
    pub tick: u64,
    pub period: u32,
}

pub struct Fpga<T: SpiTransport> {
    pub spi: T,
    pub transactions: u64,
}

impl<T: SpiTransport> Fpga<T> {
    pub fn new(spi: T) -> Self {
        Fpga { spi, transactions: 0 }
    }

    pub fn read(&mut self, addr: u8) -> Result<u32, BusError> {
        let mut b = [READ | (addr & 0x7F), 0, 0, 0, 0, 0];
        self.spi.transfer(&mut b)?;
        self.transactions += 1;
        Ok(u32::from_be_bytes([b[2], b[3], b[4], b[5]]))
    }

    pub fn write(&mut self, addr: u8, value: u32) -> Result<(), BusError> {
        let v = value.to_be_bytes();
        let mut b = [addr & 0x7F, v[0], v[1], v[2], v[3]];
        self.transactions += 1;
        self.spi.transfer(&mut b)
    }

    /// Coherent 64-bit read: `lo` first (latches hi), then `hi`.
    pub fn read64(&mut self, lo: u8, hi: u8) -> Result<u64, BusError> {
        let l = self.read(lo)?;
        let h = self.read(hi)?;
        Ok((h as u64) << 32 | l as u64)
    }

    pub fn tick(&mut self) -> Result<u64, BusError> {
        self.read64(reg::TICK_LO, reg::TICK_HI)
    }

    pub fn status(&mut self) -> Result<Status, BusError> {
        self.read(reg::STATUS).map(Status::from_raw)
    }

    pub fn set_control(&mut self, c: Control) -> Result<(), BusError> {
        self.write(reg::CONTROL, c.bits())
    }

    pub fn clear_overflow(&mut self, current: Control) -> Result<(), BusError> {
        self.write(reg::CONTROL, current.bits() | Control::CLEAR_OVERFLOW)
    }

    pub fn kick_watchdog(&mut self) -> Result<(), BusError> {
        self.write(reg::WATCHDOG, 1)
    }

    pub fn pps(&mut self) -> Result<PpsSnapshot, BusError> {
        let count = self.read(reg::PPS_COUNT)?;
        let tick = self.read64(reg::PPS_TICK_LO, reg::PPS_TICK_HI)?;
        let period = self.read(reg::PPS_PERIOD)?;
        Ok(PpsSnapshot { count, tick, period })
    }

    /// Steps 2-3 of the ABI bring-up: ID, major version, SCRATCH patterns.
    pub fn verify(&mut self) -> Result<FpgaInfo, FpgaError> {
        let id = self.read(reg::ID)?;
        if id != ID_VALUE {
            return Err(FpgaError::BadId { got: id });
        }
        let abi = self.read(reg::ABI_VERSION)?;
        if (abi >> 16) as u16 != ABI_MAJOR {
            return Err(FpgaError::AbiMismatch { got: abi });
        }
        for p in [0xA5A5_A5A5u32, 0x5A5A_5A5A, 0x0000_0000, 0xFFFF_FFFF, 0x1234_5678, 0x8000_0001] {
            self.write(reg::SCRATCH, p)?;
            let r = self.read(reg::SCRATCH)?;
            if r != p {
                return Err(FpgaError::ScratchMismatch { wrote: p, read: r });
            }
        }
        Ok(FpgaInfo { id, abi_version: abi, build_id: self.read(reg::BUILD_ID)?, tick_hz: self.read(reg::TICK_HZ)? })
    }

    /// Drain up to `max` records with one burst read.
    pub fn read_fifo(&mut self, max: usize) -> Result<Vec<EventRecord>, BusError> {
        let level = self.read(reg::FIFO_LEVEL)? as usize;
        let n = level.min(max);
        if n == 0 {
            return Ok(Vec::new());
        }
        let mut b = vec![0u8; 2 + n * RECORD_BYTES];
        b[0] = READ | reg::FIFO_DATA;
        self.spi.transfer(&mut b)?;
        self.transactions += 1;
        let w = |i: usize| u32::from_be_bytes([b[2 + 4 * i], b[3 + 4 * i], b[4 + 4 * i], b[5 + 4 * i]]);
        Ok((0..n).map(|r| EventRecord::from_words([w(4 * r), w(4 * r + 1), w(4 * r + 2), w(4 * r + 3)])).collect())
    }

    /// Program the output scheduler. Writing `TRIG_OUT_AT_HI` last arms it.
    pub fn schedule_output(&mut self, at_tick: u64, width_ticks: u32, period_ticks: u32) -> Result<(), BusError> {
        self.write(reg::TRIG_OUT_WIDTH, width_ticks.max(1))?;
        self.write(reg::TRIG_OUT_PERIOD, period_ticks)?;
        self.write(reg::TRIG_OUT_AT_LO, at_tick as u32)?;
        self.write(reg::TRIG_OUT_AT_HI, (at_tick >> 32) as u32)
    }
}

/// `PHASE_INC = round(2^48 / ticks_per_second)`.
pub fn phase_inc(ticks_per_second: f64) -> u32 {
    if ticks_per_second <= 0.0 {
        return 0;
    }
    let v = libm::round(281_474_976_710_656.0 / ticks_per_second);
    if v > u32::MAX as f64 { u32::MAX } else { v as u32 }
}

/// Integer variant using a measured PPS period in ticks.
pub fn phase_inc_from_period(period_ticks: u32) -> u32 {
    if period_ticks == 0 {
        return 0;
    }
    let p = period_ticks as u64;
    (((1u64 << 48) + p / 2) / p).min(u32::MAX as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records each transaction; answers reads from a register array.
    struct Mock {
        regs: [u32; 128],
        log: Vec<Vec<u8>>,
        fifo: Vec<u32>,
    }
    impl SpiTransport for Mock {
        fn transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError> {
            self.log.push(buf.to_vec());
            let a = (buf[0] & 0x7F) as usize;
            if buf[0] & READ != 0 {
                let mut i = 2;
                while i + 4 <= buf.len() {
                    let v = if a == reg::FIFO_DATA as usize { if self.fifo.is_empty() { 0 } else { self.fifo.remove(0) } } else { self.regs[a] };
                    buf[i..i + 4].copy_from_slice(&v.to_be_bytes());
                    i += 4;
                }
            } else {
                self.regs[a] = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]);
            }
            Ok(())
        }
    }

    fn mock() -> Mock {
        let mut regs = [0u32; 128];
        regs[0] = ID_VALUE;
        regs[1] = ABI_VERSION;
        regs[2] = 0xdead_beef;
        regs[7] = 80_000_000;
        Mock { regs, log: Vec::new(), fifo: Vec::new() }
    }

    #[test]
    fn wire_format_read_write() {
        let mut f = Fpga::new(mock());
        f.write(reg::PATTERN, 0x8001).unwrap();
        assert_eq!(f.spi.log[0], vec![0x10, 0x00, 0x00, 0x80, 0x01]);
        assert_eq!(f.read(reg::ID).unwrap(), ID_VALUE);
        assert_eq!(f.spi.log[1][0], 0x80);
        assert_eq!(f.spi.log[1].len(), 6, "cmd + turnaround + 4 data");
    }

    #[test]
    fn verify_checks_id_abi_scratch() {
        let mut f = Fpga::new(mock());
        let info = f.verify().unwrap();
        assert_eq!(info.tick_hz, 80_000_000);
        assert_eq!(info.build_id, 0xdead_beef);
        let mut m = mock();
        m.regs[1] = 0x0002_0000;
        assert_eq!(Fpga::new(m).verify(), Err(FpgaError::AbiMismatch { got: 0x0002_0000 }));
        let mut m = mock();
        m.regs[1] = 0x0001_0007; // minor bump is fine
        assert!(Fpga::new(m).verify().is_ok());
        let mut m = mock();
        m.regs[0] = 0;
        assert_eq!(Fpga::new(m).verify(), Err(FpgaError::BadId { got: 0 }));
    }

    #[test]
    fn fifo_burst_decodes_records() {
        let mut m = mock();
        let r1 = EventRecord { kind: EventKind::Pps, type_code: 1, flags: 2, seq: 7, tick: 0x1_0000_0005, pps_count: 7 };
        let r2 = EventRecord { kind: EventKind::TrigRise, type_code: 2, flags: 1, seq: 0xFFFFFF, tick: 42, pps_count: 7 };
        m.fifo.extend(r1.to_words());
        m.fifo.extend(r2.to_words());
        m.regs[reg::FIFO_LEVEL as usize] = 2;
        let mut f = Fpga::new(m);
        let recs = f.read_fifo(16).unwrap();
        assert_eq!(recs, vec![r1, r2]);
        assert!(recs[1].overflow_before());
        // one level read + one burst of 2 + 32 bytes
        assert_eq!(f.spi.log.last().unwrap().len(), 2 + 32);
    }

    #[test]
    fn control_bits() {
        let c = Control { display_enable: true, display_mode: DisplayMode::Time, pps_align: true, ..Default::default() };
        assert_eq!(c.bits(), 0b100_0011);
        assert_eq!(Control::from_bits(c.bits()), c);
        let all = Control { display_enable: true, display_mode: DisplayMode::Walk, trig_in_enable: true, trig_in_both_edges: true, trig_out_enable: true, pps_align: true, display_gray: true };
        assert_eq!(all.bits(), 0x17F); // bit 7 is clear_overflow (write-only), bit 8 display_gray
        assert_eq!(Control::from_bits(all.bits()), all);
    }

    #[test]
    fn schedule_writes_hi_last() {
        let mut f = Fpga::new(mock());
        f.schedule_output(0x0000_0002_0000_0010, 8, 0).unwrap();
        let addrs: Vec<u8> = f.spi.log.iter().map(|t| t[0]).collect();
        assert_eq!(addrs, vec![reg::TRIG_OUT_WIDTH, reg::TRIG_OUT_PERIOD, reg::TRIG_OUT_AT_LO, reg::TRIG_OUT_AT_HI]);
        assert_eq!(f.spi.regs[reg::TRIG_OUT_AT_HI as usize], 2);
    }

    #[test]
    fn phase_inc_values() {
        // 80 MHz: 2^48/8e7 = 3518437.2088832
        assert_eq!(phase_inc(80e6), 3_518_437);
        assert_eq!(phase_inc_from_period(80_000_000), 3_518_437);
        // 10 MHz: 28147497.67
        assert_eq!(phase_inc_from_period(10_000_000), 28_147_498);
        assert_eq!(phase_inc_from_period(0), 0);
    }
}
