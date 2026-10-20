//! Hardware abstraction used by the application orchestrator ([`crate::app`]).
//!
//! The ESP32-S2 device crate implements this with ESP-IDF drivers; the
//! simulator ([`crate::sim`]) implements it with software models. Every method
//! is non-blocking or bounded (no method may wait more than a few ms) so the
//! orchestrator loop keeps the FPGA watchdog fed.

use crate::ice40::{LoadError, LoadReport};
use serde::Serialize;

/// Driver-level error code (ESP-IDF `esp_err_t` on the device).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct BusError(pub i32);

pub trait Hal {
    /// Monotonic microseconds since boot.
    fn now_us(&self) -> u64;

    // ---- power enables (GPIO4/5/6), all start low ----
    fn set_load_enable(&mut self, on: bool);
    fn set_gps_enable(&mut self, on: bool);
    fn set_ocxo_enable(&mut self, on: bool);
    /// GPIO42 open drain: `true` pulls RESET_N low, `false` releases (never drives high).
    fn set_gps_reset(&mut self, asserted: bool);

    // ---- HUSB238 (read-only, I2C 0x08 on GPIO7/8) ----
    fn pd_read(&mut self, reg: u8) -> Result<u8, BusError>;
    /// Filtered eFuse current-mirror voltage on GPIO3 in calibrated mV.
    fn adc_current_mv(&mut self) -> Option<u32>;

    // ---- GPS UART (GPIO43 TX / GPIO44 RX) ----
    /// Install the UART at `baud`, routing TX to GPIO43. Only call with GPS powered.
    fn gps_uart_attach(&mut self, baud: u32) -> Result<(), BusError>;
    /// Remove the driver and leave GPIO43 high impedance (no back-powering).
    fn gps_uart_detach(&mut self);
    /// Non-blocking read of whatever is buffered.
    fn gps_uart_read(&mut self, buf: &mut [u8]) -> usize;
    fn gps_uart_write(&mut self, data: &[u8]) -> Result<(), BusError>;
    /// Wait (bounded) until the TX FIFO is drained.
    fn gps_uart_flush(&mut self);
    /// RX overflow/framing errors seen by the driver since boot.
    fn gps_uart_errors(&self) -> u32 {
        0
    }

    // ---- FPGA ----
    /// One CS-framed full-duplex transaction on the runtime SPI device (mode 0).
    fn fpga_transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError>;
    /// Configure the iCE40 SRAM with `image` (see [`crate::ice40::load`]).
    fn fpga_load(&mut self, image: &[u8]) -> Result<LoadReport, LoadError>;
    /// Hold CRESET_N low (FPGA outputs released to their pulls: /OE high, blank).
    fn fpga_hold_reset(&mut self);

    // ---- OLED + brightness DAC bus (GPIO1/2) ----
    /// `true`: install the I2C master (only after +3V3_LOGIC is up).
    /// `false`: remove it and leave GPIO1/2 high impedance.
    fn display_bus_enable(&mut self, on: bool) -> Result<(), BusError>;
    fn display_i2c_write(&mut self, addr: u8, data: &[u8]) -> Result<(), BusError>;

    // ---- diagnostics ----
    /// ESP-side PPS edge capture on GPIO35 (count, last edge µs). Diagnostic only.
    fn pps_isr(&self) -> (u32, u64) {
        (0, 0)
    }
    /// ESP-side trigger capture on GPIO40 (count, last edge µs). Diagnostic only.
    fn trig_isr(&self) -> (u32, u64) {
        (0, 0)
    }
}

/// Adapter so [`crate::fpga::Fpga`] can run over a [`Hal`].
pub struct HalSpi<'a, H: Hal>(pub &'a mut H);

impl<H: Hal> crate::fpga::SpiTransport for HalSpi<'_, H> {
    fn transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError> {
        self.0.fpga_transfer(buf)
    }
}
