//! Steady-state allocation checks: after warm-up, the hot paths that run every
//! poll / refresh on the ESP32-S2 must not touch the heap (2026-10-23 heap work).
//! A counting global allocator measures allocations made by this thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use stratumzero_core::oled::Framebuffer;
use stratumzero_core::ubx::{self, Packet, Parser};

struct Counting;
thread_local! { static ALLOCS: Cell<u64> = const { Cell::new(0) }; }
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn allocs() -> u64 {
    ALLOCS.with(|c| c.get())
}

/// One UART poll's worth: NAV-PVT (92 B) + NAV-TIMEGPS (16) + TIM-TP (16) + TIM-TM2 (28) + NMEA.
fn batch() -> Vec<u8> {
    let mut b = Vec::new();
    for (c, i, n) in [(ubx::class::NAV, ubx::id::NAV_PVT, 92), (ubx::class::NAV, ubx::id::NAV_TIMEGPS, 16), (ubx::class::TIM, 0x01, 16), (ubx::class::TIM, 0x03, 28)] {
        b.extend(ubx::encode(c, i, &vec![0x5a; n]));
    }
    b.extend_from_slice(b"$GPGGA,000000.00,,,,,0,00,99.99,,,,,,*48\r\n");
    b
}

#[test]
fn ubx_batch_after_warmup_allocates_nothing() {
    let data = batch();
    let mut p = Parser::new();
    let mut pkts: Vec<Packet> = Vec::with_capacity(16);
    let run = |p: &mut Parser, pkts: &mut Vec<Packet>| {
        pkts.clear();
        p.push_slice(&data, pkts);
        let n = pkts.len();
        for pk in pkts.drain(..) {
            match pk {
                Packet::Ubx(f) => p.recycle(f),
                Packet::Nmea(s) => p.recycle_nmea(s),
            }
        }
        n
    };
    // warm-up: buffers get created and grown once
    assert_eq!(run(&mut p, &mut pkts), 5);
    assert_eq!(run(&mut p, &mut pkts), 5);
    let before = allocs();
    for _ in 0..50 {
        assert_eq!(run(&mut p, &mut pkts), 5);
    }
    assert_eq!(allocs() - before, 0, "UBX/NMEA framing allocated in steady state");
}

#[test]
fn oled_transactions_allocate_nothing() {
    let mut fb = Framebuffer::default();
    fb.text(0, 0, "2026-10-23 20:55:17");
    let before = allocs();
    let mut n = 0;
    for _ in 0..20 {
        fb.for_each_write(|w| {
            n += w.len();
            true
        });
        stratumzero_core::oled::with_command(&stratumzero_core::oled::INIT, |c| n += c.len());
    }
    assert!(n > 0);
    assert_eq!(allocs() - before, 0, "OLED transaction building allocated");
}

#[test]
fn log_line_allocates_nothing() {
    use std::fmt::Write as _;
    let before = allocs();
    for k in 0..100 {
        let mut l = stratumzero_core::app::LogLine::new();
        let _ = write!(l, "{:>10.3} GPS configured: {} items", k as f64 * 0.01, k);
        assert!(!l.as_str().is_empty());
    }
    assert_eq!(allocs() - before, 0, "LogLine formatting allocated");
}

#[test]
fn pps_anchors_allocate_nothing() {
    use stratumzero_core::timemodel::TimeModel;
    let mut m = TimeModel::new(10_000_000);
    let before = allocs();
    for k in 0..200u32 {
        m.on_pps(k, k as u64 * 10_000_000);
    }
    assert_eq!(allocs() - before, 0, "TimeModel::on_pps must not allocate after construction");
}
