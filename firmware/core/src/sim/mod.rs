//! Simulated calibrator board: a [`Hal`] implementation backed by models of
//! the gateware (register level), the MAX-M10S (UBX level), the HUSB238, the
//! eFuse current monitor, the OLED/DAC bus and the trigger paths (optional
//! J7 -> J6 loopback cable). Used by host tests, the host simulator and the
//! emulator build (`--features sim`), so the same application code runs
//! without hardware.
//!
//! Time is driven explicitly with [`SimBoard::advance`], making tests
//! deterministic; real-time runners pass the monotonic clock.

pub mod fpga;
pub mod receiver;

use crate::gpstime::NS_PER_S;
use crate::hal::{BusError, Hal};
use crate::ice40::{self, LoadError, LoadReport};
use crate::oled::{self, Framebuffer};
use crate::pd::PdRaw;
use alloc::vec::Vec;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SimConfig {
    /// True GPS time (ns since GPS epoch) at monotonic 0.
    pub gps_ns_at_boot: i64,
    pub leap_s: i8,
    pub tick_hz: u32,
    /// OCXO frequency error.
    pub ocxo_ppb: f64,
    /// Peak PPS jitter in ns (deterministic pseudo-random).
    pub pps_jitter_ns: u32,
    /// Receiver time to first fix after power-on.
    pub gps_acquire_ms: u64,
    /// Synthetic camera trigger period (None = no synthetic triggers).
    pub trigger_period_ms: Option<u64>,
    pub trigger_width_ms: u64,
    /// J7 output looped back into J6 input.
    pub loopback: bool,
    /// Simulated electrical J7 output delay after FPGA clock edge (ns).
    pub trig_out_delay_ns: u32,
    /// Simulated electrical J6 analog front-end input delay before FPGA/EXTINT (ns).
    pub trig_in_delay_ns: u32,
    pub pd: PdRaw,
    pub hd_baud: u32,
}

impl Default for SimConfig {
    fn default() -> Self {
        SimConfig {
            // 2026-10-20T12:00:00Z + 18 s leap, as GPS ns
            gps_ns_at_boot: (crate::gpstime::days_from_civil(2026, 10, 20) * 86_400 + 12 * 3600 - crate::gpstime::GPS_EPOCH_UNIX_S + 18) * NS_PER_S,
            leap_s: 18,
            tick_hz: 10_000_000,
            ocxo_ppb: 37.0,
            pps_jitter_ns: 15,
            gps_acquire_ms: 3_000,
            trigger_period_ms: Some(2_300),
            trigger_width_ms: 10,
            loopback: true,
            trig_out_delay_ns: crate::cal::DEFAULT_TRIG_OUT_DELAY_NS as u32,
            trig_in_delay_ns: crate::cal::DEFAULT_TRIG_IN_DELAY_NS as u32,
            pd: PdRaw { status0: 0x1A, status1: 0x40 | 0x08 | 0x04, src_pdo_5v: 0x8A },
            hd_baud: 38_400,
        }
    }
}

pub struct SimBoard {
    pub cfg: SimConfig,
    now_us: u64,
    pub load_en: bool,
    pub gps_en: bool,
    pub ocxo_en: bool,
    pub gps_reset: bool,
    gps_on_us: Option<u64>,
    ocxo_on_us: Option<u64>,
    tick_base: u64,
    pub rx: receiver::Receiver,
    uart_baud: Option<u32>,
    uart_buf: Vec<u8>,
    pub fpga: fpga::FpgaModel,
    pub display_bus: bool,
    pub oled: Framebuffer,
    oled_page: usize,
    pub oled_on: bool,
    pub dac_code: Option<u16>,
    next_pps_s: i64,
    next_trig_us: u64,
    pending_falls: Vec<(u64, bool)>, // (ns, from_loopback)
    rng: u32,
    pps_isr: (u32, u64),
    trig_isr: (u32, u64),
    pub uart_errors: u32,
    pub loads: u32,
}

