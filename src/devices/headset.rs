//! Match Windows' cached Bluetooth battery property to a connected headset.
//! Presence in the device tree alone is not proof of a connection.
use super::{status::label, wide};
use std::mem::size_of;
use windows::{
    Win32::{
        Devices::{Bluetooth::*, DeviceAndDriverInstallation::*, Properties::*},
        Foundation::{DEVPROPKEY, PROPERTYKEY},
        Media::Audio::{
            DEVICE_STATE_ACTIVE, Headphones, Headset, IMMDevice, IMMDeviceEnumerator,
            MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, eMultimedia, eRender,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, STGM_READ, StructuredStorage::PropVariantToGUID,
        },
    },
    core::{BSTR, GUID, w},
};

// Optional PnP property published by the Bluetooth drivers, including HFP
// service nodes. There is no battery fallback based on the last known level.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

struct Endpoint {
    container: GUID,
    name: String,
    current: bool,
}

pub(super) fn connected() -> Option<(String, Option<u8>)> {
    let classic = connected_classic();
    let endpoints = audio_endpoints();
    if classic.is_empty() && endpoints.is_empty() {
        return None;
    }
    let mut best = classic
        .first()
        .map(|(_, name)| ((false, false, true), name, None));
    for bus in [
        w!("BTHENUM"),
        w!("BTHHFENUM"),
        w!("BTHLE"),
        w!("BTHLEDEVICE"),
    ] {
        let Ok(set) =
            (unsafe { SetupDiGetClassDevsW(None, bus, None, DIGCF_PRESENT | DIGCF_ALLCLASSES) })
        else {
            continue;
        };
        let mut info = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        for index in 0..512 {
            if unsafe { SetupDiEnumDeviceInfo(set, index, &mut info) }.is_err() {
                break;
            }
            let node = Node(set, info);
            let endpoint = node
                .container()
                .and_then(|id| endpoints.iter().find(|e| e.container == id));
            let exact = if classic.is_empty() {
                None
            } else {
                node.instance().and_then(|id| {
                    classic
                        .iter()
                        .find(|(address, _)| has_address(&id, address))
                        .map(|(_, name)| name)
                })
            };
            let Some(name) = exact.or_else(|| endpoint.map(|e| &e.name)) else {
                continue;
            };
            let charge = node.battery();
            let priority = (
                endpoint.is_some_and(|e| e.current),
                charge.is_some(),
                exact.is_some(),
            );
            if best.is_none_or(|(p, _, _)| priority > p) {
                best = Some((priority, name, charge));
            }
        }
        let _ = unsafe { SetupDiDestroyDeviceInfoList(set) };
    }
    best.map(|(_, name, charge)| (name.clone(), charge))
}

fn headphones(class: u32) -> bool {
    (class & COD_MAJOR_MASK) >> 8 == COD_MAJOR_AUDIO
        && matches!(
            (class & COD_MINOR_MASK) >> COD_MINOR_BIT_OFFSET,
            COD_AUDIO_MINOR_HEADPHONES
                | COD_AUDIO_MINOR_HEADSET
                | COD_AUDIO_MINOR_HANDS_FREE
                | COD_AUDIO_MINOR_HEADSET_HANDS_FREE
        )
}

fn connected_classic() -> Vec<(String, String)> {
    let mut result = Vec::new();
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnConnected: true.into(),
        fIssueInquiry: false.into(),
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let Ok(find) = BluetoothFindFirstDevice(&search, &mut info) else {
            return result;
        };
        loop {
            if info.fConnected.as_bool()
                && headphones(info.ulClassofDevice)
                && let Some(name) = label(wide(&info.szName))
            {
                let address = info.Address.Anonymous.ullLong & 0xffff_ffff_ffff;
                if address != 0 {
                    result.push((format!("{address:012X}"), name));
                }
            }
            if BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    result
}

fn has_address(id: &str, address: &str) -> bool {
    // Match a whole address component, not a prefix or the display name.
    address.len() == 12
        && id
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|token| token.eq_ignore_ascii_case(address))
}

