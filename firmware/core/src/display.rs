//! Optical display settings and LED brightness (U18 MCP4725 @ 0x60 driving the
//! U17 LDO): `LED_VDD = 4.67 V - 0.540 * V_DAC`, code 0 brightest (4.67 V),
//! 4095 dimmest (~2.89 V). Fast-mode writes only (no EEPROM).

use crate::fpga::DisplayMode;
use serde::Serialize;

pub const DAC_ADDR: u8 = 0x60;
pub const DAC_VREF: f64 = 3.3;
pub const LED_VDD_MAX: f64 = 4.67;
pub const LED_VDD_GAIN: f64 = 0.540;
/// Factory power-up level (mid-scale).
pub const DAC_POWERUP_CODE: u16 = 2048;

pub fn dac_to_led_vdd(code: u16) -> f64 {
    LED_VDD_MAX - LED_VDD_GAIN * (code.min(4095) as f64 / 4095.0 * DAC_VREF)
}

pub fn led_vdd_to_dac(v: f64) -> u16 {
    let vdac = (LED_VDD_MAX - v) / LED_VDD_GAIN;
    let code = libm::round(vdac / DAC_VREF * 4095.0);
    code.clamp(0.0, 4095.0) as u16
}

/// Brightness percentage (100 = brightest) -> DAC code. Linear in LED_VDD,
/// which is *not* linear in light output (see README: calibrate optically).
pub fn percent_to_dac(p: f64) -> u16 {
    let p = p.clamp(0.0, 100.0);
    libm::round((100.0 - p) / 100.0 * 4095.0) as u16
}

pub fn dac_to_percent(code: u16) -> f64 {
    100.0 - code.min(4095) as f64 / 4095.0 * 100.0
}

/// MCP4725 fast-mode write: `[0b0000_PD1PD0 D11..D8, D7..D0]`, PD=00 normal.
pub fn mcp4725_fast_write(code: u16) -> [u8; 2] {
    let c = code.min(4095);
    [(c >> 8) as u8 & 0x0F, c as u8]
}

/// How the LED time word is coded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LedCode {
    /// Natural binary: the word counts 0..65535 through the second (the default).
    #[default]
    Binary,
    /// Reflected Gray code of the same count: one LED changes per step.
    Gray,
}

impl LedCode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "binary" => Some(LedCode::Binary),
            "gray" => Some(LedCode::Gray),
            _ => None,
        }
    }
}

/// Gray code of a display word, and back (for decoders and tests).
pub fn to_gray(w: u16) -> u16 {
    w ^ (w >> 1)
}

pub fn from_gray(g: u16) -> u16 {
    let mut b = g;
    let mut s = g >> 1;
    while s != 0 {
        b ^= s;
        s >>= 1;
    }
    b
}

/// What the OLED shows. The LED array is unaffected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OledMode {
    /// Large `hh:mm:ss` with rotating status rows (the default).
    #[default]
    Clock,
    /// `hh:mm:ss` in small text on every row, twice per row: sixteen copies down the panel.
    Stack,
}

impl OledMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "clock" => Some(OledMode::Clock),
            "stack" => Some(OledMode::Stack),
            _ => None,
        }
    }
}

/// Whether the OLED / UI clock displays UTC or a fixed GMT/UTC offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TzMode {
    #[default]
    Utc,
    Local,
}

impl TzMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "utc" => Some(TzMode::Utc),
            "local" => Some(TzMode::Local),
            _ => None,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            TzMode::Utc => 0,
            TzMode::Local => 1,
        }
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(TzMode::Utc),
            1 => Some(TzMode::Local),
            _ => None,
        }
    }
}

/// Valid GMT/UTC offset range in minutes east of UTC (`UTC-12:00`..=`UTC+14:00`).
pub const UTC_OFFSET_MIN_RANGE: core::ops::RangeInclusive<i16> = -720..=840;

const TZ_NVS_MAGIC: u32 = 0x54; // 'T'

/// Pack `(mode, utc_offset_min)` into a single `u32` for ESP-IDF NVS storage.
pub fn pack_tz_nvs(mode: TzMode, offset_min: i16) -> u32 {
    (TZ_NVS_MAGIC << 24) | ((mode.to_u8() as u32) << 16) | (offset_min as u16 as u32)
}

/// Unpack a stored NVS `u32` into `(TzMode, utc_offset_min)`, rejecting corrupt or out-of-range values.
pub fn unpack_tz_nvs(raw: u32) -> Option<(TzMode, i16)> {
    if (raw >> 24) != TZ_NVS_MAGIC {
        return None;
    }
    let mode = TzMode::from_u8(((raw >> 16) & 0xFF) as u8)?;
    let offset_min = (raw & 0xFFFF) as u16 as i16;
    if !UTC_OFFSET_MIN_RANGE.contains(&offset_min) {
        return None;
    }
    Some((mode, offset_min))
}

/// Write a compact display label for an active UTC offset (max 9 chars: `"UTC"`, `"UTC-8"`, `"UTC+5:30"`, `"UTC+12:45"`).
pub fn write_tz_label(w: &mut impl core::fmt::Write, offset_min: i16) -> core::fmt::Result {
    if offset_min == 0 {
        return w.write_str("UTC");
    }
    let sign = if offset_min < 0 { '-' } else { '+' };
    let abs = offset_min.unsigned_abs();
    let h = abs / 60;
    let m = abs % 60;
    if m == 0 {
        write!(w, "UTC{sign}{h}")
    } else {
        write!(w, "UTC{sign}{h}:{m:02}")
    }
}

