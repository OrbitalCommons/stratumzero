//! sz-update: update a StratumZero over the network.
//!
//!   sz-update <device> <firmware.bin> [--calibration <file.json>]
//!   sz-update <device> --calibration <file.json>
//!   sz-update <device>                    show what the device is running
//!
//! `<device>` is an address or host name (`192.168.1.159`, `http://stratumzero.local`,
//! `host:8080`). The firmware file is the app image from a release
//! (`stratumzero-firmware-<version>.bin`); it contains its matching FPGA image.
//!
//! The device writes the image to its spare slot, verifies it and restarts. If the new
//! firmware never reaches the network, the device's bootloader goes back to the old one.
//! If `--calibration <file.json>` is given, the file is validated up-front and applied to
//! `/api/calibration` after the device restarts on the new firmware.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Size of one firmware slot on the device (`partitions_4mb.csv`: ota_0 / ota_1).
const SLOT_BYTES: usize = 0x1e_0000;
/// ESP application image magic byte, and the `esp_app_desc_t` magic at offset 32.
const IMAGE_MAGIC: u8 = 0xE9;
const APP_DESC_OFFSET: usize = 32;
const APP_DESC_MAGIC: u32 = 0xABCD_5432;
/// Every StratumZero firmware image carries this string followed by its version.
const MARKER: &[u8] = b"stratumzero-device ";

const USAGE: &str = "\
sz-update: update a StratumZero over the network

usage:
  sz-update <device> <firmware.bin> [options]   upload the firmware and wait for the restart
  sz-update <device> --calibration <file.json>  apply a per-unit calibration JSON file
  sz-update <device>                            show what the device is running

  <device>        address or host name, e.g. 192.168.1.159 or stratumzero.local:80
  <firmware.bin>  stratumzero-firmware-<version>.bin from a release

options:
  --calibration <file>  validate and apply per-unit calibration JSON via /api/calibration
  --force               upload even if the device already runs this version
  --no-wait             return after the upload instead of waiting for the restart
  --timeout <s>         how long to wait for the restart (default 90)
  -h, --help            this text
  -V, --version         version of this tool
";

#[derive(Debug)]
struct Fail(String);
type Res<T> = Result<T, Fail>;
fn fail<T>(msg: impl Into<String>) -> Res<T> {
    Err(Fail(msg.into()))
}

// ---------------------------------------------------------------- firmware image
#[derive(Debug, PartialEq)]
struct Image {
    /// e.g. "stratumzero-device 0.1.0+524c0ff"
    version: String,
    len: usize,
}

/// Check that `data` is a StratumZero app image and read its version string.
fn inspect_image(data: &[u8]) -> Res<Image> {
    const WRONG_FILE: &str = "this is the merged (full-flash) image. Use stratumzero-firmware-<version>.bin instead";
    // the merged image is the whole flash: padding, then the bootloader at 0x1000
    if data.len() > 0x1000 && data[0] == 0xFF && data[0x1000] == IMAGE_MAGIC {
        return fail(WRONG_FILE);
    }
    if data.len() < APP_DESC_OFFSET + 112 || data[0] != IMAGE_MAGIC {
        return fail("this is not an ESP32 firmware image (wrong file?)");
    }
    let magic = u32::from_le_bytes(data[APP_DESC_OFFSET..APP_DESC_OFFSET + 4].try_into().unwrap());
    if magic != APP_DESC_MAGIC {
        return fail(WRONG_FILE);
    }
    if data.len() > SLOT_BYTES {
        return fail(format!("the image is {} bytes; the device's firmware slot holds {SLOT_BYTES}", data.len()));
    }
    let Some(at) = data.windows(MARKER.len()).position(|w| w == MARKER) else {
        return fail("this image is not StratumZero firmware");
    };
    Ok(Image { version: read_version(&data[at..]), len: data.len() })
}

/// The version string starting at the marker: "stratumzero-device 1.2.3+<git hash>".
/// Current firmware ends it with a NUL. Older images run straight into the next string,
/// so there the hash is taken as git's usual seven digits.
fn read_version(s: &[u8]) -> String {
    let is_ver = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'+' || b == b'-';
    let mut end = MARKER.len();
    while end < s.len() && is_ver(s[end]) {
        end += 1;
    }
    if s.get(end) != Some(&0) {
        if let Some(plus) = s[MARKER.len()..end].iter().position(|&b| b == b'+') {
            end = end.min(MARKER.len() + plus + 1 + 7);
        }
    }
    String::from_utf8_lossy(&s[..end]).to_string()
}

