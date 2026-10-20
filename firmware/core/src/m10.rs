//! MAX-M10S startup profile, transcribed from
//! `boards/gps-time-calibrator/docs/integration/m10-startup-commands.json`
//! (copied to `core/data/`). A unit test regenerates every SET and readback
//! frame from this table and compares byte-for-byte with the JSON, so the two
//! cannot drift apart silently.

use crate::ubx;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CfgItem {
    pub name: &'static str,
    pub key: u32,
    pub value: u64,
}

impl CfgItem {
    /// RAM-layer VALSET for this one item (one SET per transaction).
    pub fn set_frame(&self) -> Vec<u8> {
        ubx::cfg_valset(ubx::layer::RAM, &[(self.key, self.value)])
    }
    /// RAM-layer VALGET readback request.
    pub fn readback_frame(&self) -> Vec<u8> {
        ubx::cfg_valget(0, &[self.key])
    }
}

pub const INITIAL_BAUD: u32 = 38_400;
pub const TARGET_BAUD: u32 = 115_200;
/// Deliberate probe order when the receiver does not answer at the default.
pub const PROBE_BAUDS: [u32; 4] = [38_400, 115_200, 9_600, 230_400];

pub const BAUD_ITEM: CfgItem = CfgItem { name: "CFG-UART1-BAUDRATE", key: 0x4052_0001, value: TARGET_BAUD as u64 };

/// Keys read and logged, never written (no guessed delay compensation).
pub const CALIBRATION_KEYS: [(&str, u32); 2] = [("CFG-TP-ANT_CABLEDELAY", 0x3005_0001), ("CFG-TP-USER_DELAY_TP1", 0x4005_0006)];

pub const STARTUP: [CfgItem; 26] = [
    CfgItem { name: "CFG-UART1INPROT-UBX", key: 0x1073_0001, value: 1 },
    CfgItem { name: "CFG-UART1OUTPROT-UBX", key: 0x1074_0001, value: 1 },
    CfgItem { name: "CFG-UART1OUTPROT-NMEA", key: 0x1074_0002, value: 0 },
    CfgItem { name: "CFG-PM-OPERATEMODE", key: 0x20d0_0001, value: 0 },
    CfgItem { name: "CFG-PM-EXTINTWAKE", key: 0x10d0_000c, value: 0 },
    CfgItem { name: "CFG-PM-EXTINTBACKUP", key: 0x10d0_000d, value: 0 },
    CfgItem { name: "CFG-PM-EXTINTINACTIVE", key: 0x10d0_000e, value: 0 },
    CfgItem { name: "CFG-RATE-MEAS", key: 0x3021_0001, value: 1000 },
    CfgItem { name: "CFG-RATE-NAV", key: 0x3021_0002, value: 1 },
    CfgItem { name: "CFG-RATE-TIMEREF", key: 0x2021_0003, value: 1 },
    CfgItem { name: "CFG-TP-PULSE_DEF", key: 0x2005_0023, value: 0 },
    CfgItem { name: "CFG-TP-PULSE_LENGTH_DEF", key: 0x2005_0030, value: 1 },
    CfgItem { name: "CFG-TP-PERIOD_TP1", key: 0x4005_0002, value: 1_000_000 },
    CfgItem { name: "CFG-TP-PERIOD_LOCK_TP1", key: 0x4005_0003, value: 1_000_000 },
    CfgItem { name: "CFG-TP-LEN_TP1", key: 0x4005_0004, value: 0 },
    CfgItem { name: "CFG-TP-LEN_LOCK_TP1", key: 0x4005_0005, value: 100_000 },
    CfgItem { name: "CFG-TP-SYNC_GNSS_TP1", key: 0x1005_0008, value: 1 },
    CfgItem { name: "CFG-TP-USE_LOCKED_TP1", key: 0x1005_0009, value: 1 },
    CfgItem { name: "CFG-TP-ALIGN_TO_TOW_TP1", key: 0x1005_000a, value: 1 },
    CfgItem { name: "CFG-TP-POL_TP1", key: 0x1005_000b, value: 1 },
    CfgItem { name: "CFG-TP-TIMEGRID_TP1", key: 0x2005_000c, value: 1 },
    CfgItem { name: "CFG-TP-TP1_ENA", key: 0x1005_0007, value: 1 },
    CfgItem { name: "CFG-MSGOUT-UBX_NAV_PVT_UART1", key: 0x2091_0007, value: 1 },
    CfgItem { name: "CFG-MSGOUT-UBX_NAV_TIMEGPS_UART1", key: 0x2091_0048, value: 1 },
    CfgItem { name: "CFG-MSGOUT-UBX_TIM_TP_UART1", key: 0x2091_017e, value: 1 },
    CfgItem { name: "CFG-MSGOUT-UBX_TIM_TM2_UART1", key: 0x2091_0179, value: 1 },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }

    #[test]
    fn table_matches_json_byte_for_byte() {
        let j: serde_json::Value = serde_json::from_str(include_str!("../data/m10-startup-commands.json")).unwrap();
        let cfg = j["configuration"].as_array().unwrap();
        assert_eq!(cfg.len(), STARTUP.len());
        for (item, e) in STARTUP.iter().zip(cfg) {
            assert_eq!(item.name, e["name"].as_str().unwrap());
            let key = u32::from_str_radix(e["key"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
            assert_eq!(item.key, key, "{}", item.name);
            assert_eq!(item.value, e["value"].as_u64().unwrap(), "{}", item.name);
            assert_eq!(item.set_frame(), hex(e["set_hex"].as_str().unwrap()), "{} set", item.name);
            assert_eq!(item.readback_frame(), hex(e["readback_hex"].as_str().unwrap()), "{} readback", item.name);
        }
        let b = &j["baud_change"];
        assert_eq!(BAUD_ITEM.set_frame(), hex(b["set_hex"].as_str().unwrap()));
        assert_eq!(BAUD_ITEM.readback_frame(), hex(b["readback_hex"].as_str().unwrap()));
        assert_eq!(ubx::poll(ubx::class::MON, ubx::id::MON_VER), hex(j["mon_ver_poll_hex"].as_str().unwrap()));
        let cal = j["calibration"].as_str().unwrap();
        for (name, key) in CALIBRATION_KEYS {
            assert!(cal.contains(name));
            assert!(cal.to_lowercase().contains(&alloc::format!("{key:#010x}")));
        }
    }
}
