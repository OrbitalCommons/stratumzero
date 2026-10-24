//! u-blox UBX protocol: framing, streaming parser (UBX + NMEA interleaved),
//! encoders and decoders for the messages the calibrator uses.
//!
//! Frame: `B5 62 class id len_le16 payload ck_a ck_b`; the Fletcher checksum
//! covers class..payload. Length/checksum bounds are enforced before any
//! payload field is decoded (timing-and-displays.md).

use alloc::string::String;
use alloc::vec::Vec;
use serde::Serialize;

pub const SYNC1: u8 = 0xB5;
pub const SYNC2: u8 = 0x62;

/// Largest payload accepted by the parser. MON-VER with many extensions is the
/// largest message we expect (~40 + 30*n bytes); NAV-SAT could exceed it but is
/// never enabled.
pub const MAX_PAYLOAD: usize = 1024;
/// Payload buffers kept for reuse: one 4 KB UART poll completes at most a handful of the
/// frames we enable (NAV-PVT, NAV-TIMEGPS, TIM-TP, TIM-TM2, ...).
pub const SPARE_BUFS: usize = 8;
const MAX_NMEA: usize = 96;

pub mod class {
    pub const NAV: u8 = 0x01;
    pub const ACK: u8 = 0x05;
    pub const CFG: u8 = 0x06;
    pub const MON: u8 = 0x0A;
    pub const TIM: u8 = 0x0D;
}

pub mod id {
    pub const NAV_PVT: u8 = 0x07;
    pub const NAV_TIMEGPS: u8 = 0x20;
    pub const NAV_TIMEUTC: u8 = 0x21;
    pub const NAV_TIMELS: u8 = 0x26;
    pub const ACK_NAK: u8 = 0x00;
    pub const ACK_ACK: u8 = 0x01;
    pub const CFG_VALSET: u8 = 0x8A;
    pub const CFG_VALGET: u8 = 0x8B;
    pub const MON_VER: u8 = 0x04;
    pub const TIM_TP: u8 = 0x01;
    pub const TIM_TM2: u8 = 0x03;
}

/// 8-bit Fletcher checksum over `data` (class, id, length, payload).
pub fn checksum(data: &[u8]) -> (u8, u8) {
    let (mut a, mut b) = (0u8, 0u8);
    for &x in data {
        a = a.wrapping_add(x);
        b = b.wrapping_add(a);
    }
    (a, b)
}

/// Encode a complete UBX frame.
pub fn encode(class: u8, id: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(payload.len() + 8);
    v.push(SYNC1);
    v.push(SYNC2);
    v.push(class);
    v.push(id);
    v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    v.extend_from_slice(payload);
    let (a, b) = checksum(&v[2..]);
    v.push(a);
    v.push(b);
    v
}

/// A checksum-verified UBX frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub class: u8,
    pub id: u8,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn is(&self, class: u8, id: u8) -> bool {
        self.class == class && self.id == id
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        encode(self.class, self.id, &self.payload)
    }
}

/// Output of the streaming parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Packet {
    Ubx(Frame),
    /// A complete NMEA sentence (without CR/LF), checksum not yet verified.
    Nmea(String),
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ParserStats {
    pub ubx_frames: u32,
    pub nmea_sentences: u32,
    pub checksum_errors: u32,
    pub oversize: u32,
    pub discarded_bytes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Sync2,
    Header { got: u8 },
    Payload,
    CkA,
    CkB,
    Nmea,
}

/// Byte-at-a-time parser that resynchronises after garbage, oversize lengths
/// and checksum failures. NMEA sentences interleaved with UBX are returned
/// separately so they can serve as a minimal fallback.
#[derive(Clone, Debug)]
pub struct Parser {
    state: State,
    hdr: [u8; 4],
    len: usize,
    buf: Vec<u8>,
    /// A payload buffer handed back with [`Parser::recycle`]. Frames swap buffers instead
    /// of `mem::take`, so steady-state framing allocates nothing (it used to regrow from
    /// empty, ~5 reallocations per NAV-PVT, several frames per second).
    spare: Vec<Vec<u8>>,
    /// Recycled NMEA sentence buffer.
    spare_nmea: Option<String>,
    ck_a: u8,
    nmea: String,
    pub stats: ParserStats,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub fn new() -> Self {
        Parser {
            state: State::Idle,
            hdr: [0; 4],
            len: 0,
            buf: Vec::new(),
            spare: Vec::new(),
            spare_nmea: None,
            ck_a: 0,
            nmea: String::new(),
            stats: ParserStats::default(),
        }
    }

    pub fn reset(&mut self) {
        self.state = State::Idle;
        self.buf.clear();
        self.nmea.clear();
    }

