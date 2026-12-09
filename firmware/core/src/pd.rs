//! HUSB238 USB-PD sink status (read-only) and eFuse current telemetry.
//!
//! The firmware never writes the HUSB238 (no SRC_PDO / GO_COMMAND access): the
//! hardware VSET strap requests 5 V / 3 A and the board must never negotiate
//! above 5 V. There is no write function in this module by design.

use serde::Serialize;

pub const I2C_ADDR: u8 = 0x08;
pub const REG_PD_STATUS0: u8 = 0x00;
pub const REG_PD_STATUS1: u8 = 0x01;
pub const REG_SRC_PDO_5V: u8 = 0x02;

/// Current code LUT in mA (integration README).
pub const CURRENT_MA: [u16; 16] = [500, 700, 1000, 1250, 1500, 1750, 2000, 2250, 2500, 2750, 3000, 3250, 3500, 4000, 4500, 5000];

/// Raw registers from one sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PdRaw {
    pub status0: u8,
    pub status1: u8,
    pub src_pdo_5v: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PdStatus {
    pub raw: PdRaw,
    pub attached: bool,
    /// PD_STATUS0 bits 7:4 voltage code; 1 = 5 V. 0 = no PD contract.
    pub voltage_code: u8,
    pub voltage_mv: u16,
    pub current_ma: u16,
    /// PD_STATUS1 bits 5:3 command response (logged, not required).
    pub response: u8,
    pub five_v: bool,
    /// Type-C / legacy 5 V current category (bits 1:0).
    pub type_c_current: u8,
    pub src_offers_5v: bool,
    pub src_5v_current_ma: u16,
}

fn voltage_mv(code: u8) -> u16 {
    match code {
        1 => 5000,
        2 => 9000,
        3 => 12000,
        4 => 15000,
        5 => 18000,
        6 => 20000,
        _ => 0,
    }
}

impl PdStatus {
    pub fn decode(raw: PdRaw) -> Self {
        let vcode = raw.status0 >> 4;
        PdStatus {
            raw,
            attached: raw.status1 & (1 << 6) != 0,
            voltage_code: vcode,
            voltage_mv: voltage_mv(vcode),
            current_ma: CURRENT_MA[(raw.status0 & 0xF) as usize],
            response: (raw.status1 >> 3) & 0x7,
            five_v: raw.status1 & (1 << 2) != 0,
            type_c_current: raw.status1 & 0x3,
            src_offers_5v: raw.src_pdo_5v & 0x80 != 0,
            src_5v_current_ma: CURRENT_MA[(raw.src_pdo_5v & 0xF) as usize],
        }
    }

    /// A verified PD 5 V / 3 A contract: STATUS0 == 0x1A and attached.
    pub fn is_5v_3a(&self) -> bool {
        self.attached && self.raw.status0 == 0x1A
    }

    /// A PD 5 V contract of at least `min_ma`. `min_ma >= 3000` is exactly `is_5v_3a`.
    pub fn is_5v_at_least(&self, min_ma: u16) -> bool {
        if min_ma >= 3000 {
            self.is_5v_3a()
        } else {
            self.attached && self.voltage_code == 1 && self.current_ma >= min_ma
        }
    }

    /// Any contract above 5 V is a hard fault (should be impossible: VSET=5 V).
    pub fn over_voltage(&self) -> bool {
        self.voltage_code > 1
    }

    /// Reported command-response errors (2..=7 are failures per register map).
    pub fn response_error(&self) -> bool {
        self.response > 1
    }

    /// Budget in mA we may draw from the source given this status.
    pub fn budget_ma(&self) -> u16 {
        if !self.attached || self.over_voltage() {
            0
        } else if self.voltage_code == 1 {
            self.current_ma
        } else {
            // no PD contract: Type-C advertisement is not validated; assume USB default
            500
        }
    }
}

/// Debounce: require `needed` consecutive good samples >= `spacing_ms` apart,
/// each one the same decoded contract, before authorising (README step 5).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct PdQualifier {
    pub good: u8,
    pub last_ms: u64,
    pub last: Option<PdRaw>,
}

