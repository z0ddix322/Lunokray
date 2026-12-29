//! Internal panels. WMI instance names are matched to the selected display's
//! device interface, never the first monitor returned by the provider.
use super::Write;
use windows::{
    Win32::System::{
        Com::*,
        Ole::{
            SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize, SafeArrayGetLBound,
            SafeArrayGetUBound,
        },
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::{VARIANT, VT_ARRAY, VT_I4, VT_UI1, VT_UI4},
        Wmi::*,
    },
    core::{BSTR, PCWSTR, w},
};

const NO_PANEL: &str = "Windows не сообщает яркость экрана";
const NO_CONTROL: &str = "Windows не меняет яркость экрана";
const READ: &str = "SELECT * FROM WmiMonitorBrightness WHERE Active=TRUE";
const METHODS: &str = "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE";

pub(super) fn brightness(path: &str, write: Option<&Write>) -> Result<u8, &'static str> {
    let id = panel_id(path).ok_or(NO_PANEL)?;
    let service = local_service().ok_or(NO_PANEL)?;
    let current = active(&service, READ, &id).ok_or(NO_PANEL)?;
    let value = read(&current).ok_or(NO_PANEL)?;
    let Some(write) = write else {
        return Ok(value);
    };
    let allowed = property(&current, w!("Level")).ok_or(NO_CONTROL)?;
    let level = nearest(&allowed, write.percent).ok_or(NO_CONTROL)?;
    if level == value {
        return Ok(value);
    }
    let method = active(&service, METHODS, &id).ok_or(NO_CONTROL)?;
    let relative = text(&method, w!("__RELPATH")).ok_or(NO_CONTROL)?;
    let input = arguments(&service, level).ok_or(NO_CONTROL)?;
    write.check(path)?;
    let mut result = None;
    unsafe {
        service.ExecMethod(
            &relative,
            &BSTR::from("WmiSetBrightness"),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            &input,
            Some(&mut result),
            None,
        )
    }
    .map_err(|_| NO_CONTROL)?;
    if result.and_then(|out| number(&out, w!("ReturnValue"))) != Some(0) {
        return Err(NO_CONTROL);
    }
    active(&service, READ, &id)
        .and_then(|row| read(&row))
        .ok_or(NO_PANEL)
}

fn panel_id(path: &str) -> Option<String> {
    let (device, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    let mut parts = device.split('#');
    if !parts.next()?.eq_ignore_ascii_case("DISPLAY")
        || parts.next()?.is_empty()
        || parts.next()?.is_empty()
        || parts.next().is_some()
    {
        return None;
    }
    Some(device.replace('#', "\\").to_ascii_uppercase())
}

fn matches_id(id: &str, instance: &str) -> bool {
    let instance = instance.to_ascii_uppercase();
    instance == id
        || instance
            .strip_prefix(id)
            .and_then(|s| s.strip_prefix('_'))
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn local_service() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let service = locator
            .ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &empty,
                &empty,
                &empty,
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &empty,
                None,
            )
            .ok()?;
        // Scope impersonation to this local proxy. Never change process-wide COM security.
        CoSetProxyBlanket(
            &service,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(service)
    }
}

fn active(service: &IWbemServices, query: &str, id: &str) -> Option<IWbemClassObject> {
    let rows = unsafe {
        service.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_ENSURE_LOCATABLE,
            None,
        )
    }
    .ok()?;
    let mut found = None;
    for _ in 0..32 {
        let mut row = [None];
        let mut count = 0;
        let status = unsafe { rows.Next(400, &mut row, &mut count) };
        if status.0 == WBEM_S_FALSE.0 && count == 0 {
            return found;
        }
        if status.0 != WBEM_S_NO_ERROR.0 || count != 1 {
            return None;
        }
        let row = row[0].take()?;
        let instance = text(&row, w!("InstanceName"))?.to_string();
        if matches_id(id, &instance) && found.replace(row).is_some() {
            return None;
        }
    }
    None
}

fn property(row: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { row.Get(name, 0, &mut value, None, None) }.ok()?;
    Some(value)
}

fn text(row: &IWbemClassObject, name: PCWSTR) -> Option<BSTR> {
    BSTR::try_from(&property(row, name)?).ok()
}

fn number(row: &IWbemClassObject, name: PCWSTR) -> Option<u32> {
    let value = property(row, name)?;
    if !matches!(value.vt(), VT_UI1 | VT_I4 | VT_UI4) {
        return None;
    }
    u32::try_from(&value).ok()
}

fn read(row: &IWbemClassObject) -> Option<u8> {
    number(row, w!("CurrentBrightness"))
        .filter(|v| *v <= 100)
        .map(|v| v as u8)
}

fn nearest(levels: &VARIANT, percent: u8) -> Option<u8> {
    if levels.vt() != (VT_ARRAY | VT_UI1) {
        return None;
    }
    // The VARIANT owns this SAFEARRAY for the duration of the read.
    unsafe {
        let array = levels.Anonymous.Anonymous.Anonymous.parray;
        if array.is_null() || SafeArrayGetDim(array) != 1 || SafeArrayGetElemsize(array) != 1 {
            return None;
        }
        let from = SafeArrayGetLBound(array, 1).ok()?;
        let to = SafeArrayGetUBound(array, 1).ok()?;
        if !(0..=100).contains(&to.checked_sub(from)?) {
            return None;
        }
        let mut nearest: Option<u8> = None;
        for index in from..=to {
            let mut value = 0u8;
            SafeArrayGetElement(array, &index, (&raw mut value).cast()).ok()?;
            if value <= 100 && nearest.is_none_or(|v| value.abs_diff(percent) < v.abs_diff(percent))
            {
                nearest = Some(value);
            }
        }
        nearest
    }
}

fn arguments(service: &IWbemServices, level: u8) -> Option<IWbemClassObject> {
    let mut class = None;
    let mut signature = None;
    unsafe {
        service
            .GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut class),
                None,
            )
            .ok()?;
        class?
            .GetMethod(
                w!("WmiSetBrightness"),
                0,
                &mut signature,
                std::ptr::null_mut(),
            )
            .ok()?;
        let input = signature?.SpawnInstance(0).ok()?;
        input.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
        input
            .Put(w!("Brightness"), 0, &VARIANT::from(level), 0)
            .ok()?;
        Some(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_matching_display_instance_is_eligible_for_wmi() {
        let id = panel_id(r"\\?\DISPLAY#ABC123#4&42&0&UID1#{test}").unwrap();
        assert!(matches_id(&id, r"DISPLAY\abc123\4&42&0&UID1_0"));
        assert!(!matches_id(&id, r"DISPLAY\ABC123\4&42&0&UID10_0"));
        assert!(!matches_id(&id, r"DISPLAY\ABC123\4&42&0&UID1_suffix"));
        assert!(panel_id(r"\\?\DISPLAY#ABC123#{test}").is_none());
        assert!(panel_id("").is_none());
    }
}