impl SimBoard {
    pub fn new(cfg: SimConfig) -> Self {
        let first_s = cfg.gps_ns_at_boot.div_euclid(NS_PER_S) + 1;
        let mut rx = receiver::Receiver::new(cfg.hd_baud);
        rx.leap_s = cfg.leap_s;
        SimBoard {
            cfg,
            now_us: 0,
            load_en: false,
            gps_en: false,
            ocxo_en: false,
            gps_reset: false,
            gps_on_us: None,
            ocxo_on_us: None,
            tick_base: 0,
            rx,
            uart_baud: None,
            uart_buf: Vec::new(),
            fpga: fpga::FpgaModel::new(cfg.tick_hz),
            display_bus: false,
            oled: Framebuffer::default(),
            oled_page: 0,
            oled_on: false,
            dac_code: None,
            next_pps_s: first_s,
            next_trig_us: cfg.trigger_period_ms.unwrap_or(0) * 1000,
            pending_falls: Vec::new(),
            rng: 0x1234_5678,
            pps_isr: (0, 0),
            trig_isr: (0, 0),
            uart_errors: 0,
            loads: 0,
        }
    }

    fn gps_powered(&self) -> bool {
        self.load_en && self.gps_en && !self.gps_reset
    }

    fn ocxo_running_at(&self, us: u64) -> bool {
        self.load_en && self.ocxo_on_us.is_some_and(|t| us >= t + 50_000)
    }

    /// True GPS ns at monotonic ns.
    fn gps_at_ns(&self, mono_ns: u64) -> i64 {
        self.cfg.gps_ns_at_boot + mono_ns as i64
    }

    fn mono_ns_of_gps(&self, gps_ns: i64) -> u64 {
        (gps_ns - self.cfg.gps_ns_at_boot).max(0) as u64
    }

    fn hz_true(&self) -> f64 {
        self.cfg.tick_hz as f64 * (1.0 + self.cfg.ocxo_ppb * 1e-9)
    }

    /// OCXO tick count at monotonic ns.
    pub fn tick_at_ns(&self, mono_ns: u64) -> u64 {
        match self.ocxo_on_us {
            Some(t) if self.ocxo_running_at(mono_ns / 1000) => {
                let start_ns = (t + 50_000) * 1000;
                self.tick_base + ((mono_ns - start_ns) as f64 * self.hz_true() / 1e9) as u64
            }
            _ => self.tick_base,
        }
    }

    fn ns_of_tick(&self, tick: u64) -> Option<u64> {
        let t = self.ocxo_on_us?;
        let start_ns = (t + 50_000) * 1000;
        Some(start_ns + (tick.saturating_sub(self.tick_base) as f64 * 1e9 / self.hz_true()) as u64)
    }