/// Whether `firmware` (what a device reports it is running) is the firmware in `image`.
fn is_this_image(firmware: &str, image: &[u8]) -> bool {
    firmware.starts_with("stratumzero-device ") && image.windows(firmware.len()).any(|w| w == firmware.as_bytes())
}

// ---------------------------------------------------------------- minimal HTTP/1.1 client
struct Device {
    host: String,
    port: u16,
}

impl Device {
    /// Accepts `host`, `host:port`, `http://host[:port][/]`.
    fn parse(arg: &str) -> Res<Device> {
        let s = arg.trim();
        if s.starts_with("https://") {
            return fail("the device speaks plain http, not https");
        }
        let s = s.strip_prefix("http://").unwrap_or(s);
        let s = s.split('/').next().unwrap_or("");
        if s.is_empty() {
            return fail("no device address given");
        }
        match s.rsplit_once(':') {
            Some((h, p)) if !h.is_empty() && !h.contains(':') => match p.parse() {
                Ok(port) => Ok(Device { host: h.to_string(), port }),
                Err(_) => fail(format!("bad port in '{arg}'")),
            },
            _ => Ok(Device { host: s.to_string(), port: 80 }),
        }
    }

    fn connect(&self, timeout: Duration) -> std::io::Result<TcpStream> {
        let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "address did not resolve");
        for addr in (self.host.as_str(), self.port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(s) => return Ok(s),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// One request. The body, if any, is sent in chunks and `progress(sent)` is called
    /// after each. Returns (status, body). The response is read by Content-Length: the
    /// device leaves closing the connection to the client.
    fn request(
        &self,
        method: &str,
        path: &str,
        content_type: &str,
        body: &[u8],
        reply_timeout: Duration,
        mut progress: impl FnMut(usize),
    ) -> std::io::Result<(u16, String)> {
        let mut s = self.connect(Duration::from_secs(5))?;
        s.set_nodelay(true)?;
        s.set_write_timeout(Some(Duration::from_secs(30)))?;
        s.set_read_timeout(Some(reply_timeout))?;
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.host,
            body.len()
        );
        s.write_all(head.as_bytes())?;
        let mut sent = 0;
        for chunk in body.chunks(4096) {
            s.write_all(chunk)?;
            sent += chunk.len();
            progress(sent);
        }
        s.flush()?;
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string());
        let (head_end, len) = loop {
            let n = s.read(&mut tmp)?;
            if n == 0 {
                return Err(bad("the device closed the connection without answering"));
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..i]).to_string();
                let len = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok());
                break (i + 4, len);
            }
            if buf.len() > 16 * 1024 {
                return Err(bad("response header too long"));
            }
        };
        let status = String::from_utf8_lossy(&buf[..head_end]).split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or_else(|| bad("not an HTTP response"))?;
        match len {
            Some(len) => {
                while buf.len() < head_end + len {
                    let n = s.read(&mut tmp)?;
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
            }
            None => {
                let _ = s.read_to_end(&mut buf);
            }
        }
        Ok((status, String::from_utf8_lossy(&buf[head_end..]).to_string()))
    }

    fn get_json(&self, path: &str) -> Res<serde_json::Value> {
        let (status, body) =
            self.request("GET", path, "application/octet-stream", &[], Duration::from_secs(8), |_| {}).map_err(|e| Fail(format!("cannot reach the device at {}:{} ({e})", self.host, self.port)))?;
        if status != 200 {
            return fail(format!("{path} answered HTTP {status}: {}", body.trim()));
        }
        serde_json::from_str(&body).map_err(|_| Fail(format!("{path} did not return JSON. Is {} a StratumZero?", self.host)))
    }
}

// ---------------------------------------------------------------- per-unit calibration
const CAL_DELAY_FIELDS: &[(&str, i64, i64)] = &[
    ("ant_cable_delay_ns", -10_000, 10_000),
    ("led_ton_ns", -5_000, 13_000),
    ("led_toff_ns", -5_000, 13_000),
    ("trig_out_delay_ns", -10_000, 10_000),
    ("trig_in_delay_ns", -10_000, 50_000),
];
const CAL_STR_FIELDS: &[&str] = &["unit_serial", "measured_utc", "notes"];

