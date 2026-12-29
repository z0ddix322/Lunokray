//! Only endpoint names and routing are accessed on the COM worker.
//! The input picker never opens a capture stream.
use std::time::Duration;
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, EDataFlow, ERole, Headphones, Headset, IMMDevice,
            IMMDeviceEnumerator, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, eCapture,
            eConsole, eMultimedia, eRender,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, STGM_READ},
    },
    core::{BSTR, GUID},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub headphones: bool,
}

// PKEY_Device_FriendlyName from Functiondiscoverykeys_devpkey.h.
const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const READ_ERROR: &str = "Не удалось получить список устройств";
const DISCONNECTED: &str = "Устройство отключено";
const POLICY_ERROR: &str = "Windows не разрешила сменить устройство";
const ROLES: [ERole; 2] = [eConsole, eMultimedia];

fn enumerator() -> Result<IMMDeviceEnumerator, &'static str> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }
        .map_err(|_| READ_ERROR)
}

pub(crate) fn device_id(device: &IMMDevice) -> Option<String> {
    let ptr = unsafe { device.GetId() }.ok()?;
    if ptr.is_null() {
        return None;
    }
    let id = unsafe { ptr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    id.filter(|s| !s.is_empty())
}

#[derive(Copy, Clone, Default, PartialEq, Eq, Debug)]
pub enum Flow {
    #[default]
    Playback,
    Input,
}
impl Flow {
    fn native(self) -> EDataFlow {
        match self {
            Self::Playback => eRender,
            Self::Input => eCapture,
        }
    }
    fn fallback(self, index: usize) -> String {
        match self {
            Self::Playback => format!("{} {}", crate::i18n::tr("Устройство вывода"), index + 1),
            Self::Input => format!("{} {}", crate::i18n::tr("Микрофон"), index + 1),
        }
    }
}
fn current(devices: &IMMDeviceEnumerator, role: ERole, flow: Flow) -> Option<String> {
    let device = unsafe { devices.GetDefaultAudioEndpoint(flow.native(), role) }.ok()?;
    device_id(&device)
}

fn active(
    devices: &IMMDeviceEnumerator,
    flow: Flow,
) -> Result<Vec<(String, IMMDevice)>, &'static str> {
    let collection = unsafe { devices.EnumAudioEndpoints(flow.native(), DEVICE_STATE_ACTIVE) }
        .map_err(|_| READ_ERROR)?;
    let count = unsafe { collection.GetCount() }.map_err(|_| READ_ERROR)?;
    let mut result = vec![];
    for index in 0..count {
        // Devices can disappear part way through enumeration.
        let Ok(device) = (unsafe { collection.Item(index) }) else {
            continue;
        };
        if let Some(id) = device_id(&device) {
            result.push((id, device));
        }
    }
    Ok(result)
}

fn describe(device: &IMMDevice, index: usize, flow: Flow) -> (String, bool) {
    let properties = unsafe { device.OpenPropertyStore(STGM_READ) }.ok();
    let name = properties
        .as_ref()
        .and_then(|store| unsafe { store.GetValue(&FRIENDLY_NAME) }.ok())
        .and_then(|value| BSTR::try_from(&value).ok())
        .map(|s| s.to_string().trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| flow.fallback(index));
    let form = properties
        .as_ref()
        .and_then(|store| unsafe { store.GetValue(&PKEY_AudioEndpoint_FormFactor) }.ok())
        .and_then(|value| u32::try_from(&value).ok());
    let headphones = form.is_some_and(|v| v == Headphones.0 as u32 || v == Headset.0 as u32);
    (name, headphones)
}

pub fn list(flow: Flow) -> Result<Vec<Device>, &'static str> {
    let devices = enumerator()?;
    let selected =
        current(&devices, eMultimedia, flow).or_else(|| current(&devices, eConsole, flow));
    let mut result = Vec::new();
    for (index, (id, device)) in active(&devices, flow)?.into_iter().enumerate() {
        let (name, headphones) = describe(&device, index, flow);
        result.push(Device {
            current: selected.as_ref() == Some(&id),
            name,
            id,
            headphones,
        });
    }
    // Keep the order stable when there are two outputs with identical labels.
    result.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(result)
}

// Windows does not publish a setter on IMMDeviceEnumerator. Restrict the
// unregistered-in-metadata PolicyConfig ABI to this module and one specific
// IID. If unavailable, fail cleanly without registry or keystroke fallbacks.
mod policy {
    use super::*;
    use windows::core::{HRESULT, IUnknown_Vtbl, Interface, PCWSTR};

    const CLASS: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    windows_core::imp::define_interface!(
        IPolicyConfig,
        PolicyVtable,
        0xf8679f50_850a_41cf_9c72_430f290290c8
    );
    #[repr(C)]
    pub struct PolicyVtable {
        unknown: IUnknown_Vtbl,
        // GetMixFormat through SetPropertyValue for this IID.
        preceding: [usize; 10],
        set_default: unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT,
    }

    pub(super) fn acquire() -> Result<IPolicyConfig, &'static str> {
        unsafe { CoCreateInstance(&CLASS, None, CLSCTX_INPROC_SERVER) }.map_err(|_| POLICY_ERROR)
    }

    pub(super) fn set(policy: &IPolicyConfig, role: ERole, id: &str) -> Result<(), &'static str> {
        if !ROLES.contains(&role) || id.is_empty() || id.contains('\0') {
            return Err(POLICY_ERROR);
        }
        let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
        unsafe { (policy.vtable().set_default)(policy.as_raw(), PCWSTR(wide.as_ptr()), role).ok() }
            .map_err(|_| POLICY_ERROR)
    }
}