    fn jitter_ns(&mut self) -> i64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        let j = self.cfg.pps_jitter_ns as i64;
        if j == 0 {
            return 0;
        }
        (self.rng % (2 * j as u32 + 1)) as i64 - j
    }

    fn trigger_edge(&mut self, rising: bool, ns: u64) {
        if !self.load_en || !self.gps_en {
            return; // U7 translator is on +3V3_GPS
        }
        // gateware: recorded tick = counter at the edge + 2 (2-stage synchroniser)
        let tick = self.tick_at_ns(ns) + 2;
        self.fpga.trig_edge(rising, tick);
        if self.gps_powered() {
            self.rx.extint_edge(rising, self.gps_at_ns(ns));
        }
        if rising {
            self.trig_isr = (self.trig_isr.0 + 1, ns / 1000);
        }
    }

    /// Advance the simulated world to monotonic `now_us`, generating PPS,
    /// receiver epochs, triggers and scheduled outputs in time order.
    pub fn advance(&mut self, now_us: u64) {
        if now_us < self.now_us {
            return;
        }
        let end_ns = now_us * 1000;
        for _ in 0..100_000 {
            let pps_ns = self.mono_ns_of_gps(self.next_pps_s * NS_PER_S);
            let trig_ns = if self.cfg.trigger_period_ms.is_some() { self.next_trig_us * 1000 } else { u64::MAX };
            let fall = self.pending_falls.iter().map(|f| f.0).min().unwrap_or(u64::MAX);
            let out_ns = if self.fpga.out_armed { self.ns_of_tick(self.fpga.out_at).unwrap_or(u64::MAX) } else { u64::MAX };
            let t = pps_ns.min(trig_ns).min(fall).min(out_ns);
            if t > end_ns {
                break;
            }
            self.fpga.now_us = t / 1000;
            self.fpga.ocxo_running = self.ocxo_running_at(t / 1000);
            self.fpga.now_tick = self.tick_at_ns(t);
            if t == pps_ns {
                let s = self.next_pps_s;
                self.next_pps_s += 1;
                if let Some(on) = self.gps_on_us {
                    self.rx.has_fix = self.gps_powered() && t / 1000 >= on + self.cfg.gps_acquire_ms * 1000;
                }
                if self.gps_powered() {
                    if self.rx.has_fix {
                        // PPS only when locked (LEN_TP1 = 0 suppresses unlocked pulses)
                        let jitter_ns = self.jitter_ns();
                        let tick = self.tick_at_ns((t as i64 + jitter_ns).max(0) as u64) + 2;
                        self.fpga.pps_edge(tick, t / 1000);
                        self.pps_isr = (self.pps_isr.0 + 1, t / 1000);
                    }
                    self.rx.epoch(s);
                }
            } else if t == trig_ns {
                self.next_trig_us += self.cfg.trigger_period_ms.unwrap_or(1000) * 1000;
                self.trigger_edge(true, t + self.cfg.trig_in_delay_ns as u64);
                self.pending_falls.push((t + self.cfg.trigger_width_ms * 1_000_000, false));
            } else if t == fall {
                let i = self.pending_falls.iter().position(|f| f.0 == fall).unwrap();
                self.pending_falls.swap_remove(i);
                self.trigger_edge(false, t + self.cfg.trig_in_delay_ns as u64);
            } else {
                let tick = self.fpga.out_at;
                self.fpga.now_tick = tick;
                if self.fpga.take_output(tick).is_some() && self.cfg.loopback {
                    let width_ns = (self.fpga.out_width as f64 * 1e9 / self.hz_true()) as u64;
                    // J7 output delay + 30 ns external loopback cable -> arrives at J6
                    let j6_ns = t + self.cfg.trig_out_delay_ns as u64 + 30;
                    self.trigger_edge(true, j6_ns + self.cfg.trig_in_delay_ns as u64);
                    self.pending_falls.push((j6_ns + width_ns.max(1), true));
                }
            }
        }
        self.now_us = now_us;
        self.fpga.now_us = now_us;
        self.fpga.ocxo_running = self.ocxo_running_at(now_us);
        self.fpga.now_tick = self.tick_at_ns(end_ns);
        self.fpga.check_watchdog(now_us);
    }

    pub fn oled_text(&self) -> alloc::string::String {
        // crude glyph-free summary: number of lit pixels per page
        let mut s = alloc::string::String::new();
        for p in 0..oled::PAGES {
            let n: u32 = self.oled.buf[p * 128..(p + 1) * 128].iter().map(|b| b.count_ones()).sum();
            s.push_str(&alloc::format!("{n} "));
        }
        s
    }
}

impl Hal for SimBoard {
    fn now_us(&self) -> u64 {
        self.now_us
    }

    fn set_load_enable(&mut self, on: bool) {
        if !on && self.load_en {
            self.rx.power_off();
            self.stop_ocxo();
            self.display_bus = false;
            self.oled_on = false;
        }
        self.load_en = on;
    }

    fn set_gps_enable(&mut self, on: bool) {
        if on && !self.gps_en {
            self.gps_on_us = Some(self.now_us);
        }
        if !on && self.gps_en {
            self.rx.power_off();
            self.gps_on_us = None;
        }
        self.gps_en = on;
    }

    fn set_ocxo_enable(&mut self, on: bool) {
        if on && !self.ocxo_en {
            self.ocxo_on_us = Some(self.now_us);
        }
        if !on && self.ocxo_en {
            self.stop_ocxo();
        }
        self.ocxo_en = on;
    }

    fn set_gps_reset(&mut self, asserted: bool) {
        if asserted && !self.gps_reset {
            self.rx.power_off();
            self.gps_on_us = Some(self.now_us);
        }
        self.gps_reset = asserted;
    }

    fn pd_read(&mut self, reg: u8) -> Result<u8, BusError> {
        Ok(match reg {
            0 => self.cfg.pd.status0,
            1 => self.cfg.pd.status1,
            2 => self.cfg.pd.src_pdo_5v,
            _ => 0,
        })
    }

