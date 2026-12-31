//! Durable per-device calibration storage in ESP32-S2 NVS.
//!
//! Stored in the default `nvs` partition under a dedicated namespace (`"sz_cal"`)
//! so it survives OTA and USB application flashes and is unaffected by Wi-Fi
//! provisioning clears (`POST /api/wifi {"clear":true}`, which only touches the
//! `"stratumzero"` namespace). The existing `partitions_4mb.csv` layout is
//! untouched so OTA updates to already-shipped units work seamlessly.

use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
use std::sync::{Arc, Mutex};
use stratumzero_core::cal::{Calibration, BINARY_LEN};

pub const NVS_NS: &str = "sz_cal";
pub const NVS_KEY: &str = "cal_v1";

pub type CalNvs = Arc<Mutex<EspNvs<NvsDefault>>>;

pub fn open_nvs(part: EspDefaultNvsPartition) -> Option<CalNvs> {
    match EspNvs::new(part, NVS_NS, true) {
        Ok(n) => Some(Arc::new(Mutex::new(n))),
        Err(e) => {
            log::warn!("calibration NVS open failed: {e:?}");
            None
        }
    }
}

/// Load persisted calibration from NVS, or fall back to computed stackup
/// defaults (`persisted = false`) if absent or corrupt.
pub fn load(nvs: &Option<CalNvs>) -> (Calibration, bool) {
    if let Some(n) = nvs {
        let guard = n.lock().unwrap();
        let mut buf = [0u8; BINARY_LEN];
        match guard.get_blob(NVS_KEY, &mut buf) {
            Ok(Some(bytes)) => match Calibration::from_bytes(bytes) {
                Ok(cal) => return (cal, true),
                Err(e) => log::warn!("calibration NVS blob invalid ({e}); falling back to computed defaults"),
            },
            Ok(None) => log::info!("no persisted calibration in NVS; using computed defaults"),
            Err(e) => log::warn!("calibration NVS read failed ({e:?}); falling back to computed defaults"),
        }
    }
    (Calibration::computed_default(), false)
}

/// Validate and persist `cal` to NVS (`"sz_cal"` / `"cal_v1"`).
pub fn save(nvs: &Option<CalNvs>, cal: &Calibration) -> Result<(), &'static str> {
    cal.validate()?;
    let Some(n) = nvs else {
        return Err("NVS unavailable");
    };
    let bytes = cal.to_bytes();
    n.lock().unwrap().set_blob(NVS_KEY, &bytes).map_err(|_| "calibration NVS write failed")
}

/// Remove persisted calibration from NVS so the device reverts to computed defaults.
pub fn clear(nvs: &Option<CalNvs>) -> Result<(), &'static str> {
    let Some(n) = nvs else {
        return Err("NVS unavailable");
    };
    n.lock().unwrap().remove(NVS_KEY).map(|_| ()).map_err(|_| "calibration NVS erase failed")
}
