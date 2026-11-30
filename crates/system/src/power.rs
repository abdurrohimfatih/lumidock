//! Battery. Windows broadcasts `WM_POWERBROADCAST` when it changes.

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub plugged_in: bool,
    pub charging: bool,
}

/// Interprets the raw status; `None` for machines without a battery.
pub fn interpret(ac_line: u8, flag: u8, percent: u8) -> Option<Battery> {
    const NO_BATTERY: u8 = 128;
    const CHARGING: u8 = 8;
    const UNKNOWN: u8 = 255;
    if flag == UNKNOWN || flag & NO_BATTERY != 0 || percent > 100 {
        return None;
    }
    Some(Battery {
        percent,
        plugged_in: ac_line == 1,
        charging: flag & CHARGING != 0,
    })
}

pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    interpret(
        status.ACLineStatus,
        status.BatteryFlag,
        status.BatteryLifePercent,
    )
}

/// Seconds of battery left, when Windows has an estimate.
pub fn remaining_seconds() -> Option<u32> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_charge_and_cable() {
        assert_eq!(
            interpret(1, 8, 40),
            Some(Battery {
                percent: 40,
                plugged_in: true,
                charging: true
            })
        );
        assert_eq!(
            interpret(0, 2, 26),
            Some(Battery {
                percent: 26,
                plugged_in: false,
                charging: false
            })
        );
    }

    #[test]
    fn desktops_and_unknown_values_have_no_battery() {
        assert_eq!(interpret(1, 128, 255), None);
        assert_eq!(interpret(1, 255, 50), None);
        assert_eq!(interpret(0, 0, 255), None);
    }
}
