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
}

impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings { mode: DisplayMode::Time, code: LedCode::Binary, pattern: 0x0001, dac_code: DAC_POWERUP_CODE, oled_on: true, oled_contrast: 0xCF, oled_mode: OledMode::Clock, pps_align: true }
    }
}

impl DisplaySettings {
    pub fn led_vdd(&self) -> f64 {
        dac_to_led_vdd(self.dac_code)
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
}
