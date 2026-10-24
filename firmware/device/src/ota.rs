//! Over-the-air update: `POST /api/ota` with the app image (`build/stratumzero-esp32s2-app.bin`,
//! which embeds its matching FPGA bitstream) as the raw body.
//!
//! The image is streamed into the inactive OTA slot, validated by `esp_ota_end`, made the
//! boot slot, and the device reboots through the normal shutdown sequence. Rollback is on
//! (`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE`): the new image boots as pending-verify and
//! marks itself valid once the network is up ([`mark_valid`]). An image that never gets
//! that far is reverted by the bootloader on its next reset.
//!
//! `GET /api/ota` reports the running, boot and last-invalid slots.

use esp_idf_svc::ota::EspOta;
use esp_idf_svc::sys::*;
use std::io::Read;
use std::sync::Arc;
use stratumzero_core::api::Response;
use stratumzero_services::Shared;

const CHUNK: usize = 4096;
/// Image header (24 B) + first segment header (8 B): `esp_app_desc_t` starts here.
const APP_DESC_OFFSET: usize = 32;
const APP_DESC_MAGIC: u32 = 0xABCD_5432;
/// Every Rust esp-idf app is project "libespidf", so also require our firmware
/// version string (`AppConfig::fw_version`) somewhere in the image.
const MARKER: &[u8] = b"stratumzero-device ";

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn json(status: u16, v: serde_json::Value) -> Response {
    Response { status, content_type: "application/json", body: v.to_string() }
}

fn cstr(b: &[u8]) -> &str {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    core::str::from_utf8(&b[..n]).unwrap_or("?")
}

fn running_desc() -> &'static esp_app_desc_t {
    unsafe { &*esp_app_get_description() }
}

/// A NUL-terminated `char[N]` field of `esp_app_desc_t`.
fn field(b: &[core::ffi::c_char]) -> String {
    cstr(unsafe { core::slice::from_raw_parts(b.as_ptr().cast(), b.len()) }).to_string()
}

/// (project name, version) from the `esp_app_desc_t` at the start of an app image.
fn image_ident(head: &[u8]) -> Option<(String, String)> {
    let d = head.get(APP_DESC_OFFSET..APP_DESC_OFFSET + 112)?;
    if u32::from_le_bytes(d[0..4].try_into().ok()?) != APP_DESC_MAGIC {
        return None;
    }
    // magic, secure_version, reserv1[2], version[32], project_name[32]
    Some((cstr(&d[48..80]).to_string(), cstr(&d[16..48]).to_string()))
}

