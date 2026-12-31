//! GPS / UTC / Unix / NTP time conversions in integer nanoseconds.
//!
//! GPS seconds are the continuous internal epoch. UTC is derived using the
//! receiver-reported leap second count (never a hard-coded constant) and an
//! optional announced leap event, so an inserted 23:59:60 is represented
//! explicitly rather than assuming every UTC minute has 60 seconds.

use alloc::format;
use alloc::string::String;
use serde::Serialize;

/// A duration in ns as a fixed-width `xxx.yy unit` string field (9 chars: 6-char number,
/// space, 2-char unit), switching ns -> us -> ms -> s so the number stays below 1000.
/// Displays don't jump around as the value changes by orders of magnitude.
pub struct FixedDur(pub f64);

impl core::fmt::Display for FixedDur {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let ns = self.0;
        if !ns.is_finite() || ns < 0.0 {
            return f.write_str("  ---.-- ns");
        }
        // pick the unit from the ROUNDED value, so 999.996 ns shows as "  1.00 us"
        let (v, unit) = [(1.0, "ns"), (1e3, "us"), (1e6, "ms"), (1e9, " s")]
            .into_iter()
            .map(|(div, u)| (ns / div, u))
            .find(|(v, _)| libm::round(v * 100.0) < 100_000.0)
            .unwrap_or((ns / 1e9, " s"));
        let v = if v >= 1000.0 { 999.99 } else { v };
        write!(f, "{v:6.2} {unit}")
    }
}

pub const NS_PER_S: i64 = 1_000_000_000;
pub const SECONDS_PER_WEEK: i64 = 604_800;
/// 1980-01-06T00:00:00Z as a Unix time.
pub const GPS_EPOCH_UNIX_S: i64 = 315_964_800;
/// Seconds from 1900-01-01 (NTP era 0) to 1970-01-01.
pub const NTP_UNIX_OFFSET_S: i64 = 2_208_988_800;

/// Week + TOW(ms) + extra ns -> ns since the GPS epoch.
pub fn week_tow_to_ns(week: u16, tow_ms: u32, extra_ns: i64) -> i64 {
    week as i64 * SECONDS_PER_WEEK * NS_PER_S + tow_ms as i64 * 1_000_000 + extra_ns
}

/// ns since GPS epoch -> (week, tow_ms, sub_ms_ns)
pub fn ns_to_week_tow(gps_ns: i64) -> (u16, u32, u32) {
    let week_ns = SECONDS_PER_WEEK * NS_PER_S;
    let week = gps_ns.div_euclid(week_ns);
    let rem = gps_ns.rem_euclid(week_ns);
    (week as u16, (rem / 1_000_000) as u32, (rem % 1_000_000) as u32)
}

/// Leap second knowledge from the receiver (NAV-TIMEGPS / NAV-TIMELS).
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct LeapState {
    /// GPS - UTC in seconds, if the receiver reported it as valid.
    pub current: Option<i8>,
    /// Announced change (+1/-1) and the GPS second at which the new count applies.
    pub pending: Option<(i8, i64)>,
}

/// A UTC instant. During an inserted leap second `unix_ns` stays within the
/// last second of the day (23:59:59.xxx) and `leap_second` is true, i.e. the
/// civil time is 23:59:60.xxx.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct UtcTime {
    pub unix_ns: i64,
    pub leap_second: bool,
}

impl LeapState {
    /// Convert GPS ns to UTC. Returns None if the leap count is unknown.
    pub fn gps_to_utc(&self, gps_ns: i64) -> Option<UtcTime> {
        let cur = self.current? as i64;
        let gps_s = gps_ns.div_euclid(NS_PER_S);
        let frac = gps_ns.rem_euclid(NS_PER_S);
        if let Some((change, event_gps_s)) = self.pending {
            if gps_s >= event_gps_s {
                let leap = cur + change as i64;
                return Some(UtcTime { unix_ns: (gps_s - leap + GPS_EPOCH_UNIX_S) * NS_PER_S + frac, leap_second: false });
            }
            if change > 0 && gps_s == event_gps_s - 1 {
                // the inserted second: 23:59:60
                let unix_s = gps_s - cur + GPS_EPOCH_UNIX_S - 1;
                return Some(UtcTime { unix_ns: unix_s * NS_PER_S + frac, leap_second: true });
            }
        }
        Some(UtcTime { unix_ns: (gps_s - cur + GPS_EPOCH_UNIX_S) * NS_PER_S + frac, leap_second: false })
    }