#[derive(Debug, Clone, PartialEq)]
struct CalibrationPayload {
    body: serde_json::Map<String, serde_json::Value>,
}

/// Validate a per-unit calibration JSON string before touching the device.
fn parse_calibration_json(raw: &str, label: &str) -> Res<CalibrationPayload> {
    let val: serde_json::Value = serde_json::from_str(raw).map_err(|e| Fail(format!("invalid calibration JSON in {label}: {e}")))?;
    let Some(obj) = val.as_object() else {
        return fail(format!("calibration file {label} must contain a JSON object"));
    };
    let mut out = serde_json::Map::new();

    if let Some(sv) = obj.get("schema_version") {
        if sv.as_i64() != Some(1) {
            return fail(format!("calibration file {label} has unsupported schema_version {sv} (expected 1)"));
        }
        out.insert("schema_version".into(), serde_json::json!(1));
    }

    if let Some(src) = obj.get("source") {
        let Some(s) = src.as_str() else {
            return fail(format!("calibration file {label}: 'source' must be a string"));
        };
        if s != "measured" && s != "computed_default" {
            return fail(format!("calibration file {label}: invalid source '{s}' (expected 'measured' or 'computed_default')"));
        }
        out.insert("source".into(), serde_json::json!(s));
    }

    for &key in CAL_STR_FIELDS {
        if let Some(v) = obj.get(key) {
            let Some(s) = v.as_str() else {
                return fail(format!("calibration file {label}: '{key}' must be a string"));
            };
            out.insert(key.into(), serde_json::json!(s));
        }
    }

    let mut delay_count = 0usize;
    for &(key, lo, hi) in CAL_DELAY_FIELDS {
        if let Some(v) = obj.get(key) {
            let Some(n) = v.as_i64() else {
                return fail(format!("calibration file {label}: '{key}' must be an integer"));
            };
            if !(lo..=hi).contains(&n) {
                return fail(format!("calibration file {label}: '{key}'={n} out of range {lo}..={hi}"));
            }
            out.insert(key.into(), serde_json::json!(n));
            delay_count += 1;
        }
    }

    if delay_count == 0 && !CAL_STR_FIELDS.iter().any(|k| out.contains_key(*k)) {
        return fail(format!("calibration file {label} contains no recognized calibration fields"));
    }

    Ok(CalibrationPayload { body: out })
}

fn load_calibration(path: &str) -> Res<CalibrationPayload> {
    let raw = std::fs::read_to_string(path).map_err(|e| Fail(format!("cannot read calibration file {path}: {e}")))?;
    parse_calibration_json(&raw, path)
}

fn apply_calibration(dev: &Device, cal: &CalibrationPayload) -> Res<()> {
    let payload = serde_json::to_vec(&cal.body).map_err(|e| Fail(format!("cannot serialize calibration JSON: {e}")))?;
    let (status, body) = dev
        .request("POST", "/api/calibration", "application/json", &payload, Duration::from_secs(10), |_| {})
        .map_err(|e| Fail(format!("failed to apply calibration to {}:{} ({e})", dev.host, dev.port)))?;
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    if status != 200 {
        let why = reply.get("error").and_then(|v| v.as_str()).map(str::to_string).unwrap_or_else(|| format!("HTTP {status} {}", body.trim()));
        return fail(format!("the device refused the calibration: {why}"));
    }
    for &(key, _, _) in CAL_DELAY_FIELDS {
        if let Some(want) = cal.body.get(key).and_then(|v| v.as_i64()) {
            let got = reply.get(key).and_then(|v| v.as_i64());
            if got != Some(want) {
                return fail(format!("calibration verification mismatch for {key}: wanted {want}, device reported {got:?}"));
            }
        }
    }
    if reply.get("persisted").and_then(|v| v.as_bool()) == Some(false) {
        return fail("the device accepted calibration in RAM but did not persist it to NVS");
    }
    let serial = reply.get("unit_serial").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("(unset)");
    let ant = reply.get("ant_cable_delay_ns").and_then(|v| v.as_i64()).unwrap_or(0);
    let ton = reply.get("led_ton_ns").and_then(|v| v.as_i64()).unwrap_or(0);
    let toff = reply.get("led_toff_ns").and_then(|v| v.as_i64()).unwrap_or(0);
    let tout = reply.get("trig_out_delay_ns").and_then(|v| v.as_i64()).unwrap_or(0);
    let tin = reply.get("trig_in_delay_ns").and_then(|v| v.as_i64()).unwrap_or(0);
    println!("Calibration persisted (unit {serial}): ant={ant} ns, led={ton}/{toff} ns, trig_out={tout} ns, trig_in={tin} ns.");
    Ok(())
}