    /// Give a consumed frame's payload buffer back for reuse. Up to [`SPARE_BUFS`] are kept,
    /// enough for every frame one UART poll can complete, so a batch never allocates.
    pub fn recycle(&mut self, f: Frame) {
        if self.spare.len() < SPARE_BUFS {
            if self.spare.capacity() < SPARE_BUFS {
                self.spare.reserve_exact(SPARE_BUFS - self.spare.len());
            }
            let mut v = f.payload;
            v.clear();
            self.spare.push(v);
        }
    }

    /// Give a consumed NMEA sentence's buffer back for reuse.
    pub fn recycle_nmea(&mut self, mut s: String) {
        if self.spare_nmea.is_none() {
            s.clear();
            self.spare_nmea = Some(s);
        }
    }

    /// Feed a slice, collecting all completed packets.
    pub fn push_slice(&mut self, data: &[u8], out: &mut Vec<Packet>) {
        for &b in data {
            if let Some(p) = self.push(b) {
                out.push(p);
            }
        }
    }

    pub fn push(&mut self, b: u8) -> Option<Packet> {
        match self.state {
            State::Idle => {
                if b == SYNC1 {
                    self.state = State::Sync2;
                } else if b == b'$' {
                    self.nmea.clear();
                    self.nmea.push('$');
                    self.state = State::Nmea;
                } else {
                    self.stats.discarded_bytes += 1;
                }
                None
            }
            State::Sync2 => {
                if b == SYNC2 {
                    self.state = State::Header { got: 0 };
                } else if b == SYNC1 {
                    self.stats.discarded_bytes += 1;
                } else {
                    self.stats.discarded_bytes += 2;
                    self.state = State::Idle;
                }
                None
            }
            State::Header { got } => {
                self.hdr[got as usize] = b;
                if got == 3 {
                    self.len = u16::from_le_bytes([self.hdr[2], self.hdr[3]]) as usize;
                    if self.len > MAX_PAYLOAD {
                        self.stats.oversize += 1;
                        self.state = State::Idle;
                        return None;
                    }
                    self.buf.clear();
                    self.buf.reserve(self.len);
                    self.state = if self.len == 0 { State::CkA } else { State::Payload };
                } else {
                    self.state = State::Header { got: got + 1 };
                }
                None
            }
            State::Payload => {
                self.buf.push(b);
                if self.buf.len() == self.len {
                    self.state = State::CkA;
                }
                None
            }
            State::CkA => {
                self.ck_a = b;
                self.state = State::CkB;
                None
            }
            State::CkB => {
                self.state = State::Idle;
                let (mut a, mut c) = checksum(&self.hdr);
                for &x in &self.buf {
                    a = a.wrapping_add(x);
                    c = c.wrapping_add(a);
                }
                if a == self.ck_a && c == b {
                    self.stats.ubx_frames += 1;
                    Some(Packet::Ubx(Frame {
                        class: self.hdr[0],
                        id: self.hdr[1],
                        payload: core::mem::replace(&mut self.buf, self.spare.pop().unwrap_or_default()),
                    }))
                } else {
                    self.stats.checksum_errors += 1;
                    None
                }
            }
            State::Nmea => {
                if b == b'\n' || b == b'\r' {
                    self.state = State::Idle;
                    if self.nmea.len() > 6 {
                        self.stats.nmea_sentences += 1;
                        return Some(Packet::Nmea(core::mem::replace(&mut self.nmea, self.spare_nmea.take().unwrap_or_default())));
                    }
                    None
                } else if b == SYNC1 || !(0x20..0x7f).contains(&b) || self.nmea.len() >= MAX_NMEA {
                    // Binary data inside a sentence: abandon it, maybe a UBX frame starts.
                    self.stats.discarded_bytes += self.nmea.len() as u32;
                    self.nmea.clear();
                    self.state = if b == SYNC1 { State::Sync2 } else { State::Idle };
                    None
                } else {
                    self.nmea.push(b as char);
                    None
                }
            }
        }
    }
}

// ---------------------------------------------------------------- field access

#[inline]
fn u16le(p: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([p[o], p[o + 1]])
}
#[inline]
fn u32le(p: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([p[o], p[o + 1], p[o + 2], p[o + 3]])
}
#[inline]
fn i32le(p: &[u8], o: usize) -> i32 {
    u32le(p, o) as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    WrongMessage,
    BadLength { expected: usize, got: usize },
}

fn check(f: &Frame, class: u8, id: u8, len: usize) -> Result<(), DecodeError> {
    if !f.is(class, id) {
        return Err(DecodeError::WrongMessage);
    }
    if f.payload.len() != len {
        return Err(DecodeError::BadLength { expected: len, got: f.payload.len() });
    }
    Ok(())
}

// ---------------------------------------------------------------- NAV-PVT

