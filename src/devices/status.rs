//! Current connections only. No nearby networks, BSSIDs, profiles on disk,
//! consent requests or calls that enable a radio.
use super::{State, headset};
use std::mem::{offset_of, size_of};
use windows::{
    Networking::Connectivity::{ConnectionProfile, NetworkConnectivityLevel, NetworkInformation},
    Win32::{
        Foundation::HANDLE,
        NetworkManagement::WiFi::{
            WLAN_INTF_OPCODE, WLAN_RATE_SET, WlanCloseHandle, WlanFreeMemory, WlanOpenHandle,
            WlanQueryInterface,
        },
        System::Power::{
            GetSystemPowerStatus, POWER_PLATFORM_ROLE, POWER_PLATFORM_ROLE_V2, PlatformRoleMobile,
            PlatformRoleSlate, PlatformRoleUnspecified, PowerDeterminePlatformRoleEx,
            SYSTEM_POWER_STATUS,
        },
    },
    core::GUID,
};

fn is_portable(role: POWER_PLATFORM_ROLE, battery: Option<bool>) -> bool {
    role == PlatformRoleMobile
        || role == PlatformRoleSlate
        || (role == PlatformRoleUnspecified && battery == Some(true))
}
pub(super) fn initial_state() -> State {
    // Know the strip width before painting the first frame. A desktop UPS
    // must not turn a desktop into a laptop when the OEM specifies its role.
    let mut state = read_power();
    let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
    state.portable = is_portable(role, state.battery);
    state
}
fn read_power() -> State {
    let mut state = State::default();
    let mut power = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut power) }.is_ok() {
        apply_power(&mut state, power);
    }
    state
}
pub(super) fn probe(_: ()) -> State {
    let mut state = read_power();
    if let Some(active) = active_wifi() {
        state.wifi = Some(active.is_some());
        if let Some(profile) = active {
            state.ssid = profile
                .WlanConnectionProfileDetails()
                .and_then(|details| details.GetConnectedSsid())
                .ok()
                .and_then(|name| label(name.to_string_lossy()));
            state.band = profile
                .NetworkAdapter()
                .and_then(|adapter| adapter.NetworkAdapterId())
                .ok()
                .and_then(connection_band);
        }
    }
    if let Some((name, charge)) = headset::connected() {
        state.headset = Some(name);
        state.headset_charge = charge;
    }
    state
}

fn apply_power(state: &mut State, power: SYSTEM_POWER_STATUS) {
    state.ac = match power.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    // 255 means "unknown", even though all flag bits happen to be set.
    let flags = power.BatteryFlag;
    state.battery = (flags != 255).then_some(flags & 128 == 0);
    state.charging = (state.battery == Some(true)).then_some(flags & 8 != 0);
    state.charge = (state.battery != Some(false) && power.BatteryLifePercent <= 100)
        .then_some(power.BatteryLifePercent);
    if state.charge.is_some() {
        state.battery = Some(true);
    }
}

// None means that Windows could not report connection status. Some(None)
// means that there is no active WLAN connection, even if Ethernet is online.
fn active_wifi() -> Option<Option<ConnectionProfile>> {
    let is_active = |profile: &ConnectionProfile| -> Option<bool> {
        Some(
            profile.IsWlanConnectionProfile().ok()?
                && profile.GetNetworkConnectivityLevel().ok()? != NetworkConnectivityLevel::None,
        )
    };
    if let Ok(profile) = NetworkInformation::GetInternetConnectionProfile()
        && is_active(&profile) == Some(true)
    {
        return Some(Some(profile));
    }
    let profiles = NetworkInformation::GetConnectionProfiles().ok()?;
    let mut known = true;
    for profile in profiles {
        match is_active(&profile) {
            Some(true) => return Some(Some(profile)),
            Some(false) => (),
            None => known = false,
        }
    }
    known.then_some(None)
}

// Layout of WLAN_REALTIME_CONNECTION_QUALITY in the 26100 SDK. The bindings
// in windows 0.62.2 stop before this opcode. It omits location-sensitive data.
const REALTIME_QUALITY: WLAN_INTF_OPCODE = WLAN_INTF_OPCODE(19);

#[repr(C)]
struct Link {
    id: u8,
    frequency: u32,
    bandwidth: u32,
    rssi: i32,
    rates: WLAN_RATE_SET,
}

#[repr(C)]
struct Quality {
    phy: u32,
    quality: u32,
    rx: u32,
    tx: u32,
    multi_link: i32,
    count: u32,
    links: [Link; 0],
}

fn connection_band(id: GUID) -> Option<&'static str> {
    let mut handle = HANDLE::default();
    let mut version = 0;
    unsafe {
        if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
            return None;
        }
        let mut size = 0;
        let mut data = std::ptr::null_mut();
        let result = WlanQueryInterface(
            handle,
            &id,
            REALTIME_QUALITY,
            None,
            &mut size,
            &mut data,
            None,
        );
        let label = if result == 0 && !data.is_null() {
            let band = quality_band(data.cast(), size as usize);
            WlanFreeMemory(data);
            band
        } else {
            None
        };
        let _ = WlanCloseHandle(handle, None);
        label
    }
}