    /// Inverse of [`gps_to_utc`] for scheduling (a time inside an inserted
    /// leap second cannot be named in Unix time and maps to the first occurrence).
    pub fn utc_to_gps(&self, unix_ns: i64) -> Option<i64> {
        let cur = self.current? as i64;
        let mut leap = cur;
        if let Some((change, event_gps_s)) = self.pending {
            let event_unix_s = event_gps_s - (cur + change as i64) + GPS_EPOCH_UNIX_S;
            if unix_ns.div_euclid(NS_PER_S) >= event_unix_s {
                leap = cur + change as i64;
            }
        }
        Some(unix_ns - GPS_EPOCH_UNIX_S * NS_PER_S + leap * NS_PER_S)
    }

    /// NTP leap indicator: 0 none, 1 last minute of the day has 61 s, 2 has 59 s.
    /// Only announced within the UTC day that ends with the event.
    pub fn ntp_leap_indicator(&self, gps_ns: i64) -> u8 {
        let (Some(cur), Some((change, event))) = (self.current, self.pending) else { return 0 };
        let gps_s = gps_ns.div_euclid(NS_PER_S);
        // event happens at UTC midnight; announce during the preceding 24 h
        let to_event = event - gps_s;
        let _ = cur;
        if to_event > 0 && to_event <= 86_400 + 1 {
            match change {
                1 => 1,
                -1 => 2,
                _ => 0,
            }
        } else {
            0
        }
    }
}

/// Days since 1970-01-01 -> (year, month, day). Howard Hinnant's algorithm.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// (year, month, day) -> days since 1970-01-01.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Calendar fields of a UTC instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
    pub nanos: u32,
}

pub fn civil(t: UtcTime) -> Civil {
    civil_with_offset(t, 0)
}

/// Calendar fields of a UTC instant shifted by a fixed display offset in minutes
/// east of UTC (e.g. `-480` for UTC-8, `+330` for UTC+5:30).
pub fn civil_with_offset(t: UtcTime, offset_min: i16) -> Civil {
    let s = t.unix_ns.div_euclid(NS_PER_S) + offset_min as i64 * 60;
    let nanos = t.unix_ns.rem_euclid(NS_PER_S) as u32;
    let days = s.div_euclid(86_400);
    let sod = s.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    let mut sec = sod % 60;
    if t.leap_second {
        sec = 60;
    }
    Civil { year, month, day, hour: sod / 3600, min: (sod / 60) % 60, sec, nanos }
}

/// RFC 3339 with nanoseconds, e.g. `2026-10-20T12:00:00.000000000Z`.
pub fn format_rfc3339(t: UtcTime) -> String {
    let c = civil(t);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:09}Z", c.year, c.month, c.day, c.hour, c.min, c.sec, c.nanos)
}

/// Parse `YYYY-MM-DDTHH:MM:SS[.fffffffff]Z` (UTC only) to Unix ns.
pub fn parse_rfc3339(s: &str) -> Option<i64> {
    let s = s.trim();
    let s = s.strip_suffix('Z').or_else(|| s.strip_suffix("+00:00"))?;
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: core::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse::<i64>().ok() };
    let (y, mo, d, h, mi, se) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 59 {
        return None;
    }
    let mut frac_ns = 0i64;
    if b.len() > 19 {
        if b[19] != b'.' {
            return None;
        }
        let f = &s[20..];
        if f.is_empty() || f.len() > 9 || !f.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        frac_ns = f.parse::<i64>().ok()? * 10i64.pow(9 - f.len() as u32);
    }
    let days = days_from_civil(y, mo as u32, d as u32);
    Some(((days * 86_400) + h * 3600 + mi * 60 + se) * NS_PER_S + frac_ns)
}