/// UBX-NAV-PVT (0x01 0x07), 92 bytes. Raw fields preserved.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct NavPvt {
    pub itow_ms: u32,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: u8,
    /// bit0 validDate, bit1 validTime, bit2 fullyResolved, bit3 validMag
    pub valid: u8,
    pub t_acc_ns: u32,
    pub nano: i32,
    /// 0 none, 1 DR, 2 2D, 3 3D, 4 GNSS+DR, 5 time only
    pub fix_type: u8,
    /// bit0 gnssFixOK
    pub flags: u8,
    /// bit5 confirmedAvai, bit6 confirmedDate, bit7 confirmedTime
    pub flags2: u8,
    pub num_sv: u8,
    pub lon_e7: i32,
    pub lat_e7: i32,
    pub height_mm: i32,
    pub hmsl_mm: i32,
    pub h_acc_mm: u32,
    pub v_acc_mm: u32,
    pub p_dop_e2: u16,
}

impl NavPvt {
    pub const LEN: usize = 92;
    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        check(f, class::NAV, id::NAV_PVT, Self::LEN)?;
        let p = &f.payload;
        Ok(NavPvt {
            itow_ms: u32le(p, 0),
            year: u16le(p, 4),
            month: p[6],
            day: p[7],
            hour: p[8],
            min: p[9],
            sec: p[10],
            valid: p[11],
            t_acc_ns: u32le(p, 12),
            nano: i32le(p, 16),
            fix_type: p[20],
            flags: p[21],
            flags2: p[22],
            num_sv: p[23],
            lon_e7: i32le(p, 24),
            lat_e7: i32le(p, 28),
            height_mm: i32le(p, 32),
            hmsl_mm: i32le(p, 36),
            h_acc_mm: u32le(p, 40),
            v_acc_mm: u32le(p, 44),
            p_dop_e2: u16le(p, 76),
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = [0u8; Self::LEN];
        p[0..4].copy_from_slice(&self.itow_ms.to_le_bytes());
        p[4..6].copy_from_slice(&self.year.to_le_bytes());
        p[6] = self.month;
        p[7] = self.day;
        p[8] = self.hour;
        p[9] = self.min;
        p[10] = self.sec;
        p[11] = self.valid;
        p[12..16].copy_from_slice(&self.t_acc_ns.to_le_bytes());
        p[16..20].copy_from_slice(&self.nano.to_le_bytes());
        p[20] = self.fix_type;
        p[21] = self.flags;
        p[22] = self.flags2;
        p[23] = self.num_sv;
        p[24..28].copy_from_slice(&self.lon_e7.to_le_bytes());
        p[28..32].copy_from_slice(&self.lat_e7.to_le_bytes());
        p[32..36].copy_from_slice(&self.height_mm.to_le_bytes());
        p[36..40].copy_from_slice(&self.hmsl_mm.to_le_bytes());
        p[40..44].copy_from_slice(&self.h_acc_mm.to_le_bytes());
        p[44..48].copy_from_slice(&self.v_acc_mm.to_le_bytes());
        p[76..78].copy_from_slice(&self.p_dop_e2.to_le_bytes());
        encode(class::NAV, id::NAV_PVT, &p)
    }
    pub fn gnss_fix_ok(&self) -> bool {
        self.flags & 1 != 0
    }
    pub fn date_time_valid(&self) -> bool {
        self.valid & 0b11 == 0b11
    }
    pub fn fully_resolved(&self) -> bool {
        self.valid & 0b100 != 0
    }
}

// ---------------------------------------------------------------- TIM-TM2

/// UBX-TIM-TM2 (0x0D 0x03), 28 bytes. See timing-and-displays.md table.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct TimTm2 {
    pub ch: u8,
    pub flags: u8,
    pub count: u16,
    pub wn_r: u16,
    pub wn_f: u16,
    pub tow_ms_r: u32,
    pub tow_sub_ms_r_ns: u32,
    pub tow_ms_f: u32,
    pub tow_sub_ms_f_ns: u32,
    pub acc_est_ns: u32,
}

/// Time base reported in TIM-TM2 flags bits 4:3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeBase {
    Receiver,
    Gnss,
    Utc,
    Reserved,
}