// Only read initialized DWORD fields after validating the variable-length
// buffer. Padding in the native link records need not be initialized.
unsafe fn quality_band(data: *const u8, size: usize) -> Option<&'static str> {
    if size < size_of::<Quality>() {
        return None;
    }
    let count = unsafe {
        data.add(offset_of!(Quality, count))
            .cast::<u32>()
            .read_unaligned()
    } as usize;
    if !(1..=16).contains(&count) || size < size_of::<Quality>() + count * size_of::<Link>() {
        return None;
    }
    let mut bands = 0;
    for i in 0..count {
        let offset = size_of::<Quality>() + i * size_of::<Link>() + offset_of!(Link, frequency);
        let frequency = unsafe { data.add(offset).cast::<u32>().read_unaligned() };
        // Some drivers report MHz, others kHz as documented in wlanapi.h.
        let mhz = if frequency >= 1_000_000 {
            frequency / 1_000
        } else {
            frequency
        };
        bands |= match mhz {
            2400..=2500 => 1,
            4900..=5925 => 2,
            5935..=7125 => 4,
            _ => return None,
        };
    }
    match bands {
        1 => Some("2,4 ГГц"),
        2 => Some("5 ГГц"),
        4 => Some("6 ГГц"),
        3 => Some("2,4 и 5 ГГц"),
        5 => Some("2,4 и 6 ГГц"),
        6 => Some("5 и 6 ГГц"),
        7 => Some("2,4, 5 и 6 ГГц"),
        _ => None,
    }
}

pub(super) fn label(value: String) -> Option<String> {
    if value.trim().is_empty()
        || value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_role_distinguishes_a_desktop_ups_from_a_notebook() {
        use windows::Win32::System::Power::{PlatformRoleDesktop, PlatformRoleWorkstation};
        for power in [None, Some(false), Some(true)] {
            assert!(!is_portable(PlatformRoleDesktop, power));
            assert!(!is_portable(PlatformRoleWorkstation, power));
            assert!(is_portable(PlatformRoleMobile, power));
            assert!(is_portable(PlatformRoleSlate, power));
            assert_eq!(
                is_portable(PlatformRoleUnspecified, power),
                power == Some(true)
            );
        }
        let mut d = State::preview();
        d.replace_status(State::default());
        assert!(d.portable);
        let mut desktop = State::default();
        desktop.replace_status(State::preview());
        assert!(!desktop.portable);
    }
    #[test]
    fn sentinel_values_do_not_look_like_a_charging_battery() {
        let mut state = State::default();
        for (flag, pct, expected) in [
            (255, 255, (None, None, None)),
            (128, 100, (Some(false), None, None)),
            (8, 84, (Some(true), Some(84), Some(true))),
            (1, 100, (Some(true), Some(100), Some(false))),
            (4, 0, (Some(true), Some(0), Some(false))),
            (1, 254, (Some(true), None, Some(false))),
        ] {
            apply_power(
                &mut state,
                SYSTEM_POWER_STATUS {
                    ACLineStatus: 255,
                    BatteryFlag: flag,
                    BatteryLifePercent: pct,
                    ..Default::default()
                },
            );
            assert_eq!((state.battery, state.charge, state.charging), expected);
            assert_eq!(state.ac, None);
        }
    }

    #[test]
    fn realtime_quality_validates_size_units_and_multiple_links() {
        assert_eq!((size_of::<Quality>(), size_of::<Link>()), (24, 272));
        let mut data = [0u8; 24 + 272 * 2];
        let band = |bytes: &[u8]| unsafe { quality_band(bytes.as_ptr(), bytes.len()) };
        assert_eq!(band(&data), None);
        data[20..24].copy_from_slice(&1u32.to_ne_bytes());
        for (frequency, label) in [
            (2412u32, Some("2,4 ГГц")),
            (5180000, Some("5 ГГц")),
            (6115, Some("6 ГГц")),
            (1, None),
        ] {
            data[28..32].copy_from_slice(&frequency.to_ne_bytes());
            assert_eq!(band(&data), label);
        }
        data[20..24].copy_from_slice(&2u32.to_ne_bytes());
        data[28..32].copy_from_slice(&5180u32.to_ne_bytes());
        data[300..304].copy_from_slice(&6115u32.to_ne_bytes());
        assert_eq!(band(&data), Some("5 и 6 ГГц"));
        assert_eq!(band(&data[..295]), None);
        assert_eq!(band(&data[..8]), None);
    }

    #[test]
    fn device_labels_stay_on_one_line() {
        assert_eq!(label("Сеть 5".into()).as_deref(), Some("Сеть 5"));
        assert_eq!(label("\n".into()), None);
        assert_eq!(label("a\u{202e}b".into()), None);
    }
}
