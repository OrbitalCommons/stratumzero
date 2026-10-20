//! Minimal NMEA 0183 fallback: checksum validation, RMC (UTC date/time,
//! validity) and GGA (fix quality, satellites). Used only for status before
//! the receiver is switched to UBX-only output; never for precise timing.

use crate::gpstime::days_from_civil;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NmeaStatus {
    /// UTC Unix seconds from the last valid RMC.
    pub rmc_unix_s: Option<i64>,
    pub rmc_valid: bool,
    pub gga_quality: u8,
    pub gga_sats: u8,
    pub sentences: u32,
    pub bad_checksum: u32,
}

/// Verify `$...*hh` checksum, returning the body between `$` and `*`.
pub fn verify(sentence: &str) -> Option<&str> {
    let s = sentence.strip_prefix('$')?;
    let (body, ck) = s.rsplit_once('*')?;
    let want = u8::from_str_radix(ck.get(0..2)?, 16).ok()?;
    let got = body.bytes().fold(0u8, |a, b| a ^ b);
    (got == want).then_some(body)
}

fn hms(s: &str) -> Option<i64> {
    if s.len() < 6 {
        return None;
    }
    let h: i64 = s.get(0..2)?.parse().ok()?;
    let m: i64 = s.get(2..4)?.parse().ok()?;
    let sec: i64 = s.get(4..6)?.parse().ok()?;
    (h < 24 && m < 60 && sec <= 60).then_some(h * 3600 + m * 60 + sec)
}

impl NmeaStatus {
    pub fn feed(&mut self, sentence: &str) {
        let Some(body) = verify(sentence) else {
            self.bad_checksum += 1;
            return;
        };
        self.sentences += 1;
        let mut f = body.split(',');
        let Some(talker) = f.next() else { return };
        if talker.len() < 5 {
            return;
        }
        match &talker[2..] {
            "RMC" => {
                let fields: alloc::vec::Vec<&str> = f.collect();
                // time, status, lat, N, lon, E, speed, course, date
                if fields.len() < 9 {
                    return;
                }
                self.rmc_valid = fields[1] == "A";
                let date = fields[8];
                if let (Some(sod), true) = (hms(fields[0]), date.len() == 6) {
                    let d: Option<(u32, u32, i64)> = (|| Some((date.get(0..2)?.parse().ok()?, date.get(2..4)?.parse().ok()?, date.get(4..6)?.parse().ok()?)))();
                    if let Some((dd, mm, yy)) = d {
                        if (1..=12).contains(&mm) && (1..=31).contains(&dd) {
                            self.rmc_unix_s = Some(days_from_civil(2000 + yy, mm, dd) * 86_400 + sod);
                        }
                    }
                }
            }
            "GGA" => {
                let fields: alloc::vec::Vec<&str> = f.collect();
                if fields.len() >= 7 {
                    self.gga_quality = fields[5].parse().unwrap_or(0);
                    self.gga_sats = fields[6].parse().unwrap_or(0);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rmc_and_gga() {
        let mut s = NmeaStatus::default();
        s.feed("$GNRMC,123519.00,A,4807.038,N,01131.000,E,0.0,0.0,201026,,,A*7D");
        assert_eq!(s.bad_checksum, 1, "checksum deliberately wrong above");
        let body = "GNRMC,123519.00,A,4807.038,N,01131.000,E,0.0,0.0,201026,,,A";
        let ck = body.bytes().fold(0u8, |a, b| a ^ b);
        s.feed(&alloc::format!("${body}*{ck:02X}"));
        assert!(s.rmc_valid);
        assert_eq!(s.rmc_unix_s, Some(days_from_civil(2026, 10, 20) * 86_400 + 12 * 3600 + 35 * 60 + 19));
        let body = "GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,";
        let ck = body.bytes().fold(0u8, |a, b| a ^ b);
        s.feed(&alloc::format!("${body}*{ck:02X}"));
        assert_eq!((s.gga_quality, s.gga_sats), (1, 8));
    }
}
