//! UDP NTP server (RFC 5905 server mode). Arrival is timestamped with the
//! monotonic clock immediately after `recv_from`, before taking the app lock,
//! so lock contention does not bias the receive timestamp; the transmit
//! timestamp is taken as late as possible.

use crate::Shared;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub static REQUESTS: AtomicU32 = AtomicU32::new(0);
pub static REPLIES: AtomicU32 = AtomicU32::new(0);

pub fn serve(shared: Arc<Shared>, port: u16) -> std::io::Result<()> {
    let sock = UdpSocket::bind(("0.0.0.0", port))?;
    log::info!("NTP server on udp/{port}");
    let mut buf = [0u8; 128];
    loop {
        let (n, peer) = match sock.recv_from(&mut buf) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("ntp recv: {e}");
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
        };
        let rx_us = (shared.now_us)();
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        let reply = {
            let app = shared.lock();
            let tx_us = (shared.now_us)();
            app.ntp_reply(&buf[..n], rx_us, tx_us)
        };
        if let Some(r) = reply {
            if sock.send_to(&r, peer).is_ok() {
                REPLIES.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}
