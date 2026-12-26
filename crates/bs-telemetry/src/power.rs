use serde::{Deserialize, Serialize};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerStatus {
    pub on_ac: bool,
    pub battery_pct: Option<u8>,
}

pub fn read_power_status() -> PowerStatus {
    let mut sps = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut sps).is_ok() };
    if !ok {
        return PowerStatus {
            on_ac: true,
            battery_pct: None,
        };
    }
    let on_ac = match sps.ACLineStatus {
        0 => false,
        _ => true,
    };
    let battery_pct = if sps.BatteryLifePercent <= 100 {
        Some(sps.BatteryLifePercent)
    } else {
        None
    };
    PowerStatus { on_ac, battery_pct }
}
