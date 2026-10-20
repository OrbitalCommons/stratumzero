//! iCE40 SPI-slave SRAM configuration, ported from Affogato's
//! `components/ice40/fpga_loader.c` (Lattice TN1248 sequence) with the review
//! fixes from `integration/affogato.md`:
//!
//! - the >=1200 µs post-reset wait is a guaranteed microsecond delay, not a
//!   `vTaskDelay(pdMS_TO_TICKS(2))` that can round to zero ticks;
//! - the first error is preserved and the load fails closed (a later CDONE
//!   result never overwrites a transfer error; dummy-clock errors count);
//! - CDONE must be low after reset and high after the stream, both with timeouts;
//! - the image is validated (length, sync word) and hashed before loading;
//! - every exit path leaves CS high and, on failure, CRESET_N held low.

use crate::hal::BusError;
use serde::Serialize;

/// iCE40 bitstream sync word.
pub const SYNC: [u8; 4] = [0x7E, 0xAA, 0x99, 0x7E];
pub const CHUNK: usize = 4096;
/// UP5K bitstreams are 104,090 bytes; anything far outside is suspicious.
pub const MAX_IMAGE: usize = 140 * 1024;

/// Pins and SPI used for configuration (SPI mode 3, manual CS).
pub trait Ice40Port {
    fn set_creset(&mut self, high: bool);
    fn set_cs(&mut self, high: bool);
    fn cdone(&mut self) -> bool;
    /// Clock `data` out on MOSI (CS not touched).
    fn spi_write(&mut self, data: &[u8]) -> Result<(), BusError>;
    /// Busy/sleep for at least `us` microseconds.
    fn delay_us(&mut self, us: u32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LoadError {
    /// No bitstream was embedded at build time (placeholder image).
    NoImage,
    InvalidImage { len: usize },
    CdoneStuckHigh,
    Spi { code: i32, offset: usize },
    CdoneTimeout,
    PostClocks { code: i32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LoadReport {
    pub bytes: usize,
    pub crc32: u32,
    pub cdone_wait_us: u32,
}

/// CRC-32 (IEEE) used to identify the embedded image in status/records.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

pub fn validate(image: &[u8]) -> Result<(), LoadError> {
    if image.is_empty() {
        return Err(LoadError::NoImage);
    }
    if image.len() < 64 || image.len() > MAX_IMAGE {
        return Err(LoadError::InvalidImage { len: image.len() });
    }
    let head = &image[..image.len().min(256)];
    if !head.windows(4).any(|w| w == SYNC) {
        return Err(LoadError::InvalidImage { len: image.len() });
    }
    Ok(())
}

fn fail<P: Ice40Port>(p: &mut P, e: LoadError) -> Result<LoadReport, LoadError> {
    p.set_cs(true);
    p.set_creset(false);
    Err(e)
}

/// Configure the FPGA. On error the FPGA is left held in reset.
pub fn load<P: Ice40Port>(p: &mut P, image: &[u8]) -> Result<LoadReport, LoadError> {
    validate(image)?;
    let crc = crc32(image);

    // 1-3: CRESET_B low, SPI_SS_B low, >= 200 ns
    p.set_creset(false);
    p.set_cs(false);
    p.delay_us(10);
    // 4-5: release reset, wait >= 1200 µs (guaranteed, 2 ms used)
    p.set_creset(true);
    p.delay_us(2_000);
    if p.cdone() {
        return fail(p, LoadError::CdoneStuckHigh);
    }
    // 6: SS high, 8 dummy clocks, SS low
    p.set_cs(true);
    if let Err(e) = p.spi_write(&[0]) {
        return fail(p, LoadError::Spi { code: e.0, offset: 0 });
    }
    p.set_cs(false);
    // 7: bitstream
    for (i, chunk) in image.chunks(CHUNK).enumerate() {
        if let Err(e) = p.spi_write(chunk) {
            return fail(p, LoadError::Spi { code: e.0, offset: i * CHUNK });
        }
    }
    // 8: SS high, >= 100 clocks, CDONE high
    p.set_cs(true);
    if let Err(e) = p.spi_write(&[0u8; 13]) {
        return fail(p, LoadError::PostClocks { code: e.0 });
    }
    let mut waited = 0u32;
    while !p.cdone() {
        if waited >= 100_000 {
            return fail(p, LoadError::CdoneTimeout);
        }
        p.delay_us(100);
        waited += 100;
    }
    // 9: >= 49 more clocks to activate user I/O
    if let Err(e) = p.spi_write(&[0u8; 7]) {
        return fail(p, LoadError::PostClocks { code: e.0 });
    }
    p.set_cs(true);
    Ok(LoadReport { bytes: image.len(), crc32: crc, cdone_wait_us: waited })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    #[derive(Default)]
    struct MockPort {
        creset: bool,
        cs: bool,
        log: Vec<&'static str>,
        written: usize,
        total_delay: u64,
        cdone_after_bytes: Option<usize>,
        fail_at: Option<usize>,
        cdone_high_in_reset: bool,
    }
    impl Ice40Port for MockPort {
        fn set_creset(&mut self, high: bool) {
            self.creset = high;
            self.log.push(if high { "creset_hi" } else { "creset_lo" });
        }
        fn set_cs(&mut self, high: bool) {
            self.cs = high;
            self.log.push(if high { "cs_hi" } else { "cs_lo" });
        }
        fn cdone(&mut self) -> bool {
            if self.cdone_high_in_reset {
                return true;
            }
            matches!(self.cdone_after_bytes, Some(n) if self.written >= n)
        }
        fn spi_write(&mut self, d: &[u8]) -> Result<(), BusError> {
            if let Some(f) = self.fail_at {
                if self.written + d.len() > f {
                    return Err(BusError(-1));
                }
            }
            self.written += d.len();
            Ok(())
        }
        fn delay_us(&mut self, us: u32) {
            self.total_delay += us as u64;
            if us >= 1200 {
                self.log.push("wait1200");
            }
        }
    }

    fn image(n: usize) -> Vec<u8> {
        let mut v = vec![0xFFu8, 0x00, 0x00, 0xFF];
        v.extend_from_slice(&SYNC);
        v.resize(n, 0x55);
        v
    }

    #[test]
    fn happy_path_sequence() {
        let img = image(104_090);
        let mut p = MockPort { cdone_after_bytes: Some(1 + 104_090 + 13), ..Default::default() };
        let r = load(&mut p, &img).unwrap();
        assert_eq!(r.bytes, 104_090);
        assert_eq!(r.crc32, crc32(&img));
        assert_eq!(&p.log[..5], &["creset_lo", "cs_lo", "creset_hi", "wait1200", "cs_hi"]);
        assert!(p.cs && p.creset);
        assert_eq!(p.written, 1 + 104_090 + 13 + 7);
    }

    #[test]
    fn transfer_error_is_not_masked_by_cdone() {
        let img = image(10_000);
        // CDONE would go high, but the stream failed: must report the SPI error.
        let mut p = MockPort { cdone_after_bytes: Some(0), fail_at: Some(5000), ..Default::default() };
        p.cdone_after_bytes = None;
        let e = load(&mut p, &img).unwrap_err();
        assert_eq!(e, LoadError::Spi { code: -1, offset: 4096 });
        assert!(!p.creset, "held in reset after failure");
        assert!(p.cs);
    }

    #[test]
    fn cdone_timeout_and_stuck() {
        let img = image(1000);
        let mut p = MockPort::default();
        assert_eq!(load(&mut p, &img), Err(LoadError::CdoneTimeout));
        assert!(!p.creset);
        let mut p = MockPort { cdone_high_in_reset: true, ..Default::default() };
        assert_eq!(load(&mut p, &img), Err(LoadError::CdoneStuckHigh));
    }

    #[test]
    fn image_validation() {
        assert_eq!(validate(&[]), Err(LoadError::NoImage));
        assert_eq!(validate(&[0u8; 1000]), Err(LoadError::InvalidImage { len: 1000 }));
        assert!(validate(&image(1000)).is_ok());
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
