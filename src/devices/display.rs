//! Resolve the *current* physical output, including after desktop rearrangement.
//! Never map an external display to the laptop's global power policy.
use super::{Bounds, Brightness, Reply, Request, Write, panel, wide};
use std::{mem::size_of, time::Duration};
use windows::Win32::{
    Devices::Display::*,
    Foundation::{ERROR_SUCCESS, HANDLE, POINT},
    Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFOEXW, MonitorFromPoint,
    },
};

const MISSING: &str = "Экран не найден";
const CLONED: &str = "Несколько экранов в режиме повтора";
const NO_DDC: &str = "Проверьте DDC/CI в меню монитора";
const WRITE_FAILED: &str = "Не удалось изменить яркость";
const EXPIRED: &str = "Повторите настройку яркости";

pub(super) fn probe(job: Request) -> Reply {
    (job.bounds, run(job.bounds, job.write.as_ref()))
}

fn run(bounds: Bounds, write: Option<&Write>) -> Brightness {
    let (monitor, source) = logical_monitor(bounds).ok_or(MISSING)?;
    let (path, internal) = output(&source)?;
    if let Some(write) = write {
        write.check(&path)?;
    }
    let level = if internal {
        panel::brightness(&path, write)?
    } else {
        ddc(monitor, &path, write)?
    };
    Ok((path, level))
}

impl Write {
    pub(super) fn check(&self, path: &str) -> Result<(), &'static str> {
        if self.path != path || self.percent > 100 || self.at.elapsed() > Duration::from_secs(2) {
            return Err(EXPIRED);
        }
        Ok(())
    }
}

fn logical_monitor(b: Bounds) -> Option<(HMONITOR, String)> {
    if b.w <= 0 || b.h <= 0 {
        return None;
    }
    let point = POINT {
        x: b.x.checked_add(b.w / 2)?,
        y: b.y.checked_add(b.h / 2)?,
    };
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if monitor.is_invalid()
        || !unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) }.as_bool()
    {
        return None;
    }
    let rect = info.monitorInfo.rcMonitor;
    if (rect.left, rect.top, rect.right, rect.bottom)
        != (b.x, b.y, b.x.checked_add(b.w)?, b.y.checked_add(b.h)?)
    {
        return None;
    }
    Some((monitor, wide(&info.szDevice)))
}

fn output(name: &str) -> Result<(String, bool), &'static str> {
    let mut count = 0;
    let mut modes = 0;
    let flags = QDC_ONLY_ACTIVE_PATHS;
    if unsafe { GetDisplayConfigBufferSizes(flags, &mut count, &mut modes) } != ERROR_SUCCESS
        || !(1..=128).contains(&count)
        || !(1..=512).contains(&modes)
    {
        return Err(MISSING);
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); count as usize];
    let mut mode_info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    if unsafe {
        QueryDisplayConfig(
            flags,
            &mut count,
            paths.as_mut_ptr(),
            &mut modes,
            mode_info.as_mut_ptr(),
            None,
        )
    } != ERROR_SUCCESS
    {
        return Err(MISSING);
    }
    let mut target = None;
    for path in paths.into_iter().take(count as usize) {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo((&raw mut source).cast()) } != 0 {
            return Err(MISSING);
        }
        if wide(&source.viewGdiDeviceName).eq_ignore_ascii_case(name)
            && target.replace(path.targetInfo).is_some()
        {
            return Err(CLONED);
        }
    }
    let target = target.ok_or(MISSING)?;
    let mut device = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut device).cast()) } != 0 {
        return Err(MISSING);
    }
    let path = wide(&device.monitorDevicePath);
    if path.is_empty() {
        return Err(MISSING);
    }
    let internal = matches!(
        target.outputTechnology,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
    );
    Ok((path, internal))
}

struct Physical(HANDLE);

impl Drop for Physical {
    fn drop(&mut self) {
        let _ = unsafe { DestroyPhysicalMonitor(self.0) };
    }
}

impl Physical {
    fn open(monitor: HMONITOR) -> Result<Self, &'static str> {
        let mut count = 0;
        unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) }
            .map_err(|_| NO_DDC)?;
        if count != 1 {
            return Err(if count > 1 { CLONED } else { NO_DDC });
        }
        let mut list = [PHYSICAL_MONITOR::default()];
        unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut list) }.map_err(|_| NO_DDC)?;
        let handle = list[0].hPhysicalMonitor;
        if handle.is_invalid() {
            return Err(NO_DDC);
        }
        Ok(Self(handle))
    }

    fn read(&self) -> Result<Level, &'static str> {
        let (mut min, mut value, mut max) = (0, 0, 0);
        if unsafe { GetMonitorBrightness(self.0, &mut min, &mut value, &mut max) } == 0 {
            return Err(NO_DDC);
        }
        Level::new(min, value, max).ok_or("Недостоверный ответ монитора")
    }
}

// VCP brightness is a 16-bit value. Some displays use a nonzero minimum
// or a maximum other than 100. Only write inside the verified range.
struct Level {
    min: u32,
    value: u32,
    max: u32,
}

impl Level {
    fn new(min: u32, value: u32, max: u32) -> Option<Self> {
        (max > min && max <= u16::MAX as u32 && (min..=max).contains(&value)).then_some(Self {
            min,
            value,
            max,
        })
    }

    fn percent(&self) -> u8 {
        let span = self.max - self.min;
        (((self.value - self.min) * 100 + span / 2) / span) as u8
    }

    fn raw(&self, percent: u8) -> u32 {
        self.min + ((self.max - self.min) * percent as u32 + 50) / 100
    }
}

fn ddc(monitor: HMONITOR, path: &str, write: Option<&Write>) -> Result<u8, &'static str> {
    let device = Physical::open(monitor)?;
    let level = device.read()?;
    let Some(write) = write else {
        return Ok(level.percent());
    };
    write.check(path)?;
    let raw = level.raw(write.percent);
    if raw == level.value {
        return Ok(level.percent());
    }
    if unsafe { SetMonitorBrightness(device.0, raw) } == 0 {
        return Err(WRITE_FAILED);
    }
    // Never present a level the monitor has not confirmed.
    Ok(device.read()?.percent())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn raw_brightness_respects_nonstandard_ranges() {
        let level = Level::new(10, 110, 210).unwrap();
        assert_eq!(level.percent(), 50);
        assert_eq!(
            (level.raw(0), level.raw(50), level.raw(100)),
            (10, 110, 210)
        );
        assert_eq!(Level::new(0, 65535, 65535).unwrap().percent(), 100);
        assert_eq!(Level::new(0, 1, 3).unwrap().percent(), 33);
    }

    #[test]
    fn faulty_ddc_does_not_enable_writes() {
        for (min, value, max) in [(0, 0, 0), (3, 2, 10), (6, 11, 10), (0, 50, u32::MAX)] {
            assert!(Level::new(min, value, max).is_none());
        }
    }

    #[test]
    fn changed_or_expired_targets_are_never_written() {
        let mut write = Write {
            path: "A".into(),
            percent: 45,
            at: Instant::now(),
        };
        assert!(write.check("A").is_ok());
        assert!(write.check("B").is_err());
        write.at -= Duration::from_secs(3);
        assert!(write.check("A").is_err());
    }
}
