//! Per-unit hardware timing calibration artifact.
//!
//! Stores the five physical signal-chain delays for a StratumZero unit in a
//! fixed-size, allocation-free (`Copy`) struct with a compact CRC32-protected
//! binary encoding for durable ESP32-S2 NVS persistence across firmware flashes.
//!
//! Sign conventions (all delays in nanoseconds):
//! - `ant_cable_delay_ns`: GNSS antenna + coax + CPW feed delay. Written to
//!   MAX-M10S `CFG-TP-ANT_CABLEDELAY` (`0x3005_0001`, I2). Positive values
//!   advance `TIMEPULSE` and `UBX-TIM-TM2` to cancel RF feed lag.
//! - `led_ton_ns`: photodetector-measured LED turn-ON delay from the FPGA
//!   `led_bits` clock edge to the 50% optical rising edge.
//! - `led_toff_ns`: photodetector-measured LED turn-OFF delay from the FPGA
//!   `led_bits` clock edge to the 50% optical falling edge.
//! - `trig_out_delay_ns`: electrical `J7` trigger-output delay from GPS
//!   top-of-second after FPGA `INPUT_CAPTURE_LATENCY_TICKS` (1.5 ticks).
//!   Subtracted when scheduling `TRIG_OUT_AT` and added back when timestamping
//!   `EventKind::TrigOut` records.
//! - `trig_in_delay_ns`: electrical `J6` trigger-input analog front-end delay
//!   relative to PPS capture (`R8/R9/C75` RC + `U9` TLV3501 + `U7` LVC1G17 -
//!   PPS PCB). Subtracted from both FPGA `TrigRise`/`TrigFall` timestamps and
//!   MAX-M10S `UBX-TIM-TM2` rising/falling timestamps so both are referenced
//!   to the `J6` SMA connector.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const SCHEMA_VERSION: u16 = 1;
pub const MAGIC: [u8; 4] = *b"SZC1";
pub const BINARY_LEN: usize = 156;

/// PCB propagation delay from MAX-M10S `TIMEPULSE` (U6) to FPGA pin 35 (ns).
pub const PPS_PCB_DELAY_NS: f64 = 1.5;
/// Mean digital pipeline lag from `GPS_PPS` pin edge to `led_bits` register
/// transition for mid-second edges: `5.0` ticks (`(5 - 0.5 + 0.5)` ticks).
pub const DISPLAY_PIPELINE_TICKS: f64 = 5.0;
/// Maximum display phase advance via `ALIGN_PRESET` (< 1 optical LSB = 15258.8 ns
/// so the `0xFFFF -> 0x0000` rollover lands cleanly before the next PPS reload).
pub const MAX_ALIGN_ADVANCE_NS: f64 = 14_500.0;

pub const DEFAULT_ANT_CABLE_DELAY_NS: i16 = 35;
pub const DEFAULT_LED_TON_NS: i32 = 87;
pub const DEFAULT_LED_TOFF_NS: i32 = 182;
pub const DEFAULT_TRIG_OUT_DELAY_NS: i32 = 20;
pub const DEFAULT_TRIG_IN_DELAY_NS: i32 = 705;

pub const ANT_CABLE_RANGE: core::ops::RangeInclusive<i16> = -10_000..=10_000;
pub const LED_DELAY_RANGE: core::ops::RangeInclusive<i32> = -5_000..=13_000;
pub const TRIG_OUT_RANGE: core::ops::RangeInclusive<i32> = -10_000..=10_000;
pub const TRIG_IN_RANGE: core::ops::RangeInclusive<i32> = -10_000..=50_000;

/// Fixed-capacity UTF-8 string (`Copy`, zero heap allocation).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FixedStr<const N: usize> {
    len: u8,
    buf: [u8; N],
}

impl<const N: usize> Default for FixedStr<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> FixedStr<N> {
    pub const fn new() -> Self {
        Self { len: 0, buf: [0; N] }
    }

    pub fn from_str_trunc(s: &str) -> Self {
        let mut out = Self::new();
        let max = N.min(u8::MAX as usize);
        let mut n = s.len().min(max);
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        out.buf[..n].copy_from_slice(&s.as_bytes()[..n]);
        out.len = n as u8;
        out
    }

