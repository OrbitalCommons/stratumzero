//! Core dump readout over HTTP. Panics write an ELF core dump to the
//! `coredump` partition (`CONFIG_ESP_COREDUMP_ENABLE_TO_FLASH`); the console is
//! USB CDC, so this is the only way to see a backtrace without a debugger.
//!
//! `GET /api/coredump` reports the stored image; `GET /api/coredump/<n>` returns
//! chunk n (2 KB) as hex; `DELETE /api/coredump` erases it. Decode on the host:
//! `esp-coredump info_corefile --core-format raw -c core.bin stratumzero-esp32s2.elf`.

use esp_idf_svc::sys::*;

pub const CHUNK: usize = 2048;

extern "C" {
    fn esp_core_dump_image_get(out_addr: *mut usize, out_size: *mut usize) -> esp_err_t;
    fn esp_core_dump_image_erase() -> esp_err_t;
}

/// Size of the stored image, or None if there is none (or it fails its checksum).
pub fn size() -> Option<usize> {
    let (mut addr, mut size) = (0usize, 0usize);
    (unsafe { esp_core_dump_image_get(&mut addr, &mut size) } == ESP_OK && size > 0).then_some(size)
}

/// Chunk `n` of the stored image, hex encoded.
pub fn chunk(n: usize) -> Option<String> {
    let size = size()?;
    let off = n.checked_mul(CHUNK).filter(|&o| o < size)?;
    let len = CHUNK.min(size - off);
    let part = unsafe { esp_partition_find_first(esp_partition_type_t_ESP_PARTITION_TYPE_DATA, esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_COREDUMP, core::ptr::null()) };
    if part.is_null() {
        return None;
    }
    // fallible: 2 KB read buffer + 4 KB hex; one format! String per byte used to make
    // 2,048 small allocations per chunk
    // the element type must be spelled out: with `Vec::new()` + `resize(len, 0)` and a
    // `.cast()` pointer, nothing pins it and Rust picks Vec<i32>, so the hex loop then
    // indexed the nibble table with 32-bit words and panicked (found by Codex)
    let mut buf: Vec<u8> = Vec::new();
    let mut hex = String::new();
    if buf.try_reserve_exact(len).is_err() || hex.try_reserve_exact(2 * len).is_err() {
        return None;
    }
    buf.resize(len, 0u8);
    if unsafe { esp_partition_read(part, off, buf.as_mut_ptr().cast(), len) } != ESP_OK {
        return None;
    }
    const D: &[u8; 16] = b"0123456789abcdef";
    for &b in &buf {
        hex.push(D[(b >> 4) as usize] as char);
        hex.push(D[(b & 15) as usize] as char);
    }
    Some(hex)
}

pub fn erase() -> bool {
    unsafe { esp_core_dump_image_erase() == ESP_OK }
}