    fn adc_current_mv(&mut self) -> Option<u32> {
        let mut a = 0.0;
        if self.load_en {
            a += 0.06;
        }
        if self.load_en && self.gps_en {
            a += 0.04;
        }
        if let Some(t) = self.ocxo_on_us {
            a += if self.now_us - t < 60_000_000 { 0.60 } else { 0.24 };
        }
        let lit = self.fpga.display_word().count_ones() as f64 * 4.0;
        a += lit * 0.004 * (1.0 - self.dac_code.unwrap_or(2048) as f64 / 4095.0 * 0.9);
        Some((a * 226.32) as u32)
    }

    fn gps_uart_attach(&mut self, baud: u32) -> Result<(), BusError> {
        self.uart_baud = Some(baud);
        Ok(())
    }

    fn gps_uart_detach(&mut self) {
        self.uart_baud = None;
        self.uart_buf.clear();
    }

    fn gps_uart_read(&mut self, buf: &mut [u8]) -> usize {
        let Some(b) = self.uart_baud else { return 0 };
        if self.gps_powered() {
            let out = self.rx.uart_out(b);
            self.uart_buf.extend(out);
        }
        let n = buf.len().min(self.uart_buf.len());
        buf[..n].copy_from_slice(&self.uart_buf[..n]);
        self.uart_buf.drain(..n);
        n
    }

    fn gps_uart_write(&mut self, data: &[u8]) -> Result<(), BusError> {
        match self.uart_baud {
            Some(b) if self.gps_powered() => {
                self.rx.uart_in(data, b);
                Ok(())
            }
            Some(_) => Ok(()),
            None => Err(BusError(-1)),
        }
    }

    fn gps_uart_flush(&mut self) {}

    fn gps_uart_errors(&self) -> u32 {
        self.uart_errors
    }

    fn fpga_transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError> {
        self.fpga.now_us = self.now_us;
        self.fpga.ocxo_running = self.ocxo_running_at(self.now_us);
        self.fpga.now_tick = self.tick_at_ns(self.now_us * 1000);
        self.fpga.spi(buf);
        Ok(())
    }

    fn fpga_load(&mut self, image: &[u8]) -> Result<LoadReport, LoadError> {
        // A real bitstream is validated; the placeholder is accepted as "sim gateware".
        if !image.is_empty() {
            ice40::validate(image)?;
        }
        self.loads += 1;
        self.fpga.configure(self.now_us);
        Ok(LoadReport { bytes: image.len(), crc32: ice40::crc32(image), cdone_wait_us: 0 })
    }

    fn fpga_hold_reset(&mut self) {
        self.fpga.unconfigure();
    }

    fn display_bus_enable(&mut self, on: bool) -> Result<(), BusError> {
        if on && !self.load_en {
            return Err(BusError(-2)); // would back-power +3V3_LOGIC
        }
        self.display_bus = on;
        Ok(())
    }

    fn display_i2c_write(&mut self, addr: u8, data: &[u8]) -> Result<(), BusError> {
        if !self.display_bus {
            return Err(BusError(-3));
        }
        match addr {
            oled::ADDR if !data.is_empty() => {
                if data[0] == 0x00 {
                    for &c in &data[1..] {
                        match c {
                            0xAF => self.oled_on = true,
                            0xAE => self.oled_on = false,
                            0xB0..=0xB7 => self.oled_page = (c & 7) as usize,
                            _ => {}
                        }
                    }
                } else if data[0] == 0x40 {
                    let p = self.oled_page;
                    let n = (data.len() - 1).min(128);
                    self.oled.buf[p * 128..p * 128 + n].copy_from_slice(&data[1..1 + n]);
                }
                Ok(())
            }
            crate::display::DAC_ADDR if data.len() == 2 => {
                self.dac_code = Some(((data[0] as u16 & 0x0F) << 8) | data[1] as u16);
                Ok(())
            }
            _ => Err(BusError(-4)),
        }
    }

    fn pps_isr(&self) -> (u32, u64) {
        self.pps_isr
    }

    fn trig_isr(&self) -> (u32, u64) {
        self.trig_isr
    }
}

impl SimBoard {
    fn stop_ocxo(&mut self) {
        // gateware: loss of the clock resets the timebase domain; TICK restarts at 0
        self.tick_base = 0;
        self.ocxo_on_us = None;
        self.fpga.timebase_reset();
    }
}