impl TimTm2 {
    pub const LEN: usize = 28;
    pub const FLAG_MODE: u8 = 1 << 0;
    pub const FLAG_RUN: u8 = 1 << 1;
    pub const FLAG_NEW_FALLING: u8 = 1 << 2;
    pub const FLAG_UTC_AVAIL: u8 = 1 << 5;
    pub const FLAG_TIME_VALID: u8 = 1 << 6;
    pub const FLAG_NEW_RISING: u8 = 1 << 7;

    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        check(f, class::TIM, id::TIM_TM2, Self::LEN)?;
        let p = &f.payload;
        Ok(TimTm2 {
            ch: p[0],
            flags: p[1],
            count: u16le(p, 2),
            wn_r: u16le(p, 4),
            wn_f: u16le(p, 6),
            tow_ms_r: u32le(p, 8),
            tow_sub_ms_r_ns: u32le(p, 12),
            tow_ms_f: u32le(p, 16),
            tow_sub_ms_f_ns: u32le(p, 20),
            acc_est_ns: u32le(p, 24),
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = [0u8; Self::LEN];
        p[0] = self.ch;
        p[1] = self.flags;
        p[2..4].copy_from_slice(&self.count.to_le_bytes());
        p[4..6].copy_from_slice(&self.wn_r.to_le_bytes());
        p[6..8].copy_from_slice(&self.wn_f.to_le_bytes());
        p[8..12].copy_from_slice(&self.tow_ms_r.to_le_bytes());
        p[12..16].copy_from_slice(&self.tow_sub_ms_r_ns.to_le_bytes());
        p[16..20].copy_from_slice(&self.tow_ms_f.to_le_bytes());
        p[20..24].copy_from_slice(&self.tow_sub_ms_f_ns.to_le_bytes());
        p[24..28].copy_from_slice(&self.acc_est_ns.to_le_bytes());
        encode(class::TIM, id::TIM_TM2, &p)
    }
    pub fn time_base(&self) -> TimeBase {
        match (self.flags >> 3) & 0b11 {
            0 => TimeBase::Receiver,
            1 => TimeBase::Gnss,
            2 => TimeBase::Utc,
            _ => TimeBase::Reserved,
        }
    }
    pub fn new_rising(&self) -> bool {
        self.flags & Self::FLAG_NEW_RISING != 0
    }
    pub fn new_falling(&self) -> bool {
        self.flags & Self::FLAG_NEW_FALLING != 0
    }
    pub fn time_valid(&self) -> bool {
        self.flags & Self::FLAG_TIME_VALID != 0
    }
    pub fn utc_available(&self) -> bool {
        self.flags & Self::FLAG_UTC_AVAIL != 0
    }
    /// Rising edge as integer ns since the GPS epoch, only when the message
    /// carries a new valid rising edge in the GNSS time base. A UTC time base
    /// is returned separately by [`Self::rising_utc_week_ns`].
    pub fn rising_gps_ns(&self) -> Option<i64> {
        if !(self.new_rising() && self.time_valid() && self.time_base() == TimeBase::Gnss) {
            return None;
        }
        Some(crate::gpstime::week_tow_to_ns(self.wn_r, self.tow_ms_r, self.tow_sub_ms_r_ns as i64))
    }
    pub fn falling_gps_ns(&self) -> Option<i64> {
        if !(self.new_falling() && self.time_valid() && self.time_base() == TimeBase::Gnss) {
            return None;
        }
        Some(crate::gpstime::week_tow_to_ns(self.wn_f, self.tow_ms_f, self.tow_sub_ms_f_ns as i64))
    }
    /// When the receiver time base is UTC, week/TOW count UTC weeks from the
    /// GPS epoch date (u-blox convention). Returned as ns since 1980-01-06 UTC.
    pub fn rising_utc_week_ns(&self) -> Option<i64> {
        if !(self.new_rising() && self.time_valid() && self.time_base() == TimeBase::Utc) {
            return None;
        }
        Some(crate::gpstime::week_tow_to_ns(self.wn_r, self.tow_ms_r, self.tow_sub_ms_r_ns as i64))
    }
}

// ---------------------------------------------------------------- TIM-TP

/// UBX-TIM-TP (0x0D 0x01), 16 bytes: describes the **next** time pulse.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct TimTp {
    pub tow_ms: u32,
    /// Sub-millisecond part in 2^-32 ms units.
    pub tow_sub_ms: u32,
    /// Quantisation error of the pulse, picoseconds (sign convention to be
    /// verified on hardware before applying).
    pub q_err_ps: i32,
    pub week: u16,
    /// bit0 timeBase (0 GNSS, 1 UTC), bit1 utc available, bits3:2 RAIM,
    /// bit4 qErrInvalid, bit5 TpNotLocked
    pub flags: u8,
    pub ref_info: u8,
}

