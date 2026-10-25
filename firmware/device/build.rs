//! Build script:
//! - ESP-IDF environment for esp-idf-sys (embuild);
//! - embeds the FPGA bitstream: `$SZ_BITSTREAM`, else `../../gateware/build/top.bin`
//!   (`build-bench/top.bin`, the INTERNAL_TICK image, with feature `bench`)
//!   (the gateware agent's output), else an empty placeholder. The firmware
//!   reports the placeholder and refuses to leave FPGA_SAFE on real hardware.
//!   Feature `require-bitstream` turns a missing bitstream into a build error.
//! - records the build time (used as the simulated GPS epoch in `sim` builds).
use std::path::PathBuf;

fn main() {
    embuild::espidf::sysenv::output();

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let gw = if std::env::var("CARGO_FEATURE_BENCH").is_ok() { "../../gateware/build-bench/top.bin" } else { "../../gateware/build/top.bin" };
    let candidates = [std::env::var("SZ_BITSTREAM").ok().map(PathBuf::from), Some(manifest.join(gw))];
    println!("cargo:rerun-if-env-changed=SZ_BITSTREAM");
    println!("cargo:rerun-if-changed={gw}");
    let mut found = None;
    for c in candidates.into_iter().flatten() {
        if c.is_file() {
            found = Some(c);
            break;
        }
    }
    let dst = out.join("top.bin");
    match &found {
        Some(p) => {
            std::fs::copy(p, &dst).expect("copy bitstream");
            println!("cargo:rustc-env=SZ_BITSTREAM_SOURCE={}", p.display());
            println!("cargo:warning=embedding FPGA bitstream {} ({} bytes)", p.display(), std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
        }
        None => {
            if std::env::var("CARGO_FEATURE_REQUIRE_BITSTREAM").is_ok() {
                panic!("feature require-bitstream: no {gw} and SZ_BITSTREAM unset");
            }
            std::fs::write(&dst, []).unwrap();
            println!("cargo:rustc-env=SZ_BITSTREAM_SOURCE=placeholder (none found)");
            println!("cargo:warning=no FPGA bitstream found: embedding an empty placeholder");
        }
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    println!("cargo:rustc-env=SZ_BUILD_UNIX={now}");
    let git = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|| "nogit".into());
    println!("cargo:rustc-env=SZ_GIT={git}");
    // Re-stamp when HEAD moves (commit, checkout, rebase); otherwise cargo caches this
    // build script and /api/status kept reporting an older commit (seen 2026-10-23).
    let git_path = |what: &str| {
        std::process::Command::new("git").args(["rev-parse", "--git-path", what]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    for p in [git_path("HEAD"), git_path("index")].into_iter().flatten() {
        println!("cargo:rerun-if-changed={p}");
    }
    if let Some(r) = std::process::Command::new("git").args(["symbolic-ref", "-q", "HEAD"]).output().ok().filter(|o| o.status.success()) {
        if let Some(p) = git_path(String::from_utf8_lossy(&r.stdout).trim()) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    println!("cargo:rerun-if-env-changed=SZ_WIFI_SSID");
    println!("cargo:rerun-if-env-changed=SZ_WIFI_PASS");
    println!("cargo:rerun-if-env-changed=SZ_WIFI_DELAY_S");
    println!("cargo:rerun-if-env-changed=SZ_OCXO_TIMEOUT_MS");
    println!("cargo:rerun-if-env-changed=SZ_DIAG_AUTOCYCLE");
    println!("cargo:rerun-if-env-changed=SZ_DIAG_AUTOPOWERON");
    println!("cargo:rerun-if-env-changed=SZ_DIAG_TOGGLE");
}