/// Unix ns -> NTP 64-bit timestamp (era 0 / wraps in 2036 as per RFC 5905).
pub fn unix_ns_to_ntp(unix_ns: i64) -> u64 {
    let s = unix_ns.div_euclid(NS_PER_S) + NTP_UNIX_OFFSET_S;
    let ns = unix_ns.rem_euclid(NS_PER_S) as u64;
    let frac = (ns << 32) / 1_000_000_000;
    ((s as u64 & 0xFFFF_FFFF) << 32) | frac
}

/// NTP timestamp -> Unix ns assuming the era nearest to `pivot_unix_ns`.
pub fn ntp_to_unix_ns(ntp: u64, pivot_unix_ns: i64) -> i64 {
    let secs = (ntp >> 32) as i64;
    let frac_ns = (((ntp & 0xFFFF_FFFF) * 1_000_000_000) >> 32) as i64;
    let pivot_ntp_s = pivot_unix_ns.div_euclid(NS_PER_S) + NTP_UNIX_OFFSET_S;
    let era = pivot_ntp_s >> 32;
    let mut full = (era << 32) + secs;
    if full - pivot_ntp_s > (1 << 31) {
        full -= 1 << 32;
    } else if pivot_ntp_s - full > (1 << 31) {
        full += 1 << 32;
    }
    (full - NTP_UNIX_OFFSET_S) * NS_PER_S + frac_ns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_roundtrip() {
        for d in [-1000i64, 0, 3652, 19_000, 20_746, 50_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(1980, 1, 6) * 86_400, GPS_EPOCH_UNIX_S);
    }

    #[test]
    fn gps_to_utc_with_18_leap_seconds() {
        let ls = LeapState { current: Some(18), pending: None };
        // 2026-10-20T00:00:00Z
        let unix = days_from_civil(2026, 10, 20) * 86_400;
        let gps_ns = (unix - GPS_EPOCH_UNIX_S + 18) * NS_PER_S + 5;
        let u = ls.gps_to_utc(gps_ns).unwrap();
        assert_eq!(u.unix_ns, unix * NS_PER_S + 5);
        assert_eq!(format_rfc3339(u), "2026-10-20T00:00:00.000000005Z");
        assert_eq!(ls.utc_to_gps(u.unix_ns), Some(gps_ns));
        assert_eq!(LeapState::default().gps_to_utc(gps_ns), None);
    }

    #[test]
    fn inserted_leap_second_is_2359_60() {
        // Pretend a +1 leap second at the end of 2026-12-31.
        let midnight = days_from_civil(2027, 1, 1) * 86_400;
        let event_gps_s = midnight - GPS_EPOCH_UNIX_S + 19; // first GPS second with leap=19
        let ls = LeapState { current: Some(18), pending: Some((1, event_gps_s)) };
        let at = |gps_s: i64| format_rfc3339(ls.gps_to_utc(gps_s * NS_PER_S).unwrap());
        assert_eq!(at(event_gps_s - 2), "2026-12-31T23:59:59.000000000Z");
        assert_eq!(at(event_gps_s - 1), "2026-12-31T23:59:60.000000000Z");
        assert_eq!(at(event_gps_s), "2027-01-01T00:00:00.000000000Z");
        assert_eq!(ls.ntp_leap_indicator((event_gps_s - 3600) * NS_PER_S), 1);
        assert_eq!(ls.ntp_leap_indicator((event_gps_s - 200_000) * NS_PER_S), 0);
        assert_eq!(ls.ntp_leap_indicator((event_gps_s + 10) * NS_PER_S), 0);
    }

    #[test]
    fn deleted_leap_second_skips_59() {
        let midnight = days_from_civil(2027, 1, 1) * 86_400;
        let event_gps_s = midnight - GPS_EPOCH_UNIX_S + 17;
        let ls = LeapState { current: Some(18), pending: Some((-1, event_gps_s)) };
        let at = |gps_s: i64| format_rfc3339(ls.gps_to_utc(gps_s * NS_PER_S).unwrap());
        assert_eq!(at(event_gps_s - 1), "2026-12-31T23:59:58.000000000Z");
        assert_eq!(at(event_gps_s), "2027-01-01T00:00:00.000000000Z");
    }

    #[test]
    fn rfc3339_parse() {
        let t = parse_rfc3339("2026-10-20T12:34:56.5Z").unwrap();
        assert_eq!(format_rfc3339(UtcTime { unix_ns: t, leap_second: false }), "2026-10-20T12:34:56.500000000Z");
        assert!(parse_rfc3339("2026-10-20T12:34:56").is_none());
        assert!(parse_rfc3339("2026-13-20T12:34:56Z").is_none());
    }

    #[test]
    fn ntp_conversion() {
        let unix = days_from_civil(2026, 10, 20) * 86_400 * NS_PER_S + 250_000_000;
        let n = unix_ns_to_ntp(unix);
        assert_eq!(n & 0xFFFF_FFFF, 1 << 30);
        let back = ntp_to_unix_ns(n, unix);
        assert!((back - unix).abs() <= 1);
        // after the 2036 era rollover
        let u2040 = days_from_civil(2040, 1, 1) * 86_400 * NS_PER_S;
        assert!((ntp_to_unix_ns(unix_ns_to_ntp(u2040), u2040) - u2040).abs() <= 1);
    }

    #[test]
    fn fixed_dur_is_fixed_width() {
        let cases = [(0.0, "  0.00 ns"), (12.3, " 12.30 ns"), (999.99, "999.99 ns"), (999.996, "  1.00 us"), (5894.8, "  5.89 us"), (484_733.0, "484.73 us"), (1.2e6, "  1.20 ms"), (3.5e9, "  3.50  s")];
        for (ns, want) in cases {
            let s = alloc::format!("{}", FixedDur(ns));
            assert_eq!(s, want, "{ns}");
            assert_eq!(s.len(), 9);
        }
    }

    #[test]
    fn week_tow() {
        let ns = week_tow_to_ns(2400, 345_600_123, 456_789);
        assert_eq!(ns_to_week_tow(ns), (2400, 345_600_123, 456_789));
    }

    #[test]
    fn civil_offset_and_leap_second() {
        // 2027-01-01T02:15:30Z -> UTC-8 rolls back to 2026-12-31 18:15:30
        let t = UtcTime { unix_ns: parse_rfc3339("2027-01-01T02:15:30.123000000Z").unwrap(), leap_second: false };
        let pst = civil_with_offset(t, -480);
        assert_eq!((pst.year, pst.month, pst.day, pst.hour, pst.min, pst.sec, pst.nanos), (2026, 12, 31, 18, 15, 30, 123_000_000));
        // 2026-12-31T20:45:00Z -> UTC+5:30 rolls forward to 2027-01-01 02:15:00
        let t2 = UtcTime { unix_ns: parse_rfc3339("2026-12-31T20:45:00Z").unwrap(), leap_second: false };
        let ist = civil_with_offset(t2, 330);
        assert_eq!((ist.year, ist.month, ist.day, ist.hour, ist.min, ist.sec), (2027, 1, 1, 2, 15, 0));
        // Inserted leap second 23:59:60Z -> 15:59:60 at UTC-8
        let leap = UtcTime { unix_ns: parse_rfc3339("2026-12-31T23:59:59Z").unwrap(), leap_second: true };
        let l_pst = civil_with_offset(leap, -480);
        assert_eq!((l_pst.year, l_pst.month, l_pst.day, l_pst.hour, l_pst.min, l_pst.sec), (2026, 12, 31, 15, 59, 60));
    }
}