// ---------------------------------------------------------------- what the device reports
#[derive(Debug, Clone, PartialEq)]
struct Running {
    /// "stratumzero-device 0.1.0+524c0ff"
    firmware: String,
    /// "ota_0" / "ota_1"
    slot: String,
    /// The slot the next update will be written to.
    next_slot: String,
    /// "valid", "pending_verify", ...
    slot_state: String,
    state: String,
}

fn text(v: &serde_json::Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("?").to_string()
}

fn running(dev: &Device) -> Res<Running> {
    let ota = dev.get_json("/api/ota")?;
    if ota.get("running").is_none() {
        return fail(format!("{} answered, but not like a StratumZero", dev.host));
    }
    let status = dev.get_json("/api/status")?;
    Ok(Running { firmware: text(&status, "firmware"), slot: text(&ota, "running"), next_slot: text(&ota, "update"), slot_state: text(&ota, "running_state"), state: text(&status, "state") })
}

fn show(r: &Running) {
    println!("  firmware  {}", r.firmware);
    println!("  slot      {} ({})", r.slot, r.slot_state);
    println!("  state     {}", r.state);
}

// ---------------------------------------------------------------- the update
struct Options {
    force: bool,
    wait: bool,
    timeout: Duration,
    calibration: Option<CalibrationPayload>,
}

fn update(dev: &Device, data: &[u8], opt: &Options) -> Res<()> {
    if opt.calibration.is_some() && !opt.wait {
        return fail("--calibration cannot be combined with --no-wait (the device must finish restarting before calibration is applied)");
    }
    let image = inspect_image(data)?;
    println!("Image: {} ({} KB)", image.version, image.len / 1024);
    let before = running(dev)?;
    println!("Device {}:", dev.host);
    show(&before);
    if is_this_image(&before.firmware, data) && !opt.force {
        println!("The device already runs this version. Nothing to upload (use --force to upload anyway).");
        if let Some(cal) = &opt.calibration {
            apply_calibration(dev, cal)?;
        }
        return Ok(());
    }

    let mut last_pct = usize::MAX;
    let started = Instant::now();
    let (status, body) = dev
        .request("POST", "/api/ota", "application/octet-stream", data, Duration::from_secs(120), |sent| {
            let pct = sent * 100 / image.len;
            if pct != last_pct {
                last_pct = pct;
                eprint!("\rUploading  {pct:3} %  ");
                let _ = std::io::stderr().flush();
            }
        })
        .map_err(|e| Fail(format!("\nthe upload failed ({e}). The device keeps its current firmware; try again")))?;
    eprintln!();
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    if status != 200 || reply.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let why = reply.get("error").and_then(|v| v.as_str()).map(str::to_string).unwrap_or_else(|| format!("HTTP {status} {}", body.trim()));
        return fail(format!("the device refused the image: {why}"));
    }
    println!("Uploaded and verified by the device in {:.0} s. It is restarting.", started.elapsed().as_secs_f64());
    if !opt.wait {
        println!("Not waiting (--no-wait). Check later with: sz-update {}", dev.host);
        return Ok(());
    }

    // The device answers, then shuts its loads down and restarts: give it a moment so
    // the old firmware is not mistaken for the new one.
    std::thread::sleep(Duration::from_secs(2));
    let deadline = Instant::now() + opt.timeout;
    let mut seen = None;
    while Instant::now() < deadline {
        if let Ok(now) = running(dev) {
            if now.slot == before.next_slot {
                seen = Some(now);
                break;
            }
            seen = Some(now);
        }
        eprint!("\rWaiting for the device  {:2.0} s  ", (opt.timeout.as_secs_f64() - (deadline - Instant::now()).as_secs_f64()).max(0.0));
        let _ = std::io::stderr().flush();
        std::thread::sleep(Duration::from_secs(1));
    }
    eprintln!();
    match seen {
        Some(now) if now.slot == before.next_slot && is_this_image(&now.firmware, data) => {
            println!("Updated. Device {}:", dev.host);
            show(&now);
            if let Some(cal) = &opt.calibration {
                apply_calibration(dev, cal)?;
            }
            println!("Allow about 3 minutes for the oscillator to warm up before the time is valid.");
            Ok(())
        }
        Some(now) if now.slot == before.next_slot => fail(format!("the device restarted into slot {} but reports '{}', not '{}'", now.slot, now.firmware, image.version)),
        Some(now) => fail(format!("the device is back on its previous firmware ({}, slot {}). The new image did not start, and the device rolled back", now.firmware, now.slot)),
        None => fail(format!(
            "the device did not come back within {} s. If it changed network address, find it and run: sz-update <device>. If the new firmware cannot reach the network, power-cycle the device and it returns to the previous firmware",
            opt.timeout.as_secs()
        )),
    }
}