    pub fn as_str(&self) -> &str {
        let n = (self.len as usize).min(N);
        core::str::from_utf8(&self.buf[..n]).unwrap_or("")
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<const N: usize> core::fmt::Debug for FixedStr<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> Serialize for FixedStr<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de, const N: usize> Deserialize<'de> for FixedStr<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = alloc::string::String::deserialize(deserializer)?;
        Ok(Self::from_str_trunc(&s))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalSource {
    #[default]
    ComputedDefault,
    Measured,
}

impl CalSource {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "computed_default" => Some(Self::ComputedDefault),
            "measured" => Some(Self::Measured),
            _ => None,
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Self::ComputedDefault => 0,
            Self::Measured => 1,
        }
    }

    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ComputedDefault),
            1 => Some(Self::Measured),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calibration {
    pub schema_version: u16,
    pub source: CalSource,
    pub unit_serial: FixedStr<24>,
    pub measured_utc: FixedStr<32>,
    pub notes: FixedStr<64>,
    pub ant_cable_delay_ns: i16,
    pub led_ton_ns: i32,
    pub led_toff_ns: i32,
    pub trig_out_delay_ns: i32,
    pub trig_in_delay_ns: i32,
}

impl Default for Calibration {
    fn default() -> Self {
        Self::computed_default()
    }
}

impl Calibration {
    /// Computed nominal values from circuit/datasheet timing stackup.
    /// Used automatically for uncalibrated devices (e.g. shipped `SZ-A-0001`).
    pub fn computed_default() -> Self {
        Calibration {
            schema_version: SCHEMA_VERSION,
            source: CalSource::ComputedDefault,
            unit_serial: FixedStr::new(),
            measured_utc: FixedStr::new(),
            notes: FixedStr::from_str_trunc("computed stackup nominal (3m puck, LED_VDD 3.8V)"),
            ant_cable_delay_ns: DEFAULT_ANT_CABLE_DELAY_NS,
            led_ton_ns: DEFAULT_LED_TON_NS,
            led_toff_ns: DEFAULT_LED_TOFF_NS,
            trig_out_delay_ns: DEFAULT_TRIG_OUT_DELAY_NS,
            trig_in_delay_ns: DEFAULT_TRIG_IN_DELAY_NS,
        }
    }

    /// Zero electro-optical / trigger offsets (useful for raw bench measurement).
    pub fn zero() -> Self {
        Calibration {
            schema_version: SCHEMA_VERSION,
            source: CalSource::Measured,
            unit_serial: FixedStr::new(),
            measured_utc: FixedStr::new(),
            notes: FixedStr::from_str_trunc("zero delays"),
            ant_cable_delay_ns: 0,
            led_ton_ns: 0,
            led_toff_ns: 0,
            trig_out_delay_ns: 0,
            trig_in_delay_ns: 0,
        }
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema_version != SCHEMA_VERSION {
            return Err("unsupported calibration schema_version");
        }
        if !ANT_CABLE_RANGE.contains(&self.ant_cable_delay_ns) {
            return Err("ant_cable_delay_ns must be in -10000..=10000");
        }
        if !LED_DELAY_RANGE.contains(&self.led_ton_ns) {
            return Err("led_ton_ns must be in -5000..=13000");
        }
        if !LED_DELAY_RANGE.contains(&self.led_toff_ns) {
            return Err("led_toff_ns must be in -5000..=13000");
        }
        if !TRIG_OUT_RANGE.contains(&self.trig_out_delay_ns) {
            return Err("trig_out_delay_ns must be in -10000..=10000");
        }
        if !TRIG_IN_RANGE.contains(&self.trig_in_delay_ns) {
            return Err("trig_in_delay_ns must be in -10000..=50000");
        }
        Ok(())
    }

    /// Midpoint electro-optical delay `(led_ton_ns + led_toff_ns) / 2` in ns.
    pub fn led_mid_ns(&self) -> f64 {
        (self.led_ton_ns as f64 + self.led_toff_ns as f64) * 0.5
    }

    /// Total display phase advance (ns) applied via FPGA `ALIGN_PRESET` to
    /// center LED optical edges (ON/OFF midpoint) on GPS/UTC seconds.
    pub fn display_advance_ns(&self, tick_hz: u32) -> f64 {
        if tick_hz == 0 {
            return 0.0;
        }
        let digital_ns = PPS_PCB_DELAY_NS + DISPLAY_PIPELINE_TICKS * (1e9 / tick_hz as f64);
        (digital_ns + self.led_mid_ns()).clamp(0.0, MAX_ALIGN_ADVANCE_NS)
    }

