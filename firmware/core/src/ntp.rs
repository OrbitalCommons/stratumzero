//! NTPv4 (RFC 5905) packet codec and stateless server response logic.
//!
//! Stratum 1 with refid "GPS" while the time model is locked (or in short
//! holdover within the dispersion budget); otherwise LI=3 (alarm) and stratum
//! 16 so clients will not select this server. Only client-mode (3) requests are
//! answered; control/private modes (6/7) are ignored (no amplification).

use serde::Serialize;

pub const PACKET_LEN: usize = 48;
pub const MODE_CLIENT: u8 = 3;
pub const MODE_SERVER: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    pub li: u8,
    pub version: u8,
    pub mode: u8,
    pub stratum: u8,
    pub poll: i8,
    pub precision: i8,
    pub root_delay: u32,
    pub root_dispersion: u32,
    pub ref_id: [u8; 4],
    pub ref_ts: u64,
    pub origin_ts: u64,
    pub receive_ts: u64,
    pub transmit_ts: u64,
}

impl Packet {
    pub fn decode(b: &[u8]) -> Option<Packet> {
        if b.len() < PACKET_LEN {
            return None;
        }
        let u32be = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let u64be = |o: usize| (u32be(o) as u64) << 32 | u32be(o + 4) as u64;
        Some(Packet {
            li: b[0] >> 6,
            version: (b[0] >> 3) & 7,
            mode: b[0] & 7,
            stratum: b[1],
            poll: b[2] as i8,
            precision: b[3] as i8,
            root_delay: u32be(4),
            root_dispersion: u32be(8),
            ref_id: [b[12], b[13], b[14], b[15]],
            ref_ts: u64be(16),
            origin_ts: u64be(24),
            receive_ts: u64be(32),
            transmit_ts: u64be(40),
        })
    }

    pub fn encode(&self) -> [u8; PACKET_LEN] {
        let mut b = [0u8; PACKET_LEN];
        b[0] = (self.li << 6) | ((self.version & 7) << 3) | (self.mode & 7);
        b[1] = self.stratum;
        b[2] = self.poll as u8;
        b[3] = self.precision as u8;
        b[4..8].copy_from_slice(&self.root_delay.to_be_bytes());
        b[8..12].copy_from_slice(&self.root_dispersion.to_be_bytes());
        b[12..16].copy_from_slice(&self.ref_id);
        b[16..24].copy_from_slice(&self.ref_ts.to_be_bytes());
        b[24..32].copy_from_slice(&self.origin_ts.to_be_bytes());
        b[32..40].copy_from_slice(&self.receive_ts.to_be_bytes());
        b[40..48].copy_from_slice(&self.transmit_ts.to_be_bytes());
        b
    }
}

/// Seconds -> NTP short format (16.16), saturating.
pub fn short_format(seconds: f64) -> u32 {
    let v = seconds * 65536.0;
    if v <= 0.0 {
        0
    } else if v >= u32::MAX as f64 {
        u32::MAX
    } else {
        libm::ceil(v) as u32
    }
}

/// Clock state the server reports.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ServerClock {
    pub synchronized: bool,
    /// 0/1/2 from the receiver's leap announcement.
    pub leap_indicator: u8,
    /// Estimated error bound of our UTC (s): model uncertainty + host mapping.
    pub dispersion_s: f64,
    /// log2 seconds of the clock read resolution.
    pub precision: i8,
    /// Last time the reference (PPS) updated the clock, NTP format.
    pub ref_ts: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Short,
    NotClient,
    BadVersion,
}

/// Build the server reply. `rx_ts`/`tx_ts` are NTP timestamps of request
/// arrival and reply transmission (tx should be taken as late as possible).
pub fn respond(req_bytes: &[u8], clock: &ServerClock, rx_ts: u64, tx_ts: u64) -> Result<[u8; PACKET_LEN], Reject> {
    let req = Packet::decode(req_bytes).ok_or(Reject::Short)?;
    if req.mode != MODE_CLIENT {
        return Err(Reject::NotClient);
    }
    if !(1..=4).contains(&req.version) {
        return Err(Reject::BadVersion);
    }
    let (li, stratum, ref_id) = if clock.synchronized { (clock.leap_indicator & 3, 1, *b"GPS\0") } else { (3, 16, *b"INIT") };
    let resp = Packet {
        li,
        version: req.version,
        mode: MODE_SERVER,
        stratum,
        poll: req.poll.clamp(4, 17),
        precision: clock.precision,
        root_delay: 0,
        root_dispersion: short_format(clock.dispersion_s),
        ref_id,
        ref_ts: if clock.synchronized { clock.ref_ts } else { 0 },
        origin_ts: req.transmit_ts,
        receive_ts: rx_ts,
        transmit_ts: tx_ts,
    };
    Ok(resp.encode())
}

/// A client request (used by tests and the smoke-test tooling).
pub fn client_request(transmit_ts: u64) -> [u8; PACKET_LEN] {
    Packet { version: 4, mode: MODE_CLIENT, poll: 6, transmit_ts, ..Default::default() }.encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(sync: bool) -> ServerClock {
        ServerClock { synchronized: sync, leap_indicator: 0, dispersion_s: 20e-6, precision: -20, ref_ts: 0xE000_0000_0000_0000 }
    }

    #[test]
    fn reply_fields_when_locked() {
        let req = client_request(0x1122_3344_5566_7788);
        let r = respond(&req, &clock(true), 10, 11).unwrap();
        let p = Packet::decode(&r).unwrap();
        assert_eq!((p.li, p.version, p.mode, p.stratum), (0, 4, 4, 1));
        assert_eq!(&p.ref_id, b"GPS\0");
        assert_eq!(p.origin_ts, 0x1122_3344_5566_7788);
        assert_eq!((p.receive_ts, p.transmit_ts), (10, 11));
        assert_eq!(p.root_dispersion, 2); // 20 µs = 1.31 -> ceil 2
        assert_eq!(p.precision, -20);
    }

    #[test]
    fn unsynchronized_is_alarm_stratum16() {
        let r = respond(&client_request(1), &clock(false), 10, 11).unwrap();
        let p = Packet::decode(&r).unwrap();
        assert_eq!((p.li, p.stratum), (3, 16));
        assert_eq!(p.ref_ts, 0);
    }

    #[test]
    fn leap_indicator_passed_through() {
        let mut c = clock(true);
        c.leap_indicator = 1;
        let p = Packet::decode(&respond(&client_request(1), &c, 1, 2).unwrap()).unwrap();
        assert_eq!(p.li, 1);
    }

    #[test]
    fn rejects_non_client_and_short() {
        let mut req = client_request(1);
        req[0] = (4 << 3) | 6; // control mode
        assert_eq!(respond(&req, &clock(true), 1, 2), Err(Reject::NotClient));
        assert_eq!(respond(&req[..20], &clock(true), 1, 2), Err(Reject::Short));
        let mut v0 = client_request(1);
        v0[0] = 3; // version 0
        assert_eq!(respond(&v0, &clock(true), 1, 2), Err(Reject::BadVersion));
    }

    #[test]
    fn short_format_saturates() {
        assert_eq!(short_format(1.0), 65536);
        assert_eq!(short_format(-1.0), 0);
        assert_eq!(short_format(1e9), u32::MAX);
    }
}
