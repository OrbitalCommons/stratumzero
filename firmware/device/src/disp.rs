//! Durable display preference storage in ESP32-S2 NVS.
//!
//! Stored in the default `nvs` partition under a dedicated namespace (`"sz_disp"`)
//! so display timezone preferences survive OTA updates, USB application flashes,
//! Wi-Fi resets (`"stratumzero"`), and calibration clears (`"sz_cal"`).

use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
use std::sync::{Arc, Mutex};
use stratumzero_core::display::{pack_tz_nvs, unpack_tz_nvs, TzMode, UTC_OFFSET_MIN_RANGE};

pub const NVS_NS: &str = "sz_disp";
pub const NVS_KEY_TZ: &str = "tz_v1";

pub type DispNvs = Arc<Mutex<EspNvs<NvsDefault>>>;

pub fn open_nvs(part: EspDefaultNvsPartition) -> Option<DispNvs> {
    match EspNvs::new(part, NVS_NS, true) {
        Ok(n) => Some(Arc::new(Mutex::new(n))),
        Err(e) => {
            log::warn!("display NVS open failed: {e:?}");
            None
        }
    }
}

/// Load persisted `(tz_mode, utc_offset_min)` from NVS, defaulting to `(Utc, 0)`.
pub fn load(nvs: &Option<DispNvs>) -> (TzMode, i16) {
    if let Some(n) = nvs {
        let guard = n.lock().unwrap();
        match guard.get_u32(NVS_KEY_TZ) {
            Ok(Some(raw)) => match unpack_tz_nvs(raw) {
                Some(tz) => return tz,
                None => log::warn!("display NVS tz_v1 invalid (0x{raw:08x}); defaulting to UTC"),
            },
            Ok(None) => {}
            Err(e) => log::warn!("display NVS read failed ({e:?}); defaulting to UTC"),
        }
    }
    (TzMode::Utc, 0)
}

/// Validate and persist `(tz_mode, utc_offset_min)` to NVS (`"sz_disp"` / `"tz_v1"`).
pub fn save(nvs: &Option<DispNvs>, mode: TzMode, offset_min: i16) -> Result<(), &'static str> {
    if !UTC_OFFSET_MIN_RANGE.contains(&offset_min) {
        return Err("utc_offset_min must be in -720..=840");
    }
    let Some(n) = nvs else {
        return Err("NVS unavailable");
    };
    let packed = pack_tz_nvs(mode, offset_min);
    n.lock().unwrap().set_u32(NVS_KEY_TZ, packed).map_err(|_| "display NVS write failed")
}
