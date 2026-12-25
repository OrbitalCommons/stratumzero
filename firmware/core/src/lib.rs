//! # stratumzero-core
//!
//! Target-independent logic for the StratumZero firmware.
//! `no_std` + `alloc`; no hardware access except through [`hal::Hal`] and
//! [`fpga::SpiTransport`]. Everything here is unit-tested on the host.
//!
//! | Module | Purpose |
//! |---|---|
//! | [`ubx`], [`m10`], [`gps`], [`nmea`] | Receiver protocol, startup profile, configuration transaction |
//! | [`gpstime`] | GPS/UTC/Unix/NTP conversions incl. explicit leap seconds |
//! | [`timemodel`] | PPS/OCXO discipline, tick <-> GPS mapping, host clock map |
//! | [`fpga`], [`ice40`] | Register ABI client, SRAM configuration loader |
//! | [`power`], [`pd`] | Bring-up state machine, HUSB238 decode, current telemetry |
//! | [`events`], [`session`] | FIFO/TIM-TM2 join, calibration sessions |
//! | [`ntp`] | NTP packet codec and server policy |
//! | [`display`], [`oled`] | LED brightness DAC, optical word, SSD1315 text |
//! | [`app`], [`api`] | Orchestrator and the JSON API |
//! | [`sim`] | Board/receiver/gateware models for tests, host simulator and emulator |
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod api;
pub mod app;
pub mod cal;
pub mod display;
pub mod events;
pub mod fpga;
pub mod gps;
pub mod gpstime;
pub mod hal;
pub mod ice40;
pub mod m10;
pub mod nmea;
pub mod ntp;
pub mod oled;
pub mod pd;
pub mod power;
pub mod ring;
pub mod session;
pub mod sim;
pub mod timemodel;
pub mod ubx;
