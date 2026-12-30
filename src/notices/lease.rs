//! The UI may ask the guardian to take over ordinary app banners only
//! while it has a working listener. Never put sender names or messages in
//! window properties. A stalled or paused listener releases the lease.
use super::banner_settings;
use crate::config::Config;
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        System::SystemInformation::GetTickCount64,
        UI::WindowsAndMessaging::{GetPropW, RemovePropW, SetPropW},
    },
    core::{PCWSTR, w},
};

const REQUEST: PCWSTR = w!("Lunokray.NoticePulse.1");
const RESULT: PCWSTR = w!("Lunokray.NoticeCount.1");

fn fresh(stamp: u64, now: u64) -> bool {
    stamp != 0 && stamp <= now && now - stamp <= 5200
}

pub(super) fn request(hwnd: HWND, enable: bool) {
    if hwnd.is_invalid() || crate::shell::pid(hwnd) != std::process::id() {
        return;
    }
    unsafe {
        let stamp = GetPropW(hwnd, REQUEST).0 as u64;
        if enable {
            let now = GetTickCount64().max(1);
            if stamp == 0 || now.abs_diff(stamp) >= 1000 {
                let _ = SetPropW(hwnd, REQUEST, Some(HANDLE(now as usize as _)));
            }
        } else if stamp != 0 {
            let _ = RemovePropW(hwnd, REQUEST);
            let _ = RemovePropW(hwnd, RESULT);
        }
    }
}

pub(crate) fn count(hwnd: HWND) -> Option<usize> {
    if hwnd.is_invalid() {
        return None;
    }
    unsafe { (GetPropW(hwnd, RESULT).0 as usize).checked_sub(1) }
}

#[derive(Default)]
pub(crate) struct Guard {
    settings: banner_settings::Session,
    authorized: bool,
    last_check: Option<u64>,
}

impl Guard {
    pub(crate) fn poll(&mut self, hwnd: HWND, paused: bool) {
        let now = unsafe { GetTickCount64() };
        let stamp = unsafe { GetPropW(hwnd, REQUEST).0 as u64 };
        if paused || !fresh(stamp, now) {
            self.last_check = None;
            self.authorized = false;
        } else if self
            .last_check
            .is_none_or(|t| now.saturating_sub(t) >= 12000)
        {
            // An HWND property alone must never suffice to opt a user in.
            let cfg = Config::load(&Config::path());
            self.authorized = cfg.exclusive_banners && cfg.windows_notices && cfg.notice_banners;
            self.last_check = Some(now);
        }
        self.settings.poll(self.authorized);
        let target = self.authorized.then(|| self.settings.count());
        if count(hwnd) != target {
            unsafe {
                if let Some(n) = target {
                    let _ = SetPropW(hwnd, RESULT, Some(HANDLE((n + 1) as _)));
                } else {
                    let _ = RemovePropW(hwnd, RESULT);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_missing_or_future_listener_pulse_cannot_hold_settings() {
        assert!(!fresh(0, 0));
        assert!(!fresh(0, 30));
        assert!(!fresh(300, 290));
        assert!(fresh(130, 5330));
        assert!(!fresh(130, 5331));
    }
}