impl PdQualifier {
    pub const NEEDED: u8 = 3;
    pub const SPACING_MS: u64 = 100;

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feed a sample that was read twice (`a`, `b`) to reject races.
    pub fn feed(&mut self, now_ms: u64, a: PdRaw, b: PdRaw) -> bool {
        self.feed_min(now_ms, a, b, 3000)
    }

    /// `feed` with a chosen contract floor (see `AppConfig::pd_min_ma`; the device uses 1500).
    pub fn feed_min(&mut self, now_ms: u64, a: PdRaw, b: PdRaw, min_ma: u16) -> bool {
        let st = PdStatus::decode(a);
        let ok = a == b && st.is_5v_at_least(min_ma) && !st.response_error();
        if !ok || self.last.is_some_and(|l| l != a) {
            self.good = 0;
            self.last = if ok { Some(a) } else { None };
            if ok {
                self.good = 1;
                self.last_ms = now_ms;
            }
            return false;
        }
        if self.good == 0 || now_ms >= self.last_ms + Self::SPACING_MS {
            self.good = self.good.saturating_add(1);
            self.last_ms = now_ms;
            self.last = Some(a);
        }
        self.good >= Self::NEEDED
    }

    pub fn authorized(&self) -> bool {
        self.good >= Self::NEEDED
    }
}

/// eFuse current mirror: `I = (mV - zero_mV) / 226.32 * gain`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CurrentCal {
    pub zero_mv: f64,
    pub mv_per_a: f64,
    pub gain: f64,
}

impl Default for CurrentCal {
    fn default() -> Self {
        CurrentCal { zero_mv: 0.0, mv_per_a: 226.32, gain: 1.0 }
    }
}

impl CurrentCal {
    pub fn amps(&self, mv: u32) -> f64 {
        ((mv as f64 - self.zero_mv) / self.mv_per_a * self.gain).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: PdRaw = PdRaw { status0: 0x1A, status1: 0x40 | 0x04 | 0x08, src_pdo_5v: 0x8A };

    #[test]
    fn decode_5v_3a() {
        let s = PdStatus::decode(GOOD);
        assert!(s.attached && s.is_5v_3a() && s.five_v && s.src_offers_5v);
        assert_eq!((s.voltage_mv, s.current_ma, s.src_5v_current_ma), (5000, 3000, 3000));
        assert_eq!(s.response, 1);
        assert!(!s.response_error());
        assert_eq!(s.budget_ma(), 3000);
        let low = PdStatus::decode(PdRaw { status0: 0x14, ..GOOD });
        assert!(!low.is_5v_3a());
        assert!(low.is_5v_at_least(1500) && !low.is_5v_at_least(1750) && !low.is_5v_at_least(3000));
        assert_eq!(low.budget_ma(), 1500);
        let hv = PdStatus::decode(PdRaw { status0: 0x2A, ..GOOD });
        assert!(hv.over_voltage());
        assert_eq!(hv.budget_ma(), 0);
    }

    #[test]
    fn qualifier_needs_three_spaced_stable_samples() {
        let mut q = PdQualifier::default();
        assert!(!q.feed(0, GOOD, GOOD));
        assert!(!q.feed(50, GOOD, GOOD), "too soon does not count");
        assert!(!q.feed(100, GOOD, GOOD));
        assert!(q.feed(200, GOOD, GOOD));
        // a race (two reads differ) resets
        assert!(!q.feed(300, GOOD, PdRaw { status1: 0, ..GOOD }));
        assert_eq!(q.good, 0);
        // detach resets
        let mut q = PdQualifier::default();
        q.feed(0, GOOD, GOOD);
        q.feed(100, GOOD, GOOD);
        q.feed(200, PdRaw { status1: 0, ..GOOD }, PdRaw { status1: 0, ..GOOD });
        assert!(!q.authorized());
    }

    #[test]
    fn current_conversion() {
        let c = CurrentCal::default();
        assert!((c.amps(226) - 1.0).abs() < 0.01);
        assert!((c.amps(561) - 2.48).abs() < 0.01);
        assert_eq!(c.amps(0), 0.0);
    }
}