// This path also accounts for LE Audio and devices with an uninformative
// Bluetooth class. The endpoint must be active, of the correct form factor,
// and share a non-system container with a Bluetooth node.
fn audio_endpoints() -> Vec<Endpoint> {
    let mut result = Vec::new();
    unsafe {
        let devices: windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER);
        let Ok(devices) = devices else {
            return result;
        };
        if let Ok(device) = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)
            && let Some(current) = endpoint(&device, true)
        {
            result.push(current);
        }
        let Ok(list) = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return result;
        };
        for i in 0..list.GetCount().unwrap_or(0).min(128) {
            if let Ok(device) = list.Item(i)
                && let Some(entry) = endpoint(&device, false)
            {
                result.push(entry);
            }
        }
    }
    result
}

fn endpoint(device: &IMMDevice, current: bool) -> Option<Endpoint> {
    let property = |key: DEVPROPKEY| PROPERTYKEY {
        fmtid: key.fmtid,
        pid: key.pid,
    };
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let form = u32::try_from(&store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok()?).ok()?;
        if form != Headphones.0 as u32 && form != Headset.0 as u32 {
            return None;
        }
        let id = store.GetValue(&property(DEVPKEY_Device_ContainerId)).ok()?;
        let container = PropVariantToGUID(&id).ok()?;
        if container == GUID::default()
            || container == GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff)
        {
            return None;
        }
        let value = store
            .GetValue(&property(DEVPKEY_Device_FriendlyName))
            .ok()?;
        let name = label(BSTR::try_from(&value).ok()?.to_string())?;
        Some(Endpoint {
            container,
            name,
            current,
        })
    }
}

struct Node(HDEVINFO, SP_DEVINFO_DATA);

impl Node {
    fn property<const N: usize>(&self, key: &DEVPROPKEY, expected: DEVPROPTYPE) -> Option<[u8; N]> {
        let mut data = [0; N];
        let mut kind = DEVPROPTYPE::default();
        let mut size = 0;
        unsafe {
            SetupDiGetDevicePropertyW(
                self.0,
                &self.1,
                key,
                &mut kind,
                Some(&mut data),
                Some(&mut size),
                0,
            )
        }
        .ok()?;
        (kind == expected && size as usize == N).then_some(data)
    }

    fn battery(&self) -> Option<u8> {
        let [level] = self.property::<1>(&BATTERY, DEVPROP_TYPE_BYTE)?;
        (level <= 100).then_some(level)
    }

    fn container(&self) -> Option<GUID> {
        let bytes = self.property::<16>(&DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID)?;
        Some(unsafe { bytes.as_ptr().cast::<GUID>().read_unaligned() })
    }

    fn instance(&self) -> Option<String> {
        let mut id = [0; 256];
        unsafe { SetupDiGetDeviceInstanceIdW(self.0, &self.1, Some(&mut id), None) }.ok()?;
        Some(wide(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_headsets_and_headphones_are_reported() {
        assert!(headphones(0x240418));
        assert!(headphones(0x200404));
        assert!(!headphones(0x240414)); // speaker
        assert!(!headphones(0x000580)); // pointing device
    }

    #[test]
    fn never_join_batteries_by_similar_names_or_partial_ids() {
        assert!(has_address(r"BTHENUM\DEV_A1B2C3D4E5F6\7&0", "A1B2C3D4E5F6"));
        assert!(has_address(
            r"BTHENUM\{test}\7&0&a1b2c3d4e5f6_C1",
            "A1B2C3D4E5F6"
        ));
        assert!(!has_address(r"DEV_A1B2C3D4E5F60", "A1B2C3D4E5F6"));
        assert!(!has_address(r"DEV_A1B2C3D4E5F7", "A1B2C3D4E5F6"));
    }
}