fn run(args: &[String]) -> Res<()> {
    let mut pos = Vec::new();
    let mut opt = Options { force: false, wait: true, timeout: Duration::from_secs(90), calibration: None };
    let mut cal_path: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("sz-update {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--calibration" => match it.next() {
                Some(p) => cal_path = Some(p.clone()),
                None => return fail("--calibration needs a path to a calibration JSON file"),
            },
            "--force" => opt.force = true,
            "--no-wait" => opt.wait = false,
            "--timeout" => match it.next().and_then(|v| v.parse().ok()) {
                Some(s) => opt.timeout = Duration::from_secs(s),
                None => return fail("--timeout needs a number of seconds"),
            },
            s if s.starts_with('-') => return fail(format!("unknown option {s}\n\n{USAGE}")),
            _ => pos.push(a.clone()),
        }
    }
    if let Some(path) = cal_path {
        opt.calibration = Some(load_calibration(&path)?);
    }
    match pos.as_slice() {
        [device] => {
            let dev = Device::parse(device)?;
            println!("Device {}:", dev.host);
            show(&running(&dev)?);
            if let Some(cal) = &opt.calibration {
                apply_calibration(&dev, cal)?;
            }
            Ok(())
        }
        [device, file] => {
            let dev = Device::parse(device)?;
            let data = std::fs::read(file).map_err(|e| Fail(format!("cannot read {file}: {e}")))?;
            update(&dev, &data, &opt)
        }
        _ => fail(USAGE),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(Fail(msg)) = run(&args) {
        eprintln!("sz-update: {msg}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn image(version: &str) -> Vec<u8> {
        let mut d = vec![0u8; 4096];
        d[0] = IMAGE_MAGIC;
        d[APP_DESC_OFFSET..APP_DESC_OFFSET + 4].copy_from_slice(&APP_DESC_MAGIC.to_le_bytes());
        let v = format!("stratumzero-device {version}\0");
        d[1000..1000 + v.len()].copy_from_slice(v.as_bytes());
        d
    }

    #[test]
    fn reads_the_version_and_rejects_other_files() {
        assert_eq!(inspect_image(&image("0.2.0+abc1234")).unwrap(), Image { version: "stratumzero-device 0.2.0+abc1234".into(), len: 4096 });
        assert!(inspect_image(b"hello").is_err());
        let mut merged = vec![0xFFu8; 0x2000];
        merged[0x1000] = IMAGE_MAGIC; // the whole flash: padding, then the bootloader
        assert!(inspect_image(&merged).unwrap_err().0.contains("merged"));
        // an older image has no NUL after the version: the next string follows directly
        let mut old = image("0.1.0+01a5cae");
        let at = 1000 + "stratumzero-device 0.1.0+01a5cae".len();
        old[at..at + 13].copy_from_slice(b"could not res");
        assert_eq!(inspect_image(&old).unwrap().version, "stratumzero-device 0.1.0+01a5cae");
        assert!(is_this_image("stratumzero-device 0.1.0+01a5cae", &old));
        assert!(!is_this_image("stratumzero-device 0.1.0+5644690", &old));
        let mut other = image("x");
        other[1000..1011].copy_from_slice(b"some-other-");
        assert!(inspect_image(&other).unwrap_err().0.contains("not StratumZero"));
        let mut big = image("0.2.0");
        big.resize(SLOT_BYTES + 1, 0);
        assert!(inspect_image(&big).unwrap_err().0.contains("slot"));
    }

    #[test]
    fn parses_device_addresses() {
        let d = Device::parse("192.168.1.159").unwrap();
        assert_eq!((d.host.as_str(), d.port), ("192.168.1.159", 80));
        let d = Device::parse("http://sz.local:8080/").unwrap();
        assert_eq!((d.host.as_str(), d.port), ("sz.local", 8080));
        assert!(Device::parse("https://x").is_err());
        assert!(Device::parse("host:notaport").is_err());
    }

    type SharedCal = Arc<Mutex<Option<serde_json::Value>>>;

    /// A stand-in device: answers /api/ota, /api/status, and /api/calibration.
    /// `accept` false makes it refuse /api/ota; `boots` false makes it roll back;
    /// `cal_ok` false makes /api/calibration answer HTTP 400.
    fn fake_device_ex(accept: bool, boots: bool, cal_ok: bool) -> (Device, Arc<Mutex<Vec<u8>>>, SharedCal) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(Vec::new()));
        let got2 = got.clone();
        let got_cal = Arc::new(Mutex::new(None));
        let got_cal2 = got_cal.clone();
        std::thread::spawn(move || {
            let mut updated = false;
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    let n = s.read(&mut tmp).unwrap();
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let len: usize = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().trim().parse().unwrap();
                while buf.len() < head_end + len {
                    let n = s.read(&mut tmp).unwrap();
                    buf.extend_from_slice(&tmp[..n]);
                }
                let (slot, next, fw) = if updated && boots { ("ota_1", "ota_0", "stratumzero-device 0.2.0+new") } else { ("ota_0", "ota_1", "stratumzero-device 0.1.0+old") };
                let (status, body) = if head.starts_with("GET /api/ota") {
                    (200, format!(r#"{{"running":"{slot}","update":"{next}","running_state":"valid","boot":"{slot}"}}"#))
                } else if head.starts_with("GET /api/status") {
                    (200, format!(r#"{{"firmware":"{fw}","state":"OCXO_WARMING"}}"#))
                } else if head.starts_with("POST /api/ota") && accept {
                    *got2.lock().unwrap() = buf[head_end..].to_vec();
                    updated = true;
                    (200, r#"{"ok":true,"bytes":4096,"rebooting":true}"#.to_string())
                } else if head.starts_with("POST /api/calibration") {
                    if cal_ok {
                        let req: serde_json::Value = serde_json::from_slice(&buf[head_end..]).unwrap();
                        *got_cal2.lock().unwrap() = Some(req.clone());
                        let mut resp = req.as_object().cloned().unwrap_or_default();
                        resp.insert("persisted".into(), serde_json::json!(true));
                        (200, serde_json::to_string(&resp).unwrap())
                    } else {
                        (400, r#"{"error":"led_ton_ns out of range"}"#.to_string())
                    }
                } else {
                    (422, r#"{"error":"image rejected by esp_ota_end: bad checksum"}"#.to_string())
                };
                // like the device: answer with a Content-Length and leave the socket open
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                std::thread::spawn(move || {
                    let _ = s.read(&mut [0u8; 16]);
                });
            }
        });
        (Device { host: "127.0.0.1".into(), port }, got, got_cal)
    }

    fn fake_device(accept: bool, boots: bool) -> (Device, Arc<Mutex<Vec<u8>>>) {
        let (dev, got, _) = fake_device_ex(accept, boots, true);
        (dev, got)
    }

    fn opts(secs: u64) -> Options {
        Options { force: false, wait: true, timeout: Duration::from_secs(secs), calibration: None }
    }

    fn sample_cal() -> CalibrationPayload {
        parse_calibration_json(
            r#"{
                "schema_version": 1,
                "source": "measured",
                "unit_serial": "SZ-A-0003",
                "ant_cable_delay_ns": 35,
                "led_ton_ns": 89,
                "led_toff_ns": 178,
                "trig_out_delay_ns": 19,
                "trig_in_delay_ns": 698
            }"#,
            "sample.json",
        )
        .unwrap()
    }

    #[test]
    fn uploads_the_whole_image_and_confirms_the_new_version() {
        let (dev, got) = fake_device(true, true);
        let img = image("0.2.0+new");
        update(&dev, &img, &opts(10)).unwrap();
        assert_eq!(*got.lock().unwrap(), img);
        // a second run finds the device already on this version and uploads nothing
        got.lock().unwrap().clear();
        update(&dev, &img, &opts(10)).unwrap();
        assert!(got.lock().unwrap().is_empty());
    }

    #[test]
    fn uploads_firmware_then_applies_calibration() {
        let (dev, got, got_cal) = fake_device_ex(true, true, true);
        let img = image("0.2.0+new");
        let mut o = opts(10);
        o.calibration = Some(sample_cal());
        update(&dev, &img, &o).unwrap();
        assert_eq!(*got.lock().unwrap(), img);
        let cal = got_cal.lock().unwrap().clone().expect("calibration was posted");
        assert_eq!(cal["unit_serial"], "SZ-A-0003");
        assert_eq!(cal["led_ton_ns"], 89);

        // Even when firmware is already current, calibration is still applied without re-uploading
        got.lock().unwrap().clear();
        *got_cal.lock().unwrap() = None;
        update(&dev, &img, &o).unwrap();
        assert!(got.lock().unwrap().is_empty());
        assert!(got_cal.lock().unwrap().is_some());
    }

    #[test]
    fn validates_calibration_json_and_rejects_bad_files() {
        assert!(parse_calibration_json("not json", "x.json").is_err());
        assert!(parse_calibration_json("{}", "empty.json").is_err());
        assert!(parse_calibration_json(r#"{"schema_version": 2, "led_ton_ns": 80}"#, "v2.json").is_err());
        assert!(parse_calibration_json(r#"{"source": "bogus", "led_ton_ns": 80}"#, "src.json").is_err());
        assert!(parse_calibration_json(r#"{"led_ton_ns": 99999}"#, "range.json").is_err());
        assert!(parse_calibration_json(r#"{"ant_cable_delay_ns": "35"}"#, "type.json").is_err());
        // Extra fields (e.g. from GET /api/calibration) are stripped cleanly
        let cal = parse_calibration_json(r#"{"ant_cable_delay_ns": 35, "persisted": true, "applied": {}}"#, "get.json").unwrap();
        assert_eq!(cal.body.len(), 1);
        assert_eq!(cal.body["ant_cable_delay_ns"], 35);
    }

    #[test]
    fn rejects_calibration_with_no_wait_before_uploading() {
        let (dev, got, got_cal) = fake_device_ex(true, true, true);
        let mut o = opts(5);
        o.wait = false;
        o.calibration = Some(sample_cal());
        let err = update(&dev, &image("0.2.0+new"), &o).unwrap_err();
        assert!(err.0.contains("--no-wait"), "{}", err.0);
        assert!(got.lock().unwrap().is_empty());
        assert!(got_cal.lock().unwrap().is_none());
    }

    #[test]
    fn reports_calibration_endpoint_errors() {
        let (dev, _, _) = fake_device_ex(true, true, false);
        let err = apply_calibration(&dev, &sample_cal()).unwrap_err();
        assert!(err.0.contains("led_ton_ns out of range"), "{}", err.0);
    }

    #[test]
    fn reports_the_devices_reason_when_it_refuses() {
        let (dev, _) = fake_device(false, true);
        let e = update(&dev, &image("0.2.0+new"), &opts(5)).unwrap_err();
        assert!(e.0.contains("bad checksum"), "{}", e.0);
    }

    #[test]
    fn notices_a_rollback() {
        let (dev, _) = fake_device(true, false);
        let e = update(&dev, &image("0.2.0+new"), &opts(4)).unwrap_err();
        assert!(e.0.contains("rolled back"), "{}", e.0);
    }

    #[test]
    fn says_so_when_nothing_answers() {
        let dev = Device { host: "127.0.0.1".into(), port: 1 };
        assert!(running(&dev).unwrap_err().0.contains("cannot reach"));
    }
}
