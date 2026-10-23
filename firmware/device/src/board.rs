//! ESP32-S2 carrier HAL (integration README pin contract), implemented on the
//! raw ESP-IDF C drivers so every pin state is explicit:
//!
//! | GPIO | Use | Configuration |
//! |---|---|---|
//! | 1 / 2 | OLED + DAC I2C SDA / SCL (I2C1) | hi-Z input until +3V3_LOGIC is up |
//! | 3 | eFuse current monitor, ADC1_CH2 | analog, no pulls |
//! | 4 / 5 / 6 | load / OCXO / GPS enables | latched low, then output |
//! | 7 / 8 | HUSB238 SDA / SCL (I2C0, read-only) | 100 kHz, external VBUS-divider pull-ups |
//! | 10-13 | FPGA CS / MOSI / SCK / MISO (FSPI) | runtime mode 0 1 MHz; loader mode 3 10 MHz |
//! | 35 | PPS diagnostic | input, **no pull** (never pull down), rising-edge ISR |
//! | 36 / 37 | FPGA CRESET_N / CDONE | output low at boot / input |
//! | 40 | conditioned trigger | input only, no pull, **never driven** |
//! | 42 | GPS RESET_N | open drain, released, no pull |
//! | 43 / 44 | UART1 TX / RX to GPS | 43 hi-Z until the GPS is powered |

use core::ffi::c_void;
use core::ptr;
use esp_idf_svc::sys::*;
use stratumzero_core::hal::{BusError, Hal};
use stratumzero_core::ice40::{self, Ice40Port, LoadError, LoadReport};
use std::sync::atomic::{AtomicU32, Ordering};

pub const PIN_OLED_SDA: i32 = 1;
pub const PIN_OLED_SCL: i32 = 2;
pub const PIN_ILM_ADC: i32 = 3;
pub const PIN_LOAD_EN: i32 = 4;
pub const PIN_OCXO_EN: i32 = 5;
pub const PIN_GPS_EN: i32 = 6;
pub const PIN_PD_SDA: i32 = 7;
pub const PIN_PD_SCL: i32 = 8;
pub const PIN_FPGA_CS: i32 = 10;
pub const PIN_FPGA_MOSI: i32 = 11;
pub const PIN_FPGA_SCK: i32 = 12;
pub const PIN_FPGA_MISO: i32 = 13;
pub const PIN_PPS: i32 = 35;
pub const PIN_CRESET: i32 = 36;
pub const PIN_CDONE: i32 = 37;
pub const PIN_TRIG_IN: i32 = 40;
pub const PIN_GPS_RESET: i32 = 42;
pub const PIN_GPS_TX: i32 = 43;
pub const PIN_GPS_RX: i32 = 44;

pub const SPI_RUNTIME_HZ: i32 = 1_000_000;
pub const SPI_LOAD_HZ: i32 = 10_000_000;
const SPI_HOST: spi_host_device_t = spi_host_device_t_SPI2_HOST;
const UART: uart_port_t = uart_port_t_UART_NUM_1;
const UART_RX_BUF: i32 = 8192;
const I2C_TIMEOUT_MS: i32 = 20;

