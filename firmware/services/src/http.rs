//! Minimal HTTP/1.1 server: a fixed pool of worker threads spawned at startup,
//! `Connection: close`, request bodies up to 8 KiB. Routes:
//!
//! - `GET /` — the embedded web UI;
//! - `GET /api/stream[?since=N&events=1]` — Server-Sent Events (time marks,
//!   optionally all FPGA records), keep-alive comments every 15 s;
//! - other `/api/*` — [`stratumzero_core::api::handle`], with long-poll support;
//! - device-specific endpoints through an [`Extra`] hook (Wi-Fi provisioning,
//!   reboot);
//! - `POST /api/ota` streamed to an [`Upload`] hook (no 8 KiB limit, never buffered).

use crate::{Shared, INDEX_HTML};
use stratumzero_core::api::{self, Outcome, Request, Response};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Device-specific handler: `(method, path, body) -> Some(response)` if handled.
pub type Extra = Arc<dyn Fn(&str, &str, &[u8]) -> Option<Response> + Send + Sync>;

/// Streaming body handler for `POST /api/ota`: `(content_length, body) -> response`.
/// The body reader yields exactly `content_length` bytes.
pub type Upload = Arc<dyn Fn(usize, &mut dyn Read) -> Response + Send + Sync>;

pub const UPLOAD_PATH: &str = "/api/ota";

/// Called with `Some(n)` right before worker `n` is spawned and `None` right after, so a
/// platform can name the native task (ESP-IDF: ThreadSpawnConfiguration).
pub type NameWorker = Arc<dyn Fn(Option<usize>) + Send + Sync>;


#[derive(Clone)]
pub struct Config {
    pub port: u16,
    pub max_connections: usize,
    /// Accepted connections allowed to wait for a free worker before the accept loop
    /// answers 503 (a browser fires several requests at once).
    pub queue: usize,
    pub max_streams: usize,
    pub thread_stack: usize,
    pub extra: Option<Extra>,
    pub upload: Option<Upload>,
    pub name_worker: Option<NameWorker>,
}

impl Default for Config {
    fn default() -> Self {
        Config { port: 80, max_connections: 4, queue: 4, max_streams: 2, thread_stack: 16 * 1024, extra: None, upload: None, name_worker: None }
    }
}

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static STREAMS: AtomicUsize = AtomicUsize::new(0);
/// Worker threads that could not be spawned at startup (should stay 0).
pub static SPAWN_FAILURES: AtomicUsize = AtomicUsize::new(0);
/// Connections answered 503 because every pool worker was busy.
pub static BUSY_REJECTS: AtomicUsize = AtomicUsize::new(0);
/// Connections queued or being served by the pool.
static INFLIGHT: AtomicUsize = AtomicUsize::new(0);

struct Guard(&'static AtomicUsize);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Fixed worker pool: `cfg.max_connections` workers (named `http-w<n>`) are spawned once,
/// before the first accept, so their stacks come from the unfragmented boot-time heap
/// and nothing per-connection ever allocates a stack. A thread-per-connection server
/// fragmented the ESP32-S2 heap until no 12 KB block was left. Accepted connections
/// reach the workers over a bounded channel; when every worker is busy and the queue is
/// full the accept loop answers 503 itself (a few hundred bytes, no allocation beyond the response).
pub fn serve(shared: Arc<Shared>, cfg: Config) -> std::io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", cfg.port))?;
    let workers = cfg.max_connections.max(1);
    // Bounded queue + in-flight admission: at most `workers + cfg.queue` connections are
    // queued or being served, so a burst waits for a worker instead of getting 503. (A
    // zero-capacity rendezvous rejected bursts while a worker was idle but not yet back in
    // recv().) INFLIGHT is released by the worker when it finishes.
    let (tx, rx) = std::sync::mpsc::sync_channel::<TcpStream>(workers + cfg.queue);
    let rx = Arc::new(std::sync::Mutex::new(rx));
    let mut started = 0usize;
    for n in 0..workers {
        if let Some(h) = &cfg.name_worker {
            h(Some(n));
        }
        let (shared, cfg2, rx) = (shared.clone(), cfg.clone(), rx.clone());
        let spawned = std::thread::Builder::new().name(alloc_name(n)).stack_size(cfg2.thread_stack).spawn(move || loop {
            // one worker at a time waits on the channel; the others queue on the mutex
            let stream = match rx.lock() {
                Ok(r) => match r.recv() {
                    Ok(s) => s,
                    Err(_) => return,
                },
                Err(_) => return,
            };
            ACTIVE.fetch_add(1, Ordering::SeqCst);
            let _g = Guard(&ACTIVE);
            let _slot = Guard(&INFLIGHT);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_nodelay(true);
            if let Err(e) = handle_conn(&shared, &cfg2, stream) {
                log::debug!("http conn: {e}");
            }
        });
        if let Some(h) = &cfg.name_worker {
            h(None);
        }
        match spawned {
            Ok(_) => started += 1,
            Err(e) => {
                SPAWN_FAILURES.fetch_add(1, Ordering::Relaxed);
                log::error!("http: could not spawn worker {n}: {e}");
            }
        }
    }
    if started == 0 {
        return Err(std::io::Error::other("http: no worker could be started"));
    }
    let capacity = started + cfg.queue;
    log::info!("HTTP server on tcp/{} ({started}/{workers} workers, {} B stacks)", cfg.port, cfg.thread_stack);
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if INFLIGHT.fetch_add(1, Ordering::SeqCst) >= capacity {
            INFLIGHT.fetch_sub(1, Ordering::SeqCst);
            BUSY_REJECTS.fetch_add(1, Ordering::Relaxed);
            reject_busy(&mut stream);
            continue;
        }
        // cannot block: queue capacity >= in-flight limit
        if let Err(e) = tx.try_send(stream) {
            INFLIGHT.fetch_sub(1, Ordering::SeqCst);
            BUSY_REJECTS.fetch_add(1, Ordering::Relaxed);
            let (std::sync::mpsc::TrySendError::Full(mut s) | std::sync::mpsc::TrySendError::Disconnected(mut s)) = e;
            reject_busy(&mut s);
        }
    }
    Ok(())
}