/// Owned `String` version of [`write_tz_label`] for JSON API responses.
pub fn format_tz_label(offset_min: i16) -> alloc::string::String {
    let mut s = alloc::string::String::with_capacity(9);
    let _ = write_tz_label(&mut s, offset_min);
    s
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DisplaySettings {
    /// Requested mode; actual enable is gated by the power state.
    pub mode: DisplayMode,
    /// Coding of the time word (`mode == Time` only).
    pub code: LedCode,
    pub pattern: u16,
    pub dac_code: u16,
    pub oled_on: bool,
    pub oled_contrast: u8,
    pub oled_mode: OledMode,
    /// Zero the display phase on PPS (ABI CONTROL bit 6).
    pub pps_align: bool,
    /// Display timezone selector (`utc` or `local`); LED bar, NTP, triggers and API timestamps stay UTC.
    pub tz_mode: TzMode,
    /// Configured local GMT/UTC offset in minutes east of UTC (`-720..=840`, e.g. `-480` for UTC-8).
    pub utc_offset_min: i16,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings {
            mode: DisplayMode::Time,
            code: LedCode::Binary,
            pattern: 0x0001,
            dac_code: DAC_POWERUP_CODE,
            oled_on: true,
            oled_contrast: 0xCF,
            oled_mode: OledMode::Clock,
            pps_align: true,
            tz_mode: TzMode::Utc,
            utc_offset_min: 0,
        }
    }
}

impl DisplaySettings {
    pub fn led_vdd(&self) -> f64 {
        dac_to_led_vdd(self.dac_code)
    }

    /// Effective display offset in minutes east of UTC (`0` when `tz_mode == Utc`).
    pub fn active_utc_offset_min(&self) -> i16 {
        match self.tz_mode {
            TzMode::Utc => 0,
            TzMode::Local => self.utc_offset_min,
        }
    }

    /// Compact timezone label for the active display mode (`"UTC"`, `"UTC-8"`, `"UTC+5:30"`, …).
    pub fn tz_label(&self) -> alloc::string::String {
        format_tz_label(self.active_utc_offset_min())
    }
}

/// Optical word for a fractional second (natural binary, bit15 leftmost).
pub fn optical_word(frac_ns: i64) -> u16 {
    ((frac_ns.rem_euclid(1_000_000_000) as u128 * 65536 / 1_000_000_000) & 0xFFFF) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gray_code() {
        assert_eq!(to_gray(0), 0);
        assert_eq!(to_gray(0xFFFF), 0x8000); // so the wrap to 0 changes one LED
        for w in 0..=u16::MAX {
            assert_eq!(from_gray(to_gray(w)), w);
            if w < u16::MAX {
                assert_eq!((to_gray(w) ^ to_gray(w + 1)).count_ones(), 1, "step {w}");
            }
        }
    }

    #[test]
    fn dac_mapping() {
        assert!((dac_to_led_vdd(0) - 4.67).abs() < 1e-9);
        assert!((dac_to_led_vdd(4095) - (4.67 - 0.54 * 3.3)).abs() < 1e-9);
        assert!((dac_to_led_vdd(4095) - 2.888).abs() < 0.01);
        assert_eq!(led_vdd_to_dac(4.67), 0);
        assert_eq!(led_vdd_to_dac(2.0), 4095);
        let c = led_vdd_to_dac(3.8);
        assert!((dac_to_led_vdd(c) - 3.8).abs() < 0.001);
        assert_eq!(percent_to_dac(100.0), 0);
        assert_eq!(percent_to_dac(0.0), 4095);
        assert_eq!(mcp4725_fast_write(0xABC), [0x0A, 0xBC]);
        assert_eq!(mcp4725_fast_write(0xFFFF), [0x0F, 0xFF]);
    }

    #[test]
    fn optical_word_lsb() {
        assert_eq!(optical_word(0), 0);
        assert_eq!(optical_word(500_000_000), 0x8000);
        assert_eq!(optical_word(999_999_999), 0xFFFF);
        assert_eq!(optical_word(15_259), 1); // 15.2588 µs per LSB
        assert_eq!(optical_word(15_258), 0);
    }

    #[test]
    fn tz_labels_and_nvs_pack() {
        let cases = [
            (0, "UTC"),
            (-480, "UTC-8"),
            (-420, "UTC-7"),
            (-720, "UTC-12"),
            (-210, "UTC-3:30"),
            (60, "UTC+1"),
            (330, "UTC+5:30"),
            (765, "UTC+12:45"),
            (840, "UTC+14"),
        ];
        for (off, want) in cases {
            let got = format_tz_label(off);
            assert_eq!(got, want, "offset {off}");
            assert!(got.len() <= 9, "OLED label must fit 9 cols: {got}");
            for mode in [TzMode::Utc, TzMode::Local] {
                assert_eq!(unpack_tz_nvs(pack_tz_nvs(mode, off)), Some((mode, off)));
            }
        }
        assert_eq!(unpack_tz_nvs(0), None);
        assert_eq!(unpack_tz_nvs(0xFFFF_FFFF), None);
        assert_eq!(unpack_tz_nvs((0x54u32 << 24) | (2u32 << 16)), None);
        assert_eq!(unpack_tz_nvs(pack_tz_nvs(TzMode::Local, 900)), None);
        assert_eq!(unpack_tz_nvs(pack_tz_nvs(TzMode::Local, -780)), None);

        let mut d = DisplaySettings::default();
        assert_eq!(d.active_utc_offset_min(), 0);
        assert_eq!(d.tz_label(), "UTC");
        d.utc_offset_min = -480;
        assert_eq!(d.active_utc_offset_min(), 0);
        d.tz_mode = TzMode::Local;
        assert_eq!(d.active_utc_offset_min(), -480);
        assert_eq!(d.tz_label(), "UTC-8");
    }
}
