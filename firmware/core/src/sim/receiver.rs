//! UBX-level MAX-M10S model: MON-VER, CFG-VALSET/VALGET with ACK/NAK, baud
//! changes (bytes at the wrong rate are lost), RAM-layer defaults lost on
//! power-off, per-epoch NAV-PVT / NAV-TIMEGPS / TIM-TP output, TIM-TM2 with
//! last-edge-per-epoch decimation, NMEA before configuration, NAV-TIMELS poll.

use crate::gpstime::{self, LeapState, NS_PER_S};
use crate::ubx::{self, Ack, Frame, MonVer, NavPvt, NavTimeGps, NavTimeLs, Packet, Parser, TimTm2, TimTp};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const BAUD_KEY: u32 = 0x4052_0001;
const NMEA_OUT: u32 = 0x1074_0002;
const UBX_OUT: u32 = 0x1074_0001;
const MSG_PVT: u32 = 0x2091_0007;
const MSG_TIMEGPS: u32 = 0x2091_0048;
const MSG_TP: u32 = 0x2091_017e;
const MSG_TM2: u32 = 0x2091_0179;

pub struct Receiver {
    pub baud: u32,
    cfg: BTreeMap<u32, u64>,
    parser: Parser,
    /// (baud the bytes were sent at, bytes)
    out: VecDeque<(u32, Vec<u8>)>,
    pub mute: bool,
    pub nak_key: Option<u32>,
    pub drop_baud_ack: bool,
    pub leap_s: i8,
    pub has_fix: bool,
    rise_count: u16,
    last_rise: Option<i64>,
    last_fall: Option<i64>,
    new_rise: bool,
    new_fall: bool,
    pub frames_in: u32,
    pub q_err_seed: u32,
}

impl Receiver {
    pub fn new(baud: u32) -> Self {
        let mut r = Receiver { baud, cfg: BTreeMap::new(), parser: Parser::new(), out: VecDeque::new(), mute: false, nak_key: None, drop_baud_ack: false, leap_s: 18, has_fix: false, rise_count: 0, last_rise: None, last_fall: None, new_rise: false, new_fall: false, frames_in: 0, q_err_seed: 1 };
        r.defaults();
        r.cfg.insert(BAUD_KEY, baud as u64);
        r
    }

    fn defaults(&mut self) {
        self.cfg.clear();
        self.cfg.insert(BAUD_KEY, 38_400);
        self.cfg.insert(UBX_OUT, 1);
        self.cfg.insert(NMEA_OUT, 1);
        self.cfg.insert(0x1073_0001, 1);
        // factory cable delay estimate (ns) / user delay — read, never written
        self.cfg.insert(0x3005_0001, 50);
        self.cfg.insert(0x4005_0006, 0);
    }

    /// Power cycle without backup: RAM configuration (incl. baud) lost.
    pub fn power_off(&mut self) {
        self.defaults();
        self.baud = 38_400;
        self.out.clear();
        self.parser.reset();
        self.has_fix = false;
        self.new_rise = false;
        self.new_fall = false;
    }

    pub fn get(&self, key: u32) -> Option<u64> {
        self.cfg.get(&key).copied()
    }

    fn enabled(&self, key: u32) -> bool {
        self.cfg.get(&key).copied().unwrap_or(0) != 0
    }

    fn emit(&mut self, bytes: Vec<u8>) {
        if !self.mute {
            self.out.push_back((self.baud, bytes));
        }
    }

    /// Bytes from the host at `host_baud`; garbled (dropped) on mismatch.
    pub fn uart_in(&mut self, bytes: &[u8], host_baud: u32) {
        if host_baud != self.baud {
            return;
        }
        let mut pk = Vec::new();
        self.parser.push_slice(bytes, &mut pk);
        for p in pk {
            if let Packet::Ubx(f) = p {
                self.frames_in += 1;
                self.handle(&f);
            }
        }
    }

    /// Bytes for a host listening at `host_baud`.
    pub fn uart_out(&mut self, host_baud: u32) -> Vec<u8> {
        let mut v = Vec::new();
        while let Some((b, bytes)) = self.out.pop_front() {
            if b == host_baud {
                v.extend(bytes);
            } else {
                v.extend(core::iter::repeat_n(0u8, bytes.len() / 4)); // framing garbage
            }
        }
        v
    }

    fn handle(&mut self, f: &Frame) {
        if f.is(ubx::class::MON, ubx::id::MON_VER) && f.payload.is_empty() {
            let mv = MonVer { sw_version: "ROM SPG 5.10 (7b202e)".into(), hw_version: "000A0000".into(), extensions: vec!["FWVER=SPG 5.10".into(), "PROTVER=34.10".into(), "MOD=MAX-M10S".into(), "SIMULATED".into()] };
            self.emit(mv.encode());
        } else if let Some((_layers, items)) = ubx::decode_valset(f) {
            if items.iter().any(|(k, _)| Some(*k) == self.nak_key) {
                self.emit(Ack::Nak { class: 0x06, id: 0x8A }.encode());
                return;
            }
            let new_baud = items.iter().find(|(k, _)| *k == BAUD_KEY).map(|(_, v)| *v as u32);
            for (k, v) in items {
                self.cfg.insert(k, v);
            }
            if !(new_baud.is_some() && self.drop_baud_ack) {
                self.emit(Ack::Ack { class: 0x06, id: 0x8A }.encode());
            }
            if let Some(b) = new_baud {
                self.baud = b;
            }
        } else if let Some((layer, keys)) = ubx::decode_valget_request(f) {
            let mut items = Vec::new();
            for k in keys {
                match self.cfg.get(&k) {
                    Some(v) => items.push((k, *v)),
                    None if (k >> 16) == 0x2091 || (k >> 16) == 0x1005 || (k >> 16) == 0x2005 || (k >> 16) == 0x4005 => items.push((k, 0)),
                    None => {
                        self.emit(Ack::Nak { class: 0x06, id: 0x8B }.encode());
                        return;
                    }
                }
            }
            self.emit(ubx::cfg_valget_response(layer, &items));
            self.emit(Ack::Ack { class: 0x06, id: 0x8B }.encode());
        } else if f.is(ubx::class::NAV, ubx::id::NAV_TIMELS) && f.payload.is_empty() {
            let ls = NavTimeLs { itow_ms: 0, curr_ls: self.leap_s, src_of_curr_ls: 2, ls_change: 0, src_of_ls_change: 2, time_to_ls_event_s: 0, valid: 0b01 };
            self.emit(ls.encode());
        }
    }