/// 503 from the accept thread. The request was never read, so closing straight away would
/// send a TCP RST and the client would see "connection reset" instead of the 503: read
/// (and discard) what has arrived, for up to 50 ms, before dropping.
fn reject_busy(s: &mut TcpStream) {
    let _ = write_body(s, 503, "text/plain", "busy\n");
    // No shutdown(SHUT_WR): like handle_conn, drain until the client's FIN, then drop.
    // (The crash dump had lwip_close racing the teardown of a shutdown() socket.)
    // One overall 50 ms deadline, so a slow client can't stall accept().
    let deadline = Instant::now() + Duration::from_millis(50);
    let mut sink = [0u8; 64];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || s.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match s.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

fn alloc_name(n: usize) -> String {
    let mut s = String::from("http-w");
    s.push(char::from(b'0' + (n % 10) as u8));
    s
}

fn status_text(s: u16) -> &'static str {
    match s {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn write_response(s: &mut TcpStream, r: &Response) -> std::io::Result<()> {
    write_body(s, r.status, r.content_type, &r.body)
}

/// Status line + headers formatted into a stack buffer (no heap), then the borrowed body.
fn write_body(s: &mut TcpStream, status: u16, content_type: &str, body: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut head = [0u8; 320];
    let mut c = std::io::Cursor::new(&mut head[..]);
    write!(
        c,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        status,
        status_text(status),
        content_type,
        body.len()
    )?;
    let n = c.position() as usize;
    s.write_all(&head[..n])?;
    s.write_all(body.as_bytes())?;
    s.flush()
}

struct Parsed {
    method: String,
    path: String,
    query: String,
    body: Vec<u8>,
}

/// Parse the request line and headers. With `defer_body` the body is left in `r`
/// and only its length is returned (streamed uploads); otherwise it is read (<= 8 KiB).
fn read_request(r: &mut BufReader<&TcpStream>, defer_body: impl Fn(&str, &str) -> bool) -> std::io::Result<Option<(Parsed, usize)>> {
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else { return Ok(None) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut len = 0usize;
    let mut total = 0;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 {
            break;
        }
        total += h.len();
        if total > 8192 {
            return Ok(None);
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if defer_body(method, path) {
        return Ok(Some((Parsed { method: method.to_string(), path: path.to_string(), query: query.to_string(), body: Vec::new() }, len)));
    }
    if len > 8192 {
        return Ok(Some((Parsed { method: "TOO_LARGE".into(), path: path.into(), query: query.into(), body: Vec::new() }, len)));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(Some((Parsed { method: method.to_string(), path: path.to_string(), query: query.to_string(), body }, len)))
}

/// Serve one connection, then close it so the CLIENT is the active closer: wait (up to
/// 500 ms) for its FIN before closing ours. The side that sends the first FIN keeps the
/// TIME_WAIT PCB. The previous order (shutdown(Write) first) left one TIME_WAIT PCB on
/// the device per request; with LWIP_MAX_ACTIVE_TCP=6, polling exhausted the pool, and
/// lwIP's forced-reclaim path coincided with a double-free in tcp_free (2026-10-23 dump).
/// If the client lingers past the deadline we close actively anyway.
fn handle_conn(shared: &Shared, cfg: &Config, mut stream: TcpStream) -> std::io::Result<()> {
    let r = handle_req(shared, cfg, &mut stream);
    let _ = stream.flush();
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut sink = [0u8; 64];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match stream.read(&mut sink) {
            Ok(0) => break, // client FIN: our close is now the passive one (no TIME_WAIT here)
            Ok(_) => {}     // discard anything else the client sends
            Err(_) => break,
        }
    }
    r
}

fn handle_req(shared: &Shared, cfg: &Config, stream: &mut TcpStream) -> std::io::Result<()> {
    let is_upload = |m: &str, p: &str| cfg.upload.is_some() && m == "POST" && p == UPLOAD_PATH;
    let req = {
        let mut r = BufReader::with_capacity(1024, &*stream);
        let Some((req, len)) = read_request(&mut r, is_upload)? else { return Ok(()) };
        if is_upload(&req.method, &req.path) {
            let upload = cfg.upload.as_ref().expect("checked by is_upload");
            let mut body = (&mut r).take(len as u64);
            let resp = upload(len, &mut body);
            drop(r);
            return write_response(stream, &resp);
        }
        req
    };
    if req.method == "TOO_LARGE" {
        return write_response(stream, &Response { status: 413, content_type: "text/plain", body: "too large\n".into() });
    }
    if req.method == "OPTIONS" {
        let head = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return stream.write_all(head.as_bytes());
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            // borrowed: the UI is 10.7 KB, copying it per page load was a large transient allocation
            return write_body(stream, 200, "text/html; charset=utf-8", INDEX_HTML);
        }
        ("GET", "/favicon.ico") => return write_body(stream, 204, "text/plain", ""),
        ("GET", "/api/stream") => return sse(shared, cfg, stream, &req.query),
        _ => {}
    }
    if let Some(extra) = &cfg.extra {
        if let Some(r) = extra(&req.method, &req.path, &req.body) {
            return write_response(stream, &r);
        }
    }
    let deadline_start = Instant::now();
    let mut allow_wait = true;
    loop {
        let (outcome, seq) = {
            let mut app = shared.lock();
            let now = (shared.now_us)();
            let o = api::handle(&mut app, now, &Request { method: &req.method, path: &req.path, query: &req.query, body: &req.body }, allow_wait);
            (o, app.data_seq)
        };
        match outcome {
            Outcome::Done(r) => return write_response(stream, &r),
            Outcome::Wait { wait_ms } => {
                // wait for new data, then answer (possibly empty) without waiting again
                let deadline = deadline_start + Duration::from_millis(wait_ms);
                let mut app = shared.lock();
                while app.data_seq == seq {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    app = shared.changed.wait_timeout(app, left).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
                }
                drop(app);
                // more data may not be for this cursor: keep waiting until the deadline
                allow_wait = Instant::now() < deadline;
                if allow_wait {
                    continue;
                }
            }
        }
    }
}

fn sse(shared: &Shared, cfg: &Config, stream: &mut TcpStream, query: &str) -> std::io::Result<()> {
    if STREAMS.fetch_add(1, Ordering::SeqCst) >= cfg.max_streams {
        STREAMS.fetch_sub(1, Ordering::SeqCst);
        return write_response(stream, &Response { status: 503, content_type: "text/plain", body: "too many streams\n".into() });
    }
    let _g = Guard(&STREAMS);
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";
    stream.write_all(head.as_bytes())?;
    let mut tm_cur = api::param(query, "since").and_then(|v| v.parse::<u64>().ok());
    let with_events = api::param(query, "events") == Some("1");
    let mut ev_cur: Option<u64> = None;
    let mut last_keepalive = Instant::now();
    loop {
        let (out, seq) = {
            let app = shared.lock();
            let mut out = String::new();
            let tc = *tm_cur.get_or_insert(app.timemarks.next_seq());
            for (s, m) in app.timemarks.since(tc, 32) {
                out.push_str(&api::sse_timemark(&app, s, &m));
                tm_cur = Some(s + 1);
            }
            if with_events {
                let ec = *ev_cur.get_or_insert(app.events.next_seq());
                for (s, e) in app.events.since(ec, 32) {
                    out.push_str(&api::sse_event(&app, s, &e));
                    ev_cur = Some(s + 1);
                }
            }
            (out, app.data_seq)
        };
        if !out.is_empty() {
            stream.write_all(out.as_bytes())?;
            stream.flush()?;
            continue; // drain backlog before waiting
        }
        if last_keepalive.elapsed() > Duration::from_secs(15) {
            stream.write_all(b": keepalive\n\n")?;
            last_keepalive = Instant::now();
        }
        let app = shared.lock();
        if app.data_seq == seq {
            let _ = shared.changed.wait_timeout(app, Duration::from_secs(5));
        }
    }
}
