//! std services shared by the ESP32-S2 firmware and the host simulator:
//!
//! - [`runtime`]: the 10 ms control loop owning the [`stratumzero_core::hal::Hal`];
//! - [`http`]: a small HTTP/1.1 server (thread per connection, bounded) serving
//!   the embedded web UI, the JSON API, long-polls and Server-Sent Events;
//! - [`ntp`]: the UDP NTP server.
//!
//! The same code runs on ESP-IDF (lwIP sockets + pthreads) and on Linux.

pub mod http;
pub mod ntp;
pub mod runtime;

use stratumzero_core::app::App;
use std::sync::{Condvar, Mutex};

/// Shared application state plus a condition variable signalled whenever
/// `App::data_seq` changes (new events, time marks or state transitions).
pub struct Shared {
    pub app: Mutex<App>,
    pub changed: Condvar,
    /// Monotonic microseconds, same clock as `Hal::now_us`.
    pub now_us: fn() -> u64,
}

impl Shared {
    pub fn new(app: App, now_us: fn() -> u64) -> Self {
        Shared { app: Mutex::new(app), changed: Condvar::new(), now_us }
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, App> {
        // a panic while holding the lock must not wedge the API
        self.app.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The single-page web UI (no external resources).
pub const INDEX_HTML: &str = include_str!("../assets/index.html");