static PPS_COUNT: AtomicU32 = AtomicU32::new(0);
/// Display bus (OLED + DAC) failures, last error code, and bus resets (GET /api/system).
pub static DISP_I2C_ERRORS: AtomicU32 = AtomicU32::new(0);
pub static DISP_I2C_LAST_ERR: AtomicU32 = AtomicU32::new(0);
pub static DISP_I2C_LAST_ADDR: AtomicU32 = AtomicU32::new(0);
static PPS_LAST_LO: AtomicU32 = AtomicU32::new(0);
static TRIG_COUNT: AtomicU32 = AtomicU32::new(0);
static TRIG_LAST_LO: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn pps_isr(_: *mut c_void) {
    PPS_LAST_LO.store(esp_timer_get_time() as u32, Ordering::Relaxed);
    PPS_COUNT.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn trig_isr(_: *mut c_void) {
    TRIG_LAST_LO.store(esp_timer_get_time() as u32, Ordering::Relaxed);
    TRIG_COUNT.fetch_add(1, Ordering::Relaxed);
}

fn err(e: esp_err_t) -> Result<(), BusError> {
    if e == ESP_OK {
        Ok(())
    } else {
        Err(BusError(e))
    }
}

fn gpio_cfg(pin: i32, mode: gpio_mode_t, intr: gpio_int_type_t) {
    let c = gpio_config_t { pin_bit_mask: 1u64 << pin, mode, pull_up_en: gpio_pullup_t_GPIO_PULLUP_DISABLE, pull_down_en: gpio_pulldown_t_GPIO_PULLDOWN_DISABLE, intr_type: intr };
    unsafe {
        gpio_config(&c);
    }
}

fn hi_z(pin: i32) {
    gpio_cfg(pin, gpio_mode_t_GPIO_MODE_INPUT, gpio_int_type_t_GPIO_INTR_DISABLE);
}

/// Drive low *before* enabling the output driver so no glitch high occurs.
fn output_low(pin: i32) {
    unsafe {
        gpio_set_level(pin, 0);
    }
    gpio_cfg(pin, gpio_mode_t_GPIO_MODE_OUTPUT, gpio_int_type_t_GPIO_INTR_DISABLE);
    unsafe {
        gpio_set_level(pin, 0);
    }
}

fn spi_device(mode: u8, hz: i32, cs: i32, half_duplex: bool) -> Result<spi_device_handle_t, BusError> {
    let cfg = spi_device_interface_config_t {
        mode,
        clock_speed_hz: hz,
        spics_io_num: cs,
        queue_size: 1,
        flags: if half_duplex { SPI_DEVICE_HALFDUPLEX } else { 0 },
        ..Default::default()
    };
    let mut h: spi_device_handle_t = ptr::null_mut();
    err(unsafe { spi_bus_add_device(SPI_HOST, &cfg, &mut h) })?;
    Ok(h)
}

struct I2cBus {
    bus: i2c_master_bus_handle_t,
    devs: Vec<(u8, i2c_master_dev_handle_t)>,
}

impl I2cBus {
    fn new(port: i32, sda: i32, scl: i32, addrs: &[u8]) -> Result<Self, BusError> {
        let mut cfg: i2c_master_bus_config_t = Default::default();
        cfg.i2c_port = port;
        cfg.sda_io_num = sda;
        cfg.scl_io_num = scl;
        cfg.__bindgen_anon_1.clk_source = soc_periph_i2c_clk_src_t_I2C_CLK_SRC_DEFAULT;
        cfg.glitch_ignore_cnt = 7;
        // external pull-ups only (flags left zero: internal pull-ups disabled)
        let mut bus: i2c_master_bus_handle_t = ptr::null_mut();
        err(unsafe { i2c_new_master_bus(&cfg, &mut bus) })?;
        let mut devs = Vec::new();
        for &a in addrs {
            let dc = i2c_device_config_t { dev_addr_length: i2c_addr_bit_len_t_I2C_ADDR_BIT_LEN_7, device_address: a as u16, scl_speed_hz: 100_000, ..Default::default() };
            let mut d: i2c_master_dev_handle_t = ptr::null_mut();
            err(unsafe { i2c_master_bus_add_device(bus, &dc, &mut d) })?;
            devs.push((a, d));
        }
        Ok(I2cBus { bus, devs })
    }

    fn dev(&self, a: u8) -> Option<i2c_master_dev_handle_t> {
        self.devs.iter().find(|(x, _)| *x == a).map(|(_, d)| *d)
    }

    fn delete(self) {
        unsafe {
            for (_, d) in self.devs {
                i2c_master_bus_rm_device(d);
            }
            i2c_del_master_bus(self.bus);
        }
    }
}

pub struct EspBoard {
    spi_rt: spi_device_handle_t,
    pd: Option<I2cBus>,
    disp: Option<I2cBus>,
    adc: adc_oneshot_unit_handle_t,
    adc_cali: adc_cali_handle_t,
    uart_on: bool,
    tx: Vec<u8>,
}

// The board is owned by the control-loop thread only.
unsafe impl Send for EspBoard {}

impl EspBoard {
    /// BOOT_SAFE pin setup. Called first thing in `main`.
    pub fn new() -> Self {
        // switched-load enables: latched low before becoming outputs
        for p in [PIN_LOAD_EN, PIN_OCXO_EN, PIN_GPS_EN] {
            output_low(p);
        }
        // FPGA held in configuration reset
        output_low(PIN_CRESET);
        hi_z(PIN_CDONE);
        // GPS: TX/RX hi-Z (the ROM leaves GPIO43 as U0TXD driving high; release it now)
        hi_z(PIN_GPS_TX);
        hi_z(PIN_GPS_RX);
        // RESET_N released: open drain, level 1 = not driven
        unsafe {
            gpio_set_level(PIN_GPS_RESET, 1);
        }
        gpio_cfg(PIN_GPS_RESET, gpio_mode_t_GPIO_MODE_INPUT_OUTPUT_OD, gpio_int_type_t_GPIO_INTR_DISABLE);
        unsafe {
            gpio_set_level(PIN_GPS_RESET, 1);
        }
        // OLED/DAC bus hi-Z while +3V3_LOGIC is off (no back-powering)
        hi_z(PIN_OLED_SDA);
        hi_z(PIN_OLED_SCL);
        hi_z(PIN_ILM_ADC);
        // PPS and trigger diagnostics: inputs without pulls, rising-edge ISRs
        gpio_cfg(PIN_PPS, gpio_mode_t_GPIO_MODE_INPUT, gpio_int_type_t_GPIO_INTR_POSEDGE);
        gpio_cfg(PIN_TRIG_IN, gpio_mode_t_GPIO_MODE_INPUT, gpio_int_type_t_GPIO_INTR_POSEDGE);
        unsafe {
            gpio_install_isr_service(0);
            gpio_isr_handler_add(PIN_PPS, Some(pps_isr), ptr::null_mut());
            gpio_isr_handler_add(PIN_TRIG_IN, Some(trig_isr), ptr::null_mut());
        }
        // FPGA SPI bus (FSPI IOMUX pins), DMA for FIFO bursts and bitstream chunks
        let mut bus: spi_bus_config_t = Default::default();
        bus.__bindgen_anon_1.mosi_io_num = PIN_FPGA_MOSI;
        bus.__bindgen_anon_2.miso_io_num = PIN_FPGA_MISO;
        bus.sclk_io_num = PIN_FPGA_SCK;
        bus.__bindgen_anon_3.quadwp_io_num = -1;
        bus.__bindgen_anon_4.quadhd_io_num = -1;
        bus.data4_io_num = -1;
        bus.data5_io_num = -1;
        bus.data6_io_num = -1;
        bus.data7_io_num = -1;
        bus.max_transfer_sz = (ice40::CHUNK + 64) as i32;
        bus.flags = SPICOMMON_BUSFLAG_MASTER;
        let e = unsafe { spi_bus_initialize(SPI_HOST, &bus, spi_common_dma_t_SPI_DMA_CH_AUTO) };
        if e != ESP_OK {
            log::error!("spi_bus_initialize failed: {e}");
        }
        // CS idles high (manual GPIO until the runtime device claims it)
        unsafe {
            gpio_set_level(PIN_FPGA_CS, 1);
        }
        gpio_cfg(PIN_FPGA_CS, gpio_mode_t_GPIO_MODE_OUTPUT, gpio_int_type_t_GPIO_INTR_DISABLE);
        unsafe {
            gpio_set_level(PIN_FPGA_CS, 1);
        }

        // HUSB238 status bus (always-on VBUS-divider pull-ups)
        let pd = I2cBus::new(0, PIN_PD_SDA, PIN_PD_SCL, &[stratumzero_core::pd::I2C_ADDR]).map_err(|e| log::error!("PD I2C init: {e:?}")).ok();

        // ADC1_CH2 for the eFuse current mirror (~0..0.6 V): 2.5 dB attenuation
        let mut adc: adc_oneshot_unit_handle_t = ptr::null_mut();
        let ucfg = adc_oneshot_unit_init_cfg_t { unit_id: adc_unit_t_ADC_UNIT_1, ..Default::default() };
        let mut adc_cali: adc_cali_handle_t = ptr::null_mut();
        unsafe {
            if adc_oneshot_new_unit(&ucfg, &mut adc) == ESP_OK {
                let cc = adc_oneshot_chan_cfg_t { atten: adc_atten_t_ADC_ATTEN_DB_2_5, bitwidth: adc_bitwidth_t_ADC_BITWIDTH_DEFAULT };
                adc_oneshot_config_channel(adc, adc_channel_t_ADC_CHANNEL_2, &cc);
                let cal = adc_cali_line_fitting_config_t { unit_id: adc_unit_t_ADC_UNIT_1, atten: adc_atten_t_ADC_ATTEN_DB_2_5, bitwidth: adc_bitwidth_t_ADC_BITWIDTH_DEFAULT };
                if adc_cali_create_scheme_line_fitting(&cal, &mut adc_cali) != ESP_OK {
                    log::warn!("ADC calibration scheme unavailable: raw readings");
                    adc_cali = ptr::null_mut();
                }
            } else {
                log::error!("ADC init failed");
                adc = ptr::null_mut();
            }
        }
        let mut b = EspBoard { spi_rt: ptr::null_mut(), pd, disp: None, adc, adc_cali, uart_on: false, tx: Vec::with_capacity(1024) };
        b.attach_runtime_spi();
        b
    }

    fn attach_runtime_spi(&mut self) {
        if self.spi_rt.is_null() {
            match spi_device(0, SPI_RUNTIME_HZ, PIN_FPGA_CS, false) {
                Ok(h) => self.spi_rt = h,
                Err(e) => log::error!("runtime SPI device: {e:?}"),
            }
        }
    }

    fn detach_runtime_spi(&mut self) {
        if !self.spi_rt.is_null() {
            unsafe {
                spi_bus_remove_device(self.spi_rt);
            }
            self.spi_rt = ptr::null_mut();
        }
    }
}

/// Configuration port: SPI mode 3, manual CS on GPIO10.
struct LoaderPort {
    dev: spi_device_handle_t,
    buf: Vec<u8>,
}

impl Ice40Port for LoaderPort {
    fn set_creset(&mut self, high: bool) {
        unsafe {
            gpio_set_level(PIN_CRESET, high as u32);
        }
    }
    fn set_cs(&mut self, high: bool) {
        unsafe {
            gpio_set_level(PIN_FPGA_CS, high as u32);
        }
    }
    fn cdone(&mut self) -> bool {
        unsafe { gpio_get_level(PIN_CDONE) != 0 }
    }
    fn spi_write(&mut self, data: &[u8]) -> Result<(), BusError> {
        for chunk in data.chunks(ice40::CHUNK) {
            // copy from flash-mapped rodata into DMA-capable RAM
            self.buf.clear();
            self.buf.extend_from_slice(chunk);
            let mut t: spi_transaction_t = Default::default();
            t.length = chunk.len() * 8;
            t.__bindgen_anon_1.tx_buffer = self.buf.as_ptr() as *const c_void;
            err(unsafe { spi_device_polling_transmit(self.dev, &mut t) })?;
        }
        Ok(())
    }
    fn delay_us(&mut self, us: u32) {
        unsafe {
            esp_rom_delay_us(us);
        }
    }
}

impl Hal for EspBoard {
    fn now_us(&self) -> u64 {
        unsafe { esp_timer_get_time() as u64 }
    }

    fn set_load_enable(&mut self, on: bool) {
        unsafe {
            gpio_set_level(PIN_LOAD_EN, on as u32);
        }
    }
    fn set_gps_enable(&mut self, on: bool) {
        unsafe {
            gpio_set_level(PIN_GPS_EN, on as u32);
        }
    }
    fn set_ocxo_enable(&mut self, on: bool) {
        unsafe {
            gpio_set_level(PIN_OCXO_EN, on as u32);
        }
    }
    fn set_gps_reset(&mut self, asserted: bool) {
        // open drain: 0 pulls RESET_N low, 1 releases (never driven high)
        unsafe {
            gpio_set_level(PIN_GPS_RESET, (!asserted) as u32);
        }
    }

    fn pd_read(&mut self, reg: u8) -> Result<u8, BusError> {
        let dev = self.pd.as_ref().and_then(|b| b.dev(stratumzero_core::pd::I2C_ADDR)).ok_or(BusError(ESP_ERR_INVALID_STATE))?;
        let mut v = [0u8; 1];
        err(unsafe { i2c_master_transmit_receive(dev, &reg, 1, v.as_mut_ptr(), 1, I2C_TIMEOUT_MS) })?;
        Ok(v[0])
    }

    fn adc_current_mv(&mut self) -> Option<u32> {
        if self.adc.is_null() {
            return None;
        }
        let mut sum = 0i32;
        for _ in 0..4 {
            let mut raw = 0i32;
            if unsafe { adc_oneshot_read(self.adc, adc_channel_t_ADC_CHANNEL_2, &mut raw) } != ESP_OK {
                return None;
            }
            sum += raw;
        }
        let raw = sum / 4;
        if self.adc_cali.is_null() {
            // uncalibrated fallback: 13-bit full scale ~1050 mV at 2.5 dB
            return Some((raw as u32 * 1050) / 8191);
        }
        let mut mv = 0i32;
        unsafe { adc_cali_raw_to_voltage(self.adc_cali, raw, &mut mv) };
        Some(mv.max(0) as u32)
    }

    fn gps_uart_attach(&mut self, baud: u32) -> Result<(), BusError> {
        if self.uart_on {
            return err(unsafe { uart_set_baudrate(UART, baud) });
        }
        let cfg = uart_config_t {
            baud_rate: baud as i32,
            data_bits: uart_word_length_t_UART_DATA_8_BITS,
            parity: uart_parity_t_UART_PARITY_DISABLE,
            stop_bits: uart_stop_bits_t_UART_STOP_BITS_1,
            flow_ctrl: uart_hw_flowcontrol_t_UART_HW_FLOWCTRL_DISABLE,
            __bindgen_anon_1: uart_config_t__bindgen_ty_1 { source_clk: soc_periph_uart_clk_src_legacy_t_UART_SCLK_DEFAULT },
            ..Default::default()
        };
        unsafe {
            err(uart_driver_install(UART, UART_RX_BUF, 0, 0, ptr::null_mut(), 0))?;
            err(uart_param_config(UART, &cfg))?;
            err(uart_set_pin(UART, PIN_GPS_TX, PIN_GPS_RX, -1, -1))?;
            // RX: no internal pull (the receiver drives its TX)
            gpio_set_pull_mode(PIN_GPS_RX, gpio_pull_mode_t_GPIO_FLOATING);
        }
        self.uart_on = true;
        Ok(())
    }

    fn gps_uart_detach(&mut self) {
        if self.uart_on {
            unsafe {
                uart_wait_tx_done(UART, 20);
                uart_driver_delete(UART);
            }
            self.uart_on = false;
        }
        hi_z(PIN_GPS_TX);
        hi_z(PIN_GPS_RX);
    }

    fn gps_uart_read(&mut self, buf: &mut [u8]) -> usize {
        if !self.uart_on {
            return 0;
        }
        let n = unsafe { uart_read_bytes(UART, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, 0) };
        n.max(0) as usize
    }

    fn gps_uart_write(&mut self, data: &[u8]) -> Result<(), BusError> {
        if !self.uart_on {
            return Err(BusError(ESP_ERR_INVALID_STATE));
        }
        let n = unsafe { uart_write_bytes(UART, data.as_ptr() as *const c_void, data.len()) };
        if n as usize == data.len() {
            Ok(())
        } else {
            Err(BusError(ESP_FAIL))
        }
    }

    fn gps_uart_flush(&mut self) {
        if self.uart_on {
            // 64 bytes at 38400 baud ~ 17 ms; bounded wait
            unsafe {
                uart_wait_tx_done(UART, 50);
            }
        }
    }

    fn fpga_transfer(&mut self, buf: &mut [u8]) -> Result<(), BusError> {
        if self.spi_rt.is_null() {
            return Err(BusError(ESP_ERR_INVALID_STATE));
        }
        self.tx.clear();
        self.tx.extend_from_slice(buf);
        let mut t: spi_transaction_t = Default::default();
        t.length = buf.len() * 8;
        t.__bindgen_anon_1.tx_buffer = self.tx.as_ptr() as *const c_void;
        t.__bindgen_anon_2.rx_buffer = buf.as_mut_ptr() as *mut c_void;
        err(unsafe { spi_device_polling_transmit(self.spi_rt, &mut t) })
    }

    fn fpga_load(&mut self, image: &[u8]) -> Result<LoadReport, LoadError> {
        ice40::validate(image)?;
        // hold the application-level lock implicitly: only this thread uses SPI
        self.detach_runtime_spi();
        unsafe {
            gpio_set_level(PIN_FPGA_CS, 1);
        }
        gpio_cfg(PIN_FPGA_CS, gpio_mode_t_GPIO_MODE_OUTPUT, gpio_int_type_t_GPIO_INTR_DISABLE);
        let dev = match spi_device(3, SPI_LOAD_HZ, -1, true) {
            Ok(d) => d,
            Err(e) => {
                self.attach_runtime_spi();
                return Err(LoadError::Spi { code: e.0, offset: 0 });
            }
        };
        let mut port = LoaderPort { dev, buf: Vec::with_capacity(ice40::CHUNK) };
        let r = ice40::load(&mut port, image);
        unsafe {
            spi_bus_remove_device(dev);
        }
        self.attach_runtime_spi();
        r
    }

    fn fpga_hold_reset(&mut self) {
        unsafe {
            gpio_set_level(PIN_CRESET, 0);
        }
    }

    fn display_bus_enable(&mut self, on: bool) -> Result<(), BusError> {
        if on {
            if self.disp.is_none() {
                self.disp = Some(I2cBus::new(1, PIN_OLED_SDA, PIN_OLED_SCL, &[stratumzero_core::oled::ADDR, stratumzero_core::display::DAC_ADDR])?);
            }
        } else {
            if let Some(b) = self.disp.take() {
                b.delete();
            }
            hi_z(PIN_OLED_SDA);
            hi_z(PIN_OLED_SCL);
        }
        Ok(())
    }

    fn display_i2c_write(&mut self, addr: u8, data: &[u8]) -> Result<(), BusError> {
        let bus = self.disp.as_ref().ok_or(BusError(ESP_ERR_INVALID_STATE))?;
        let dev = bus.dev(addr).ok_or(BusError(ESP_ERR_INVALID_STATE))?;
        // ~90 us/byte at 100 kHz: a 129-byte OLED page needs ~12 ms, too close to a flat 20 ms
        let timeout = I2C_TIMEOUT_MS + (data.len() as i32) / 8;
        let r = err(unsafe { i2c_master_transmit(dev, data.as_ptr(), data.len(), timeout) });
        if let Err(BusError(code)) = r {
            DISP_I2C_ERRORS.fetch_add(1, Ordering::Relaxed);
            DISP_I2C_LAST_ERR.store(code as u32, Ordering::Relaxed);
            DISP_I2C_LAST_ADDR.store(addr as u32, Ordering::Relaxed);
        }
        r
    }

    fn pps_isr(&self) -> (u32, u64) {
        isr_snapshot(&PPS_COUNT, &PPS_LAST_LO, self.now_us())
    }

    fn trig_isr(&self) -> (u32, u64) {
        isr_snapshot(&TRIG_COUNT, &TRIG_LAST_LO, self.now_us())
    }
}

/// Rebuild a 64-bit µs stamp from the ISR's low 32 bits (valid for edges
/// less than ~71 minutes old).
fn isr_snapshot(count: &AtomicU32, lo: &AtomicU32, now: u64) -> (u32, u64) {
    let c = count.load(Ordering::Relaxed);
    if c == 0 {
        return (0, 0);
    }
    let l = lo.load(Ordering::Relaxed) as u64;
    let mut t = (now & !0xFFFF_FFFF) | l;
    if t > now {
        t = t.wrapping_sub(1 << 32);
    }
    (c, t)
}
