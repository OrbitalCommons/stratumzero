//! Every OLED screen the firmware can show, for the user manual.
//!
//! Steps the real application against the simulated board on virtual time (no wall
//! clock, so the output is reproducible) and writes each screen as 64 lines of
//! `.`/`#` to `<out>/<name>.txt`. `tools/docs/oled_png.py` turns those into images.
//!
//! cargo run --release -p stratumzero-sim --bin oled_gallery -- docs/img/manual/oled

use std::path::Path;
use stratumzero_core::app::{App, AppConfig};
use stratumzero_core::display::OledMode;
use stratumzero_core::hal::Hal;
use stratumzero_core::oled::PAGES;
use stratumzero_core::power::{Fault, State};
use stratumzero_core::sim::{SimBoard, SimConfig};

fn save(dir: &Path, name: &str, app: &App, now_us: u64) {
    let fb = app.render_oled(now_us);
    let mut s = String::new();
    for r in 0..PAGES {
        s.push_str(&fb.row_ascii(r));
    }
    std::fs::write(dir.join(format!("{name}.txt")), s).expect("write screen");
    println!("{name:<28} {:?}", app.seq.state);
}

fn run(app: &mut App, board: &mut SimBoard, until_us: u64) {
    let mut t = board.now_us();
    while t < until_us {
        t += 10_000;
        board.advance(t);
        app.poll(board);
    }
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "oled-gallery".into());
    let dir = Path::new(&out);
    std::fs::create_dir_all(dir).expect("create output directory");

    // the device's own settings: 3-minute warm-up, not labelled as simulated
    let mut app = App::new(AppConfig::default());
    app.net_line = "IP 192.168.1.159".into();
    let mut board = SimBoard::new(SimConfig { gps_acquire_ms: 30_000, ..Default::default() });
    app.init(&mut board);

    // --- start-up: warm-up with an ETA, on both rotating second rows
    let mut t = 0u64;
    while app.seq.state != State::OcxoWarming {
        t += 100_000;
        run(&mut app, &mut board, t);
    }
    run(&mut app, &mut board, t + 62_000_000);
    save(dir, "warmup-1", &app, board.now_us());
    save(dir, "warmup-2", &app, board.now_us() + 3_000_000);
    app.display.oled_mode = OledMode::Stack;
    save(dir, "stack-no-time", &app, board.now_us());
    app.display.oled_mode = OledMode::Clock;

    // --- RUN: the clock, and each pair of rotating status rows
    while app.seq.state != State::Run {
        t = board.now_us() + 500_000;
        run(&mut app, &mut board, t);
    }
    let settle = board.now_us() + 20_000_000;
    run(&mut app, &mut board, settle);
    let now = board.now_us();
    for page in 0..4u64 {
        // rows change every 3 s; find the start of the next rotation step
        let at = (now / 3_000_000 + 1 + page) * 3_000_000 + 500_000;
        run(&mut app, &mut board, at);
        save(dir, &format!("clock-{}", page + 1), &app, board.now_us());
    }

    // --- the stack mode
    app.display.oled_mode = OledMode::Stack;
    save(dir, "stack", &app, board.now_us());

    // --- a fault, in both modes (the sequencer state is set directly: the picture is the point)
    app.seq.state = State::Fault;
    app.seq.fault = Some(Fault::OcxoNoClock);
    app.seq.blocked = Some("fault latched: loads off");
    save(dir, "stack-fault", &app, board.now_us());
    app.display.oled_mode = OledMode::Clock;
    save(dir, "clock-fault", &app, board.now_us());
}