    /// EXTINT edge (conditioned trigger) at true GPS time.
    pub fn extint_edge(&mut self, rising: bool, gps_ns: i64) {
        if rising {
            self.rise_count = self.rise_count.wrapping_add(1);
            self.last_rise = Some(gps_ns);
            self.new_rise = true;
        } else {
            self.last_fall = Some(gps_ns);
            self.new_fall = true;
        }
    }

    fn rand_qerr(&mut self) -> i32 {
        self.q_err_seed = self.q_err_seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((self.q_err_seed >> 16) % 4001) as i32 - 2000
    }

    /// Navigation epoch at the GPS second `gps_s` (just after its PPS).
    pub fn epoch(&mut self, gps_s: i64) {
        let gps_ns = gps_s * NS_PER_S;
        let (wn, tow_ms, _) = gpstime::ns_to_week_tow(gps_ns);
        let leap = LeapState { current: Some(self.leap_s), pending: None };
        let utc = leap.gps_to_utc(gps_ns).unwrap();
        let c = gpstime::civil(utc);
        if self.enabled(NMEA_OUT) {
            let hms = format!("{:02}{:02}{:02}.00", c.hour, c.min, c.sec);
            let date = format!("{:02}{:02}{:02}", c.day, c.month, c.year % 100);
            let st = if self.has_fix { "A" } else { "V" };
            for body in [format!("GNRMC,{hms},{st},4740.000,N,12220.000,W,0.0,0.0,{date},,,A"), format!("GNGGA,{hms},4740.000,N,12220.000,W,{},09,0.9,50.0,M,-20.0,M,,", if self.has_fix { 1 } else { 0 })] {
                let ck = body.bytes().fold(0u8, |a, b| a ^ b);
                self.emit(format!("${body}*{ck:02X}\r\n").into_bytes());
            }
        }
        if !self.enabled(UBX_OUT) {
            return;
        }
        if self.enabled(MSG_PVT) {
            let pvt = NavPvt {
                itow_ms: tow_ms,
                year: c.year as u16,
                month: c.month as u8,
                day: c.day as u8,
                hour: c.hour as u8,
                min: c.min as u8,
                sec: c.sec as u8,
                valid: if self.has_fix { 0x07 } else { 0x00 },
                t_acc_ns: if self.has_fix { 20 } else { 0xFFFF_FFFF },
                nano: 0,
                fix_type: if self.has_fix { 3 } else { 0 },
                flags: self.has_fix as u8,
                flags2: if self.has_fix { 0xE0 } else { 0 },
                num_sv: if self.has_fix { 9 } else { 0 },
                lon_e7: -1_223_333_333,
                lat_e7: 476_666_666,
                height_mm: 30_000,
                hmsl_mm: 50_000,
                h_acc_mm: 2_500,
                v_acc_mm: 4_000,
                p_dop_e2: 120,
            };
            self.emit(pvt.encode());
        }
        if self.enabled(MSG_TIMEGPS) {
            let g = NavTimeGps { itow_ms: tow_ms, ftow_ns: 0, week: wn as i16, leap_s: self.leap_s, valid: if self.has_fix { 0x07 } else { 0 }, t_acc_ns: 20 };
            self.emit(g.encode());
        }
        if self.enabled(MSG_TP) {
            let (wn1, tow1, _) = gpstime::ns_to_week_tow(gps_ns + NS_PER_S);
            let q = self.rand_qerr();
            let tp = TimTp { tow_ms: tow1, tow_sub_ms: 0, q_err_ps: q, week: wn1, flags: 0x02 | if self.has_fix { 0 } else { 0x20 }, ref_info: 0 };
            self.emit(tp.encode());
        }
        if self.enabled(MSG_TM2) && (self.new_rise || self.new_fall) {
            let mut t = TimTm2 { ch: 0, count: self.rise_count, acc_est_ns: 20, ..Default::default() };
            t.flags = 0x01 | 0x02 | (1 << 3) | 0x20;
            if self.has_fix {
                t.flags |= 0x40;
            }
            if self.new_rise {
                t.flags |= 0x80;
            }
            if self.new_fall {
                t.flags |= 0x04;
            }
            if let Some(r) = self.last_rise {
                let (w, ms, sub) = gpstime::ns_to_week_tow(r);
                (t.wn_r, t.tow_ms_r, t.tow_sub_ms_r_ns) = (w, ms, sub);
            }
            if let Some(f) = self.last_fall {
                let (w, ms, sub) = gpstime::ns_to_week_tow(f);
                (t.wn_f, t.tow_ms_f, t.tow_sub_ms_f_ns) = (w, ms, sub);
            }
            self.new_rise = false;
            self.new_fall = false;
            self.emit(t.encode());
        }
    }

    pub fn describe(&self) -> String {
        format!("sim MAX-M10S baud={} fix={} cfg_keys={}", self.baud, self.has_fix, self.cfg.len())
    }
}