// Read back both roles, since successful dispatch does not mean the requested
// endpoint remains connected. Roll back only roles that we changed and that
// still point at the target, so a concurrent user selection is not overwritten.
fn switch(
    id: &str,
    read: impl Fn(ERole) -> Option<String>,
    set: impl Fn(ERole, &str) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let previous = ROLES.map(&read);
    let mut changed = [false; 2];
    let mut error = POLICY_ERROR;
    for (n, role) in ROLES.into_iter().enumerate() {
        if previous[n].as_deref() == Some(id) {
            continue;
        }
        if let Err(cause) = set(role, id) {
            error = cause;
            break;
        }
        changed[n] = true;
    }
    if (0..2).all(|n| changed[n] || previous[n].as_deref() == Some(id)) {
        for attempt in 0..8 {
            if attempt != 0 {
                std::thread::sleep(Duration::from_millis(32));
            }
            if ROLES
                .into_iter()
                .all(|role| read(role).as_deref() == Some(id))
            {
                return Ok(());
            }
        }
    }
    for (n, role) in ROLES.into_iter().enumerate().rev() {
        if changed[n]
            && let Some(old) = &previous[n]
            && read(role).as_deref() == Some(id)
        {
            let _ = set(role, old);
        }
    }
    Err(error)
}

pub fn select(id: &str, flow: Flow) -> Result<(), &'static str> {
    if id.is_empty() || id.contains('\0') {
        return Err(DISCONNECTED);
    }
    let devices = enumerator()?;
    let available = active(&devices, flow)?;
    if !available.iter().any(|(key, _)| key == id) {
        return Err(DISCONNECTED);
    }
    // Lazy activation avoids loading the setter for a no-op selection.
    let policy = std::cell::OnceCell::new();
    switch(
        id,
        |role| current(&devices, role, flow),
        |role, target| {
            let (key, device) = available
                .iter()
                .find(|(key, _)| key == target)
                .ok_or(DISCONNECTED)?;
            if unsafe { device.GetState() }.ok() != Some(DEVICE_STATE_ACTIVE) {
                return Err(DISCONNECTED);
            }
            let client = policy
                .get_or_init(policy::acquire)
                .as_ref()
                .map_err(|e| *e)?;
            policy::set(client, role, key)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn switch_only_non_current_output_roles() {
        let routes = RefCell::new(["A".to_owned(), "B".to_owned(), "Voice".to_owned()]);
        let writes = RefCell::new(Vec::new());
        let read = |r: ERole| Some(routes.borrow()[r.0 as usize].clone());
        let set = |r: ERole, id: &str| {
            writes.borrow_mut().push(r);
            routes.borrow_mut()[r.0 as usize] = id.to_owned();
            Ok(())
        };
        switch("B", read, set).unwrap();
        switch("B", read, set).unwrap();
        assert_eq!(&*writes.borrow(), &[eConsole]);
        assert_eq!(*routes.borrow(), ["B", "B", "Voice"]);
    }

    #[test]
    fn second_role_failure_undoes_only_our_changes() {
        for external in [false, true] {
            let routes = RefCell::new(["A".to_owned(), "B".to_owned()]);
            let count = Cell::new(0);
            let result = switch(
                "C",
                |r| Some(routes.borrow()[r.0 as usize].clone()),
                |r, id| {
                    count.set(count.get() + 1);
                    if r == eMultimedia {
                        if external {
                            routes.borrow_mut()[0] = "D".to_owned();
                        }
                        return Err(DISCONNECTED);
                    }
                    routes.borrow_mut()[0] = id.to_owned();
                    Ok(())
                },
            );
            assert_eq!(result, Err(DISCONNECTED));
            assert_eq!(count.get(), if external { 2 } else { 3 });
            assert_eq!(*routes.borrow(), [if external { "D" } else { "A" }, "B"]);
        }
    }

    #[test]
    fn endpoint_change_requires_confirmation() {
        let count = Cell::new(0);
        let result = switch(
            "C",
            |_| Some("A".to_owned()),
            |_, _| {
                count.set(count.get() + 1);
                Ok(())
            },
        );
        assert_eq!(result, Err(POLICY_ERROR));
        assert_eq!(count.get(), 2);
    }

    #[test]
    fn invalid_ids_do_not_open_com() {
        assert_eq!(select("", Flow::Playback), Err(DISCONNECTED));
        assert_eq!(select("fake\0suffix", Flow::Input), Err(DISCONNECTED));
    }

    #[test]
    #[ignore = "read-only check against local Core Audio service"]
    fn enumerate_real_outputs() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        let result = list(Flow::Playback).unwrap();
        let inputs = list(Flow::Input).unwrap();
        assert!(inputs.iter().filter(|d| d.current).count() <= 1);
        assert!(
            inputs
                .iter()
                .all(|d| !d.name.is_empty() && !d.id.is_empty())
        );
        assert!(
            result
                .iter()
                .all(|speaker| inputs.iter().all(|mic| speaker.id != mic.id))
        );
        println!(
            "input={} selected={}",
            inputs.len(),
            inputs.iter().filter(|d| d.current).count()
        );
        let unique: std::collections::HashSet<_> = result.iter().map(|d| d.id.as_str()).collect();
        let count = result.iter().filter(|d| d.current).count();
        let unnamed = result
            .iter()
            .filter(|d| d.name.starts_with("Устройство вывода "))
            .count();
        // Obtain the exact interface, without calling any setter.
        let setter_available = policy::acquire().is_ok();
        unsafe { CoUninitialize() };
        println!(
            "render={} default={} unnamed={unnamed} policy_interface={setter_available}",
            result.len(),
            count
        );
        assert!(count <= 1);
        assert!(
            result
                .iter()
                .all(|d| !d.name.is_empty() && !d.id.is_empty())
        );
        assert_eq!(unique.len(), result.len());
    }
}