fn read_full(body: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match body.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Streaming handler for `POST /api/ota`.
pub fn upload(shared: Arc<Shared>) -> stratumzero_services::http::Upload {
    Arc::new(move |len: usize, body: &mut dyn Read| -> Response {
        if len < APP_DESC_OFFSET + 112 {
            return json(400, serde_json::json!({"error": "POST the app image (stratumzero-esp32s2-app.bin) as the raw body with Content-Length"}));
        }
        let mut buf = vec![0u8; CHUNK];
        let n = match read_full(body, &mut buf) {
            Ok(n) => n,
            Err(e) => return json(400, serde_json::json!({"error": format!("read: {e}")})),
        };
        let want = field(&running_desc().project_name);
        match image_ident(&buf[..n]) {
            Some((project, _)) if project == want => {}
            Some((project, _)) => return json(422, serde_json::json!({"error": format!("image is project '{project}', running '{want}'")})),
            None => return json(422, serde_json::json!({"error": "not an ESP-IDF app image (expected the -app.bin, not the merged image)"})),
        }
        let version = image_ident(&buf[..n]).map(|(_, v)| v).unwrap_or_default();

        let mut ota = match EspOta::new() {
            Ok(o) => o,
            Err(_) => return json(409, serde_json::json!({"error": "an update is already in progress"})),
        };
        log::info!("ota: receiving {len} bytes (image version {version})");
        shared.lock().net_line = format!("OTA {} KB", len / 1024);
        let mut update = match ota.initiate_update_with_known_size(len) {
            Ok(u) => u,
            Err(e) => return json(500, serde_json::json!({"error": format!("ota begin: {e}")})),
        };
        let mut written = 0usize;
        let mut chunk = n;
        // Marker scan with a fixed carry of the previous chunk's last bytes (no heap:
        // a 4 KB scratch Vec here ran out of memory mid-update on a fragmented heap).
        const K: usize = MARKER.len() - 1;
        let mut found = false;
        let mut carry = [0u8; K];
        let mut carried = 0usize;
        loop {
            if !found {
                let data = &buf[..chunk];
                let mut seam = [0u8; 2 * K];
                let head = data.len().min(K);
                seam[..carried].copy_from_slice(&carry[..carried]);
                seam[carried..carried + head].copy_from_slice(&data[..head]);
                found = contains(&seam[..carried + head], MARKER) || contains(data, MARKER);
                carried = data.len().min(K);
                carry[..carried].copy_from_slice(&data[data.len() - carried..]);
            }
            if let Err(e) = update.write(&buf[..chunk]) {
                let _ = update.abort();
                return json(500, serde_json::json!({"error": format!("ota write at {written}: {e}")}));
            }
            written += chunk;
            if written >= len {
                break;
            }
            chunk = match read_full(body, &mut buf[..CHUNK.min(len - written)]) {
                Ok(0) | Err(_) => {
                    let _ = update.abort();
                    return json(400, serde_json::json!({"error": format!("upload ended at {written} of {len} bytes")}));
                }
                Ok(k) => k,
            };
        }
        if !found {
            let _ = update.abort();
            return json(422, serde_json::json!({"error": "image does not contain the stratumzero-device firmware marker"}));
        }
        if let Err(e) = update.complete() {
            return json(422, serde_json::json!({"error": format!("image rejected by esp_ota_end: {e}")}));
        }
        log::info!("ota: {written} bytes written and verified; rebooting into the new slot");
        crate::wifi::reboot_later(shared.clone());
        // this worker's stack high-water mark after the heaviest path it serves (the reboot
        // that follows wipes /api/system's snapshot), for sizing the HTTP worker stacks
        let stack_free = unsafe { uxTaskGetStackHighWaterMark(core::ptr::null_mut()) } as usize * core::mem::size_of::<StackType_t>();
        json(200, serde_json::json!({"ok": true, "bytes": written, "version": version, "rebooting": true, "worker_stack_free_min_bytes": stack_free}))
    })
}

fn label(p: *const esp_partition_t) -> Option<String> {
    (!p.is_null()).then(|| field(unsafe { &(*p).label }))
}

fn state(p: *const esp_partition_t) -> Option<&'static str> {
    if p.is_null() {
        return None;
    }
    let mut st: esp_ota_img_states_t = 0;
    if unsafe { esp_ota_get_state_partition(p, &mut st) } != ESP_OK {
        return Some("none (no otadata entry)");
    }
    #[allow(non_upper_case_globals)]
    Some(match st {
        esp_ota_img_states_t_ESP_OTA_IMG_NEW => "new",
        esp_ota_img_states_t_ESP_OTA_IMG_PENDING_VERIFY => "pending_verify",
        esp_ota_img_states_t_ESP_OTA_IMG_VALID => "valid",
        esp_ota_img_states_t_ESP_OTA_IMG_INVALID => "invalid",
        esp_ota_img_states_t_ESP_OTA_IMG_ABORTED => "aborted",
        _ => "undefined",
    })
}

/// `GET /api/ota`.
pub fn info() -> Response {
    let d = running_desc();
    let (running, boot, next, invalid) = unsafe {
        (esp_ota_get_running_partition(), esp_ota_get_boot_partition(), esp_ota_get_next_update_partition(core::ptr::null()), esp_ota_get_last_invalid_partition())
    };
    json(
        200,
        serde_json::json!({
            "project": field(&d.project_name),
            "version": field(&d.version),
            "running": label(running),
            "running_state": state(running),
            "boot": label(boot),
            "update": label(next),
            "last_invalid": label(invalid),
        }),
    )
}

/// Confirm the running image (cancels a pending rollback). Called once the network is up.
pub fn mark_valid() {
    if let Ok(mut ota) = EspOta::new() {
        if let Err(e) = ota.mark_running_slot_valid() {
            log::warn!("ota: mark valid: {e}");
        }
    }
}
