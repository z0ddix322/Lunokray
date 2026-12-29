//! Use the same Windows controls a user would press in Explorer. Query only
//! exact, known buttons on explicit clicks. Never bring the taskbar forward,
//! click a coordinate, select an eject command or make an input setting change.
use crate::{
    bar::{Async, Bar},
    shell, system,
};
use windows::{
    Win32::{
        System::{Com::*, Variant::VARIANT},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{Interface, w},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Button {
    Keyboard,
    Pad,
    Pen,
    Eject,
}
impl Button {
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::Keyboard => &[
                "Сенсорная клавиатура",
                "Показать сенсорную клавиатуру",
                "Touch keyboard",
                "Show touch keyboard",
            ],
            Self::Pad => &[
                "Виртуальная сенсорная панель",
                "Виртуальный тачпад",
                "Сенсорная панель",
                "Virtual touchpad",
                "Touchpad",
            ],
            Self::Pen => &["Меню пера", "Pen menu"],
            Self::Eject => &[
                "Безопасное извлечение устройств и дисков",
                "Безопасное извлечение устройств и носителей",
                "Safely Remove Hardware and Eject Media",
            ],
        }
    }

    fn automation_id(self) -> &'static str {
        match self {
            Self::Eject => "NotifyItemIcon",
            _ => "SystemTrayIcon",
        }
    }

    // The Settings page can enable a missing system button. For removable
    // drives, This PC offers a separate, explicit Eject action.
    pub(super) fn fallback(self) -> (&'static str, &'static str) {
        match self {
            Self::Keyboard => (
                "ms-settings:taskbar",
                "Включите сенсорную клавиатуру в значках панели Windows",
            ),
            Self::Pad => (
                "ms-settings:taskbar",
                "Включите виртуальную сенсорную панель в значках Windows",
            ),
            Self::Pen => (
                "ms-settings:taskbar",
                "Включите меню пера в значках панели Windows",
            ),
            Self::Eject => (
                "shell:MyComputerFolder",
                "Выберите съёмный диск и нажмите «Извлечь»",
            ),
        }
    }

    fn find(self, api: &IUIAutomation) -> Option<IUIAutomationElement> {
        unsafe {
            let tray = shell::tray()?;
            let owner = shell::pid(tray);
            if owner == 0 {
                return None;
            }
            let mut names = Vec::new();
            for name in self.names() {
                names.push(Some(
                    api.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(*name))
                        .ok()?,
                ));
            }
            let titles = api.CreateOrConditionFromNativeArray(&names).ok()?;
            let kind = api
                .CreatePropertyCondition(
                    UIA_AutomationIdPropertyId,
                    &VARIANT::from(self.automation_id()),
                )
                .ok()?;
            let filter = api.CreateAndCondition(&kind, &titles).ok()?;
            let overflow = if self == Self::Eject {
                FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None)
                    .ok()
                    .filter(|h| shell::pid(*h) == owner)
            } else {
                None
            };
            let mut found = None;
            for host in [Some(tray), overflow].into_iter().flatten() {
                let bridge = FindWindowExW(
                    Some(host),
                    None,
                    w!("Windows.UI.Composition.DesktopWindowContentBridge"),
                    None,
                )
                .unwrap_or(host);
                if shell::pid(bridge) != owner {
                    return None;
                }
                let list = api
                    .ElementFromHandle(bridge)
                    .and_then(|el| el.FindAll(TreeScope_Descendants, &filter))
                    .ok()?;
                match list.Length().ok()? {
                    0 => continue,
                    1 if found.is_none() => {}
                    _ => return None,
                }
                let node = list.GetElement(0).ok()?;
                if node.CurrentProcessId().ok()? as u32 != owner
                    || !node.CurrentIsEnabled().ok()?.as_bool()
                    || !matches!(
                        node.CurrentClassName().ok()?.to_string().as_str(),
                        "SystemTray.NormalButton" | "SystemTray.AccentButton"
                    )
                {
                    return None;
                }
                found = Some(node);
            }
            found
        }
    }

    fn invoke(self) -> Option<()> {
        unsafe {
            let api: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = api.SetConnectionTimeout(500);
            let _ = api.SetTransactionTimeout(500);
            let node = self.find(&api)?;
            if self == Self::Eject {
                // Menu only. No operation on a drive or device.
                node.cast::<IUIAutomationElement3>()
                    .ok()?
                    .ShowContextMenu()
                    .ok()
            } else {
                node.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .and_then(|p| p.Invoke())
                    .ok()
            }
        }
    }
}

pub(super) fn open(bar: &mut Bar, button: Button) {
    // Let the previously focused text field receive touch input.
    bar.close(true);
    bar.hide_peek();
    let tx = bar.tx.clone();
    if std::thread::Builder::new()
        .name("system-button".into())
        .spawn(move || {
            let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            if !ready || button.invoke().is_none() {
                let (target, hint) = button.fallback();
                let message = if system::launch(target, "") {
                    hint
                } else {
                    "Не удалось открыть инструмент Windows"
                };
                let _ = tx.send(Async::ContextError(message));
            }
            if ready {
                unsafe { CoUninitialize() };
            }
        })
        .is_err()
    {
        bar.toast("Не удалось открыть инструмент Windows");
    }
}