    /// FPGA `ALIGN_PRESET` (0x14) register value: `round(advance_ns * 1e-9 * 2^48)`.
    pub fn display_align_preset(&self, tick_hz: u32) -> u32 {
        let adv_ns = self.display_advance_ns(tick_hz);
        if adv_ns <= 0.0 {
            return 0;
        }
        let v = libm::round(adv_ns * 1e-9 * 281_474_976_710_656.0);
        if v <= 0.0 {
            0
        } else if v >= u32::MAX as f64 {
            u32::MAX
        } else {
            v as u32
        }
    }

    /// Expected residual optical turn-ON error (ns, positive = late) with `ALIGN_PRESET` active.
    pub fn expected_led_on_err_ns(&self, tick_hz: u32) -> f64 {
        if tick_hz == 0 {
            return 0.0;
        }
        let digital_ns = PPS_PCB_DELAY_NS + DISPLAY_PIPELINE_TICKS * (1e9 / tick_hz as f64);
        (digital_ns + self.led_ton_ns as f64) - self.display_advance_ns(tick_hz)
    }

    /// Expected residual optical turn-OFF error (ns, positive = late) with `ALIGN_PRESET` active.
    pub fn expected_led_off_err_ns(&self, tick_hz: u32) -> f64 {
        if tick_hz == 0 {
            return 0.0;
        }
        let digital_ns = PPS_PCB_DELAY_NS + DISPLAY_PIPELINE_TICKS * (1e9 / tick_hz as f64);
        (digital_ns + self.led_toff_ns as f64) - self.display_advance_ns(tick_hz)
    }

    /// Serialize to a fixed 156-byte binary blob with magic + version + CRC32.
    pub fn to_bytes(&self) -> [u8; BINARY_LEN] {
        let mut b = [0u8; BINARY_LEN];
        b[0..4].copy_from_slice(&MAGIC);
        b[4..6].copy_from_slice(&self.schema_version.to_le_bytes());
        b[6] = self.source.to_u8();
        b[7] = 0;
        b[8..10].copy_from_slice(&self.ant_cable_delay_ns.to_le_bytes());
        b[10..12].copy_from_slice(&0u16.to_le_bytes());
        b[12..16].copy_from_slice(&self.led_ton_ns.to_le_bytes());
        b[16..20].copy_from_slice(&self.led_toff_ns.to_le_bytes());
        b[20..24].copy_from_slice(&self.trig_out_delay_ns.to_le_bytes());
        b[24..28].copy_from_slice(&self.trig_in_delay_ns.to_le_bytes());
        b[28] = self.unit_serial.len;
        b[29..53].copy_from_slice(&self.unit_serial.buf);
        b[53] = self.measured_utc.len;
        b[54..86].copy_from_slice(&self.measured_utc.buf);
        b[86] = self.notes.len;
        b[87..151].copy_from_slice(&self.notes.buf);
        b[151] = 0;
        let crc = crate::ice40::crc32(&b[..152]);
        b[152..156].copy_from_slice(&crc.to_le_bytes());
        b
    }

    /// Decode and verify a binary blob produced by [`Self::to_bytes`].
    pub fn from_bytes(b: &[u8]) -> Result<Self, &'static str> {
        if b.len() != BINARY_LEN {
            return Err("calibration blob length mismatch");
        }
        if b[0..4] != MAGIC {
            return Err("calibration blob bad magic");
        }
        let want_crc = u32::from_le_bytes([b[152], b[153], b[154], b[155]]);
        let got_crc = crate::ice40::crc32(&b[..152]);
        if want_crc != got_crc {
            return Err("calibration blob CRC mismatch");
        }
        let schema_version = u16::from_le_bytes([b[4], b[5]]);
        let source = CalSource::from_u8(b[6]).ok_or("calibration blob invalid source")?;
        let ant_cable_delay_ns = i16::from_le_bytes([b[8], b[9]]);
        let led_ton_ns = i32::from_le_bytes([b[12], b[13], b[14], b[15]]);
        let led_toff_ns = i32::from_le_bytes([b[16], b[17], b[18], b[19]]);
        let trig_out_delay_ns = i32::from_le_bytes([b[20], b[21], b[22], b[23]]);
        let trig_in_delay_ns = i32::from_le_bytes([b[24], b[25], b[26], b[27]]);