impl TimTp {
    pub const LEN: usize = 16;
    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        check(f, class::TIM, id::TIM_TP, Self::LEN)?;
        let p = &f.payload;
        Ok(TimTp {
            tow_ms: u32le(p, 0),
            tow_sub_ms: u32le(p, 4),
            q_err_ps: i32le(p, 8),
            week: u16le(p, 12),
            flags: p[14],
            ref_info: p[15],
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = [0u8; Self::LEN];
        p[0..4].copy_from_slice(&self.tow_ms.to_le_bytes());
        p[4..8].copy_from_slice(&self.tow_sub_ms.to_le_bytes());
        p[8..12].copy_from_slice(&self.q_err_ps.to_le_bytes());
        p[12..14].copy_from_slice(&self.week.to_le_bytes());
        p[14] = self.flags;
        p[15] = self.ref_info;
        encode(class::TIM, id::TIM_TP, &p)
    }
    pub fn utc_time_base(&self) -> bool {
        self.flags & 1 != 0
    }
    pub fn q_err_valid(&self) -> bool {
        self.flags & (1 << 4) == 0
    }
    pub fn tp_locked(&self) -> bool {
        self.flags & (1 << 5) == 0
    }
    /// Sub-ms fraction converted to ns (2^-32 ms -> ns), rounded.
    pub fn sub_ms_ns(&self) -> i64 {
        ((self.tow_sub_ms as u64 * 1_000_000 + (1 << 31)) >> 32) as i64
    }
    /// Pulse time in ns since the GPS epoch (GNSS time base only).
    pub fn pulse_gps_ns(&self) -> Option<i64> {
        if self.utc_time_base() {
            return None;
        }
        Some(crate::gpstime::week_tow_to_ns(self.week, self.tow_ms, self.sub_ms_ns()))
    }
}

// ---------------------------------------------------------------- NAV-TIMEUTC

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct NavTimeUtc {
    pub itow_ms: u32,
    pub t_acc_ns: u32,
    pub nano: i32,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: u8,
    /// bit0 validTOW, bit1 validWKN, bit2 validUTC, bits7:4 utcStandard
    pub valid: u8,
}

impl NavTimeUtc {
    pub const LEN: usize = 20;
    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        check(f, class::NAV, id::NAV_TIMEUTC, Self::LEN)?;
        let p = &f.payload;
        Ok(NavTimeUtc {
            itow_ms: u32le(p, 0),
            t_acc_ns: u32le(p, 4),
            nano: i32le(p, 8),
            year: u16le(p, 12),
            month: p[14],
            day: p[15],
            hour: p[16],
            min: p[17],
            sec: p[18],
            valid: p[19],
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = [0u8; Self::LEN];
        p[0..4].copy_from_slice(&self.itow_ms.to_le_bytes());
        p[4..8].copy_from_slice(&self.t_acc_ns.to_le_bytes());
        p[8..12].copy_from_slice(&self.nano.to_le_bytes());
        p[12..14].copy_from_slice(&self.year.to_le_bytes());
        p[14] = self.month;
        p[15] = self.day;
        p[16] = self.hour;
        p[17] = self.min;
        p[18] = self.sec;
        p[19] = self.valid;
        encode(class::NAV, id::NAV_TIMEUTC, &p)
    }
    pub fn utc_valid(&self) -> bool {
        self.valid & 0b100 != 0
    }
}

// ---------------------------------------------------------------- NAV-TIMEGPS

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct NavTimeGps {
    pub itow_ms: u32,
    pub ftow_ns: i32,
    pub week: i16,
    pub leap_s: i8,
    /// bit0 towValid, bit1 weekValid, bit2 leapSValid
    pub valid: u8,
    pub t_acc_ns: u32,
}

impl NavTimeGps {
    pub const LEN: usize = 16;
    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        check(f, class::NAV, id::NAV_TIMEGPS, Self::LEN)?;
        let p = &f.payload;
        Ok(NavTimeGps {
            itow_ms: u32le(p, 0),
            ftow_ns: i32le(p, 4),
            week: u16le(p, 8) as i16,
            leap_s: p[10] as i8,
            valid: p[11],
            t_acc_ns: u32le(p, 12),
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = [0u8; Self::LEN];
        p[0..4].copy_from_slice(&self.itow_ms.to_le_bytes());
        p[4..8].copy_from_slice(&self.ftow_ns.to_le_bytes());
        p[8..10].copy_from_slice(&self.week.to_le_bytes());
        p[10] = self.leap_s as u8;
        p[11] = self.valid;
        p[12..16].copy_from_slice(&self.t_acc_ns.to_le_bytes());
        encode(class::NAV, id::NAV_TIMEGPS, &p)
    }
    pub fn tow_valid(&self) -> bool {
        self.valid & 1 != 0
    }
    pub fn week_valid(&self) -> bool {
        self.valid & 2 != 0
    }
    pub fn leap_valid(&self) -> bool {
        self.valid & 4 != 0
    }
}

// ---------------------------------------------------------------- NAV-TIMELS

/// UBX-NAV-TIMELS (0x01 0x26), 24 bytes: leap second state and announcement.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct NavTimeLs {
    pub itow_ms: u32,
    pub curr_ls: i8,
    pub src_of_curr_ls: u8,
    /// -1, 0 or +1 at the next event.
    pub ls_change: i8,
    pub src_of_ls_change: u8,
    /// Seconds until the event (negative after it).
    pub time_to_ls_event_s: i32,
    /// bit0 validCurrLs, bit1 validTimeToLsEvent
    pub valid: u8,
}

impl NavTimeLs {
    pub const LEN: usize = 24;
    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        check(f, class::NAV, id::NAV_TIMELS, Self::LEN)?;
        let p = &f.payload;
        Ok(NavTimeLs {
            itow_ms: u32le(p, 0),
            src_of_curr_ls: p[8],
            curr_ls: p[9] as i8,
            src_of_ls_change: p[10],
            ls_change: p[11] as i8,
            time_to_ls_event_s: i32le(p, 12),
            valid: p[23],
        })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = [0u8; Self::LEN];
        p[0..4].copy_from_slice(&self.itow_ms.to_le_bytes());
        p[4] = 0; // version
        p[8] = self.src_of_curr_ls;
        p[9] = self.curr_ls as u8;
        p[10] = self.src_of_ls_change;
        p[11] = self.ls_change as u8;
        p[12..16].copy_from_slice(&self.time_to_ls_event_s.to_le_bytes());
        p[23] = self.valid;
        encode(class::NAV, id::NAV_TIMELS, &p)
    }
    pub fn curr_ls_valid(&self) -> bool {
        self.valid & 1 != 0
    }
    pub fn event_valid(&self) -> bool {
        self.valid & 2 != 0
    }
}

/// Poll request (empty payload) for any message.
pub fn poll(class: u8, id: u8) -> Vec<u8> {
    encode(class, id, &[])
}

// ---------------------------------------------------------------- ACK / MON-VER

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ack {
    Ack { class: u8, id: u8 },
    Nak { class: u8, id: u8 },
}

impl Ack {
    pub fn decode(f: &Frame) -> Option<Self> {
        if f.class != class::ACK || f.payload.len() != 2 {
            return None;
        }
        match f.id {
            id::ACK_ACK => Some(Ack::Ack { class: f.payload[0], id: f.payload[1] }),
            id::ACK_NAK => Some(Ack::Nak { class: f.payload[0], id: f.payload[1] }),
            _ => None,
        }
    }
    pub fn encode(&self) -> Vec<u8> {
        match *self {
            Ack::Ack { class: c, id: i } => encode(class::ACK, id::ACK_ACK, &[c, i]),
            Ack::Nak { class: c, id: i } => encode(class::ACK, id::ACK_NAK, &[c, i]),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct MonVer {
    pub sw_version: String,
    pub hw_version: String,
    pub extensions: Vec<String>,
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b[..end].iter().map(|&c| if (0x20..0x7f).contains(&c) { c as char } else { '?' }).collect()
}

impl MonVer {
    pub fn decode(f: &Frame) -> Result<Self, DecodeError> {
        if !f.is(class::MON, id::MON_VER) {
            return Err(DecodeError::WrongMessage);
        }
        let p = &f.payload;
        if p.len() < 40 || !(p.len() - 40).is_multiple_of(30) {
            return Err(DecodeError::BadLength { expected: 40, got: p.len() });
        }
        let extensions = p[40..].chunks(30).map(cstr).collect();
        Ok(MonVer { sw_version: cstr(&p[0..30]), hw_version: cstr(&p[30..40]), extensions })
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut p = Vec::new();
        let mut field = |s: &str, n: usize| {
            let mut b = [0u8; 30];
            let l = s.len().min(n - 1);
            b[..l].copy_from_slice(&s.as_bytes()[..l]);
            p.extend_from_slice(&b[..n]);
        };
        field(&self.sw_version, 30);
        field(&self.hw_version, 10);
        for e in &self.extensions {
            field(e, 30);
        }
        encode(class::MON, id::MON_VER, &p)
    }
    /// e.g. "PROTVER=34.10" -> Some("34.10")
    pub fn protver(&self) -> Option<&str> {
        self.extensions.iter().find_map(|e| e.strip_prefix("PROTVER="))
    }
}

// ---------------------------------------------------------------- CFG-VAL*

/// Configuration layers (bitmask for VALSET, single value for VALGET).
pub mod layer {
    pub const RAM: u8 = 0x01;
    pub const BBR: u8 = 0x02;
    pub const FLASH: u8 = 0x04;
}

/// Size in bytes of a configuration value, from key bits 30..28.
pub fn key_size(key: u32) -> usize {
    match (key >> 28) & 0x7 {
        1 | 2 => 1,
        3 => 2,
        4 => 4,
        5 => 8,
        _ => 0,
    }
}

/// Build UBX-CFG-VALSET (version 0, given layers) for `(key, value)` items.
pub fn cfg_valset(layers: u8, items: &[(u32, u64)]) -> Vec<u8> {
    let mut p = Vec::with_capacity(4 + items.len() * 12);
    p.extend_from_slice(&[0x00, layers, 0x00, 0x00]);
    for &(k, v) in items {
        p.extend_from_slice(&k.to_le_bytes());
        p.extend_from_slice(&v.to_le_bytes()[..key_size(k)]);
    }
    encode(class::CFG, id::CFG_VALSET, &p)
}

/// Build UBX-CFG-VALGET request for `keys` from `layer` (0 = RAM).
pub fn cfg_valget(layer: u8, keys: &[u32]) -> Vec<u8> {
    let mut p = Vec::with_capacity(4 + keys.len() * 4);
    p.extend_from_slice(&[0x00, layer, 0x00, 0x00]);
    for &k in keys {
        p.extend_from_slice(&k.to_le_bytes());
    }
    encode(class::CFG, id::CFG_VALGET, &p)
}

/// Decode a CFG-VALGET response into (key, value) pairs.
pub fn decode_valget_response(f: &Frame) -> Result<Vec<(u32, u64)>, DecodeError> {
    if !f.is(class::CFG, id::CFG_VALGET) {
        return Err(DecodeError::WrongMessage);
    }
    let p = &f.payload;
    if p.len() < 4 {
        return Err(DecodeError::BadLength { expected: 4, got: p.len() });
    }
    let mut out = Vec::new();
    let mut i = 4;
    while i + 4 <= p.len() {
        let k = u32le(p, i);
        let n = key_size(k);
        if n == 0 || i + 4 + n > p.len() {
            return Err(DecodeError::BadLength { expected: i + 4 + n, got: p.len() });
        }
        let mut v = [0u8; 8];
        v[..n].copy_from_slice(&p[i + 4..i + 4 + n]);
        out.push((k, u64::from_le_bytes(v)));
        i += 4 + n;
    }
    if i != p.len() {
        return Err(DecodeError::BadLength { expected: i, got: p.len() });
    }
    Ok(out)
}

/// Build a CFG-VALGET *response* frame (used by the receiver simulator).
pub fn cfg_valget_response(layer: u8, items: &[(u32, u64)]) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&[0x01, layer, 0x00, 0x00]);
    for &(k, v) in items {
        p.extend_from_slice(&k.to_le_bytes());
        p.extend_from_slice(&v.to_le_bytes()[..key_size(k)]);
    }
    encode(class::CFG, id::CFG_VALGET, &p)
}

/// Parse VALSET payload items (simulator / tests).
pub fn decode_valset(f: &Frame) -> Option<(u8, Vec<(u32, u64)>)> {
    if !f.is(class::CFG, id::CFG_VALSET) || f.payload.len() < 4 {
        return None;
    }
    let layers = f.payload[1];
    let mut fake = f.clone();
    fake.id = id::CFG_VALGET;
    decode_valget_response(&fake).ok().map(|v| (layers, v))
}

/// Parse VALGET request keys (simulator / tests).
pub fn decode_valget_request(f: &Frame) -> Option<(u8, Vec<u32>)> {
    if !f.is(class::CFG, id::CFG_VALGET) || f.payload.len() < 4 || !(f.payload.len() - 4).is_multiple_of(4) {
        return None;
    }
    Some((f.payload[1], f.payload[4..].chunks(4).map(|c| u32le(c, 0)).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }

    #[test]
    fn mon_ver_poll_matches_doc() {
        assert_eq!(poll(class::MON, id::MON_VER), hex("b5 62 0a 04 00 00 0e 34"));
    }

    #[test]
    fn parser_roundtrip_and_resync() {
        let pvt = NavPvt { itow_ms: 123456, year: 2026, month: 10, day: 20, hour: 1, min: 2, sec: 3, valid: 7, fix_type: 3, flags: 1, num_sv: 9, ..Default::default() };
        let mut stream = vec![0x00, 0xB5, 0x13, b'x'];
        stream.extend(pvt.encode());
        stream.extend(b"$GPRMC,1*00\r\n");
        let mut bad = TimTp::default().encode();
        let n = bad.len();
        bad[n - 1] ^= 0xFF; // corrupt checksum
        stream.extend(bad);
        stream.extend(Ack::Ack { class: 6, id: 0x8a }.encode());
        let mut p = Parser::new();
        let mut out = Vec::new();
        p.push_slice(&stream, &mut out);
        assert_eq!(out.len(), 3, "{out:?}");
        match &out[0] {
            Packet::Ubx(f) => assert_eq!(NavPvt::decode(f).unwrap(), pvt),
            _ => panic!(),
        }
        assert!(matches!(&out[1], Packet::Nmea(s) if s.starts_with("$GPRMC")));
        match &out[2] {
            Packet::Ubx(f) => assert_eq!(Ack::decode(f), Some(Ack::Ack { class: 6, id: 0x8a })),
            _ => panic!(),
        }
        assert_eq!(p.stats.checksum_errors, 1);
    }

    #[test]
    fn oversize_length_rejected_before_payload() {
        let mut p = Parser::new();
        let mut out = Vec::new();
        p.push_slice(&[0xB5, 0x62, 0x01, 0x07, 0xFF, 0xFF], &mut out);
        assert!(out.is_empty());
        assert_eq!(p.stats.oversize, 1);
        // and recovers
        p.push_slice(&Ack::Nak { class: 1, id: 2 }.encode(), &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn short_payload_rejected_by_decoder() {
        let f = Frame { class: class::TIM, id: id::TIM_TM2, payload: vec![0; 27] };
        assert_eq!(TimTm2::decode(&f), Err(DecodeError::BadLength { expected: 28, got: 27 }));
    }

    #[test]
    fn tm2_flags_follow_spec_not_old_parser() {
        // flags: new rising (bit7) + time valid (bit6) + utc avail (bit5) + GNSS timebase (bits4:3 = 01)
        let t = TimTm2 { flags: 0x80 | 0x40 | 0x20 | 0x08, count: 5, wn_r: 2400, tow_ms_r: 1000, tow_sub_ms_r_ns: 250, ..Default::default() };
        let f = match Parser::new_parse_one(&t.encode()) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        let d = TimTm2::decode(&f).unwrap();
        assert_eq!(d.time_base(), TimeBase::Gnss);
        assert!(d.utc_available());
        assert_eq!(d.rising_gps_ns(), Some(2400 * 604_800_000_000_000 + 1_000_000_000 + 250));
        // bit1 alone (the old "UTC" test) does not make it valid
        let bad = TimTm2 { flags: 0x02 | 0x80, ..t };
        assert_eq!(bad.rising_gps_ns(), None);
        // no new rising edge
        let stale = TimTm2 { flags: 0x40 | 0x08, ..t };
        assert_eq!(stale.rising_gps_ns(), None);
    }

    #[test]
    fn tim_tp_sub_ms_conversion() {
        let tp = TimTp { tow_ms: 5000, tow_sub_ms: 1 << 31, week: 2000, ..Default::default() };
        assert_eq!(tp.sub_ms_ns(), 500_000);
        assert_eq!(tp.pulse_gps_ns(), Some(2000 * 604_800_000_000_000 + 5_000_500_000));
        assert!(tp.q_err_valid());
        assert!(tp.tp_locked());
    }

    #[test]
    fn mon_ver_roundtrip() {
        let mv = MonVer { sw_version: "ROM SPG 5.10 (7b202e)".into(), hw_version: "000A0000".into(), extensions: vec!["FWVER=SPG 5.10".into(), "PROTVER=34.10".into()] };
        let f = match Parser::new_parse_one(&mv.encode()) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        let d = MonVer::decode(&f).unwrap();
        assert_eq!(d, mv);
        assert_eq!(d.protver(), Some("34.10"));
    }

    #[test]
    fn valget_roundtrip() {
        let items = [(0x40520001u32, 115200u64), (0x10730001, 1), (0x30210001, 1000)];
        let fr = cfg_valget_response(0, &items);
        let f = match Parser::new_parse_one(&fr) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        assert_eq!(decode_valget_response(&f).unwrap(), items.to_vec());
        let req = cfg_valget(0, &[0x40520001]);
        let f = match Parser::new_parse_one(&req) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        assert_eq!(decode_valget_request(&f), Some((0, vec![0x40520001])));
    }

    #[test]
    fn timels_and_timegps_roundtrip() {
        let ls = NavTimeLs { itow_ms: 1, curr_ls: 18, src_of_curr_ls: 2, ls_change: 1, src_of_ls_change: 2, time_to_ls_event_s: 3600, valid: 3 };
        let f = match Parser::new_parse_one(&ls.encode()) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        assert_eq!(NavTimeLs::decode(&f).unwrap(), ls);
        let g = NavTimeGps { itow_ms: 7, ftow_ns: -3, week: 2400, leap_s: 18, valid: 7, t_acc_ns: 20 };
        let f = match Parser::new_parse_one(&g.encode()) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        assert_eq!(NavTimeGps::decode(&f).unwrap(), g);
        let u = NavTimeUtc { itow_ms: 7, t_acc_ns: 5, nano: -10, year: 2026, month: 10, day: 20, hour: 23, min: 59, sec: 60, valid: 7 };
        let f = match Parser::new_parse_one(&u.encode()) {
            Some(Packet::Ubx(f)) => f,
            _ => panic!(),
        };
        assert_eq!(NavTimeUtc::decode(&f).unwrap(), u);
    }

    impl Parser {
        fn new_parse_one(b: &[u8]) -> Option<Packet> {
            let mut p = Parser::new();
            let mut out = Vec::new();
            p.push_slice(b, &mut out);
            out.into_iter().next()
        }
    }
}