        fn decode_str(len: u8, slice: &[u8]) -> Result<&str, &'static str> {
            let n = len as usize;
            if n > slice.len() {
                return Err("calibration blob string length out of range");
            }
            core::str::from_utf8(&slice[..n]).map_err(|_| "calibration blob invalid UTF-8")
        }

        let unit_serial = FixedStr::from_str_trunc(decode_str(b[28], &b[29..53])?);
        let measured_utc = FixedStr::from_str_trunc(decode_str(b[53], &b[54..86])?);
        let notes = FixedStr::from_str_trunc(decode_str(b[86], &b[87..151])?);

        let cal = Calibration {
            schema_version,
            source,
            unit_serial,
            measured_utc,
            notes,
            ant_cable_delay_ns,
            led_ton_ns,
            led_toff_ns,
            trig_out_delay_ns,
            trig_in_delay_ns,
        };
        cal.validate()?;
        Ok(cal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computed_default_values_and_preset() {
        let c = Calibration::computed_default();
        assert!(c.validate().is_ok());
        assert_eq!(c.source, CalSource::ComputedDefault);
        assert_eq!(c.ant_cable_delay_ns, 35);
        assert_eq!(c.led_ton_ns, 87);
        assert_eq!(c.led_toff_ns, 182);
        assert_eq!(c.trig_out_delay_ns, 20);
        assert_eq!(c.trig_in_delay_ns, 705);
        assert_eq!(c.led_mid_ns(), 134.5);
        assert_eq!(c.display_advance_ns(10_000_000), 636.0);
        // round(636.0e-9 * 2^48) = 179_018_085 = 0x0AAB_88A5
        assert_eq!(c.display_align_preset(10_000_000), 179_018_085);
        assert!((c.expected_led_on_err_ns(10_000_000) - (-47.5)).abs() < 1e-6);
        assert!((c.expected_led_off_err_ns(10_000_000) - 47.5).abs() < 1e-6);
    }

    #[test]
    fn zero_led_delays_still_cancels_digital_pipeline() {
        let c = Calibration::zero();
        assert_eq!(c.display_advance_ns(10_000_000), 501.5);
        assert_eq!(c.display_align_preset(10_000_000), 141_159_701);
    }

    #[test]
    fn binary_roundtrip_and_crc_detection() {
        let mut c = Calibration::computed_default();
        c.source = CalSource::Measured;
        c.unit_serial = FixedStr::from_str_trunc("SZ-A-0003");
        c.measured_utc = FixedStr::from_str_trunc("2026-12-24T16:00:00Z");
        c.notes = FixedStr::from_str_trunc("bench scope + photodiode");
        c.ant_cable_delay_ns = -42;
        c.led_ton_ns = 91;
        c.led_toff_ns = 176;
        c.trig_out_delay_ns = 18;
        c.trig_in_delay_ns = 690;
        let bytes = c.to_bytes();
        assert_eq!(bytes.len(), BINARY_LEN);
        // Golden vector locked against tools/flash_device.py::encode_cal_blob()
        assert_eq!(&bytes[152..156], &[0xd4, 0x32, 0x70, 0x34]);
        let decoded = Calibration::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, c);

        // flip one bit -> CRC fails
        let mut corrupt = bytes;
        corrupt[14] ^= 0x01;
        assert!(Calibration::from_bytes(&corrupt).is_err());

        // bad magic -> fails
        let mut bad_magic = bytes;
        bad_magic[0] = b'X';
        assert!(Calibration::from_bytes(&bad_magic).is_err());
    }

    #[test]
    fn validation_rejects_out_of_range() {
        let mut c = Calibration::computed_default();
        c.ant_cable_delay_ns = 20_000;
        assert!(c.validate().is_err());
        c.ant_cable_delay_ns = 35;
        c.led_toff_ns = 20_000;
        assert!(c.validate().is_err());
        c.led_toff_ns = 182;
        c.trig_in_delay_ns = 60_000;
        assert!(c.validate().is_err());
    }
}
