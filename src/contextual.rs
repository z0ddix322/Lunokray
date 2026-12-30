//! Right-click menus for the taskbar capsules. Entries are typed actions,
//! never file names parsed from window titles or other display strings.
use crate::{
    bar::{Async, Bar},
    layout::{APPS, CONTROL, DATE, MUSIC, N},
    system,
    ui::Cmd,
};
use std::path::PathBuf;
use windows::{
    Win32::{
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            SystemInformation::GetSystemDirectoryW,
        },
        UI::{
            Shell::{IShellDispatch4, Shell, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Panel(&'static str),
    Settings(&'static str),
    SystemFile(&'static str),
    Explorer,
    Terminal { elevated: bool },
    RunDialog,
    PowerDialog,
    Desktop,
    MediaFile,
    ToggleClock,
    Seconds,
    AutoHide,
}

type Item = (&'static str, &'static str, Choice);
type Menu = (&'static str, Vec<Item>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Bar,
    Start,
    Search,
    Tasks,
    Tray,
    Network,
    Bluetooth,
    Display,
    Volume,
    Power,
    Language,
    Hub,
    Notifications,
    Time,
    Media,
}

// The same ID can occur in an expanded panel (including navigation
// buttons). Intercept only actual taskbar buttons and known device tiles.
// In particular native tray icons and app jump lists retain their own paths.
fn zone(index: usize, id: &str, expanded: bool, page: &str) -> Option<Zone> {
    use Zone::*;
    if index >= N {
        return None;
    }
    if expanded {
        return match (index, page, id) {
            (CONTROL, "controls", "s:net") => Some(Network),
            (CONTROL, "controls", "s:bt") => Some(Bluetooth),
            (CONTROL, "controls", "s:power") => Some(Power),
            (CONTROL, "controls", "s:mute" | "s:audio" | "s:dial") => Some(Volume),
            (CONTROL, "controls" | "quick_power", "s:light" | "s:display" | "quick:slider") => {
                Some(Display)
            }
            (MUSIC, "music", "m:mute" | "m:volume" | "m:output" | "m:mixer" | "m:mixer-level") => {
                Some(Volume)
            }
            _ => None,
        };
    }
    match (crate::layout::family(index), id) {
        (_, "") => Some(Zone::Bar),
        (APPS, "s:launcher") => Some(Start),
        (APPS, "s:search") => Some(Search),
        (APPS, "s:windows") => Some(Tasks),
        (APPS, "s:widgets") => Some(Zone::Bar),
        (CONTROL, "s:tray") => Some(Tray),
        (CONTROL, "s:controls") => Some(Network),
        (CONTROL, "s:speaker" | "s:audio") => Some(Volume),
        (CONTROL, "s:power") => Some(Power),
        (CONTROL, "s:lang") => Some(Language),
        (CONTROL, "s:hub") => Some(Hub),
        (CONTROL, "s:notices") => Some(Notifications),
        (DATE, "s:clock" | "s:calendar" | "s:timer") => Some(Time),
        (MUSIC, "m:mixer") => Some(Volume),
        (MUSIC, s) if s.starts_with("m:") || s.starts_with("v:go:") => Some(Media),
        _ => None,
    }
}

#[derive(Default, Clone, Copy)]
struct Options {
    battery: bool,
    wifi: bool,
    seconds: bool,
    clock: bool,
    auto_hide: bool,
}

const MANAGER: Item = (
    "Диспетчер задач",
    "\u{e9d9}",
    Choice::SystemFile("taskmgr.exe"),
);
const TASKBAR: Item = (
    "Параметры панели задач",
    "\u{e713}",
    Choice::Settings("ms-settings:taskbar"),
);
const LOOK: Item = ("Настройки «Лунокрая»", "\u{e790}", Choice::Panel("look"));
const PLACE: Item = ("Расположение блоков", "\u{e8a7}", Choice::Panel("arrange"));
const AUDIO: Item = (
    "Выбор устройства звука",
    "\u{e7f6}",
    Choice::Panel("outputs"),
);
const MIXER: Item = (
    "Открыть микшер громкости",
    "\u{e9e9}",
    Choice::Settings("ms-settings:apps-volume"),
);
const NOTIFICATIONS: Item = (
    "Параметры уведомлений",
    "\u{ea8f}",
    Choice::Settings("ms-settings:notifications"),
);
const POWER: Item = (
    "Управление электропитанием",
    "\u{e7e8}",
    Choice::Settings("ms-settings:powersleep"),
);
const NETWORK: Item = (
    "Сеть и Интернет",
    "\u{e774}",
    Choice::Settings("ms-settings:network-status"),
);
const DIAGNOSE: Item = (
    "Устранение неполадок",
    "\u{e90f}",
    Choice::Settings("ms-settings:troubleshoot"),
);

fn items(place: Zone, o: Options) -> Menu {
    use Choice::*;
    match place {
        Zone::Start => {
            let mut rows = vec![(
                "Установленные приложения",
                "\u{e71d}",
                Settings("ms-settings:appsfeatures"),
            )];
            if o.battery {
                rows.push(("Центр мобильности", "\u{e7f8}", SystemFile("mblctr.exe")));
            }
            rows.extend([
                POWER,
                ("Просмотр событий", "\u{e9d5}", SystemFile("eventvwr.msc")),
                ("Система", "\u{e770}", Settings("ms-settings:about")),
                ("Диспетчер устройств", "\u{e772}", SystemFile("devmgmt.msc")),
                (
                    "Сетевые подключения",
                    "\u{e968}",
                    Settings("ms-settings:network-status"),
                ),
                ("Управление дисками", "\u{eda2}", SystemFile("diskmgmt.msc")),
                (
                    "Управление компьютером",
                    "\u{e7f4}",
                    SystemFile("compmgmt.msc"),
                ),
                ("Терминал", "\u{e756}", Terminal { elevated: false }),
                (
                    "Терминал (Администратор)",
                    "\u{ea18}",
                    Terminal { elevated: true },
                ),
                MANAGER,
                ("Параметры", "\u{e713}", Settings("ms-settings:")),
                ("Проводник", "\u{e8b7}", Explorer),
                ("Поиск", "\u{e721}", Panel("search")),
                ("Выполнить…", "\u{e768}", RunDialog),
                ("Завершение работы или выход…", "\u{e7e8}", PowerDialog),
                ("Рабочий стол", "\u{e7f4}", Desktop),
            ]);
            ("Пуск", rows)
        }
        Zone::Bar => (
            "Панель задач",
            vec![
                MANAGER,
                TASKBAR,
                LOOK,
                ("Размеры и отступы", "\u{e9e9}", Panel("sizes")),
                ("Галерея стилей", "\u{e771}", Panel("gallery")),
                ("Цвет и прозрачность", "\u{e790}", Panel("colors")),
                PLACE,
                ("Кнопки и поведение панели", "\u{e9d2}", Panel("taskbar")),
                ("Системные инструменты", "\u{e765}", Panel("system_tools")),
                ("Рабочий стол", "\u{e7f4}", Desktop),
                ("Темы блоков и цвет", "\u{e790}", Panel("themes")),
                ("Glass и обои", "\u{e91b}", Panel("style")),
                if o.auto_hide {
                    ("Отключить автоскрытие", "\u{e70e}", AutoHide)
                } else {
                    ("Скрывать панель автоматически", "\u{e70d}", AutoHide)
                },
            ],
        ),
        Zone::Search => (
            "Поиск",
            vec![
                MANAGER,
                TASKBAR,
                (
                    "Разрешения поиска",
                    "\u{e72e}",
                    Settings("ms-settings:search-permissions"),
                ),
                ("Поиск в «Лунокрае»", "\u{e721}", Panel("search")),
                LOOK,
            ],
        ),
        Zone::Tasks => (
            "Представление задач",
            vec![
                MANAGER,
                TASKBAR,
                (
                    "Многозадачность",
                    "\u{e7c4}",
                    Settings("ms-settings:multitasking"),
                ),
                ("Все окна", "\u{e8a7}", Panel("windows")),
                ("Рабочий стол", "\u{e7f4}", Desktop),
                LOOK,
            ],
        ),
        Zone::Tray => (
            "Системный трей",
            vec![
                ("Показать скрытые значки", "\u{e70e}", Panel("tray")),
                TASKBAR,
                NOTIFICATIONS,
                LOOK,
            ],
        ),
        Zone::Network => {
            let mut rows = vec![DIAGNOSE, NETWORK];
            if o.wifi {
                rows.push((
                    "Параметры Wi-Fi",
                    "\u{e701}",
                    Settings("ms-settings:network-wifi"),
                ));
            }
            rows.extend([
                (
                    "Дополнительные параметры сети",
                    "\u{e968}",
                    Settings("ms-settings:network-advancedsettings"),
                ),
                ("Сетевые подключения", "\u{e774}", SystemFile("ncpa.cpl")),
                ("Быстрые настройки", "\u{e9e9}", Panel("controls")),
            ]);
            ("Сеть", rows)
        }
        Zone::Bluetooth => (
            "Bluetooth",
            vec![
                (
                    "Параметры Bluetooth",
                    "\u{e702}",
                    Settings("ms-settings:bluetooth"),
                ),
                (
                    "Подключённые устройства",
                    "\u{e772}",
                    Settings("ms-settings:connecteddevices"),
                ),
                DIAGNOSE,
            ],
        ),
        Zone::Display => (
            "Экран",
            vec![
                (
                    "Параметры экрана",
                    "\u{e7f4}",
                    Settings("ms-settings:display"),
                ),
                (
                    "Доп. параметры дисплея",
                    "\u{e7f8}",
                    Settings("ms-settings:display-advanced"),
                ),
                (
                    "Ночной свет",
                    "\u{e708}",
                    Settings("ms-settings:nightlight"),
                ),
                POWER,
            ],
        ),
        Zone::Volume => (
            "Звук",
            vec![
                DIAGNOSE,
                MIXER,
                ("Параметры звука", "\u{e767}", Settings("ms-settings:sound")),
                AUDIO,
                (
                    "Параметры микрофона",
                    "\u{e720}",
                    Settings("ms-settings:sound-defaultinputproperties"),
                ),
                (
                    "Панель управления звуком",
                    "\u{e9e9}",
                    SystemFile("mmsys.cpl"),
                ),
            ],
        ),
        Zone::Power => {
            let mut rows = vec![
                POWER,
                (
                    "Схемы электропитания",
                    "\u{e945}",
                    SystemFile("powercfg.cpl"),
                ),
            ];
            if o.battery {
                rows.push((
                    "Экономия заряда",
                    "\u{e859}",
                    Settings("ms-settings:batterysaver"),
                ));
            }
            rows.push(("Питание и яркость", "\u{e706}", Panel("quick_power")));
            ("Питание", rows)
        }
        Zone::Language => (
            "Язык и раскладка",
            vec![
                (
                    "Язык и регион",
                    "\u{e774}",
                    Settings("ms-settings:regionlanguage"),
                ),
                (
                    "Параметры ввода",
                    "\u{e765}",
                    Settings("ms-settings:typing"),
                ),
                (
                    "Параметры клавиатуры",
                    "\u{e92e}",
                    Settings("ms-settings:keyboard-advanced"),
                ),
                PLACE,
            ],
        ),
        Zone::Hub => (
            "Быстрый доступ",
            vec![
                ("Сегодня", "\u{e787}", Panel("hub")),
                ("Календарь", "\u{e787}", Panel("calendar")),
                MANAGER,
                TASKBAR,
                LOOK,
            ],
        ),
        Zone::Notifications => (
            "Уведомления",
            vec![
                NOTIFICATIONS,
                (
                    "Фокусировка",
                    "\u{e708}",
                    Settings("ms-settings:quiethours"),
                ),
                ("Источники «Лунокрая»", "\u{e774}", Panel("notices_access")),
                ("Открыть уведомления", "\u{ea8f}", Panel("notices")),
            ],
        ),
        Zone::Time => (
            "Дата и время",
            vec![
                (
                    "Настроить дату и время",
                    "\u{e917}",
                    Settings("ms-settings:dateandtime"),
                ),
                NOTIFICATIONS,
                if o.clock {
                    ("Скрыть дату и время", "\u{e890}", ToggleClock)
                } else {
                    ("Показывать дату и время", "\u{e823}", ToggleClock)
                },
                if o.seconds {
                    ("Скрыть секунды", "\u{e823}", Seconds)
                } else {
                    ("Показывать секунды", "\u{e823}", Seconds)
                },
                ("Часы и таймер", "\u{e917}", Panel("clock")),
                ("Календарь", "\u{e787}", Panel("calendar")),
            ],
        ),
        Zone::Media => (
            "Музыка и видео",
            vec![
                ("Открыть плеер", "\u{e768}", Panel("music")),
                ("Картинка в картинке", "\u{e8a7}", Panel("pip")),
                ("Открыть аудио или видео…", "\u{e8e5}", MediaFile),
                AUDIO,
                MIXER,
            ],
        ),
    }
}

pub fn menu(bar: &mut Bar, index: usize, id: &str) -> bool {
    let Some(place) = zone(index, id, bar.expanded() == Some(index), bar.page) else {
        return false;
    };
    let (title, items) = items(
        place,
        Options {
            battery: bar.devices.state.battery == Some(true),
            wifi: bar.status.wifi
                || bar.status.wifi_radio.is_some()
                || bar.devices.state.wifi == Some(true),
            seconds: bar.cfg.seconds,
            clock: bar.cfg.taskbar.clock,
            auto_hide: bar.cfg.auto_hide,
        },
    );
    let cmds = bar.apps.context_menu(title, items);
    bar.execute(cmds);
    true
}

// Resolve system tools by absolute path. No command interpreter, typed
// input, or executable search through the current directory is needed.
fn system_dir() -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if !(1..buffer.len()).contains(&len) {
        return None;
    }
    Some(PathBuf::from(String::from_utf16(&buffer[..len]).ok()?))
}

fn terminal(elevated: bool) -> bool {
    let alias = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(r"Microsoft\WindowsApps\wt.exe"))
        .filter(|p| p.symlink_metadata().is_ok());
    let Some(path) = alias
        .or_else(|| system_dir().map(|dir| dir.join(r"WindowsPowerShell\v1.0\powershell.exe")))
    else {
        return false;
    };
    let verb = if elevated { w!("runas") } else { w!("open") };
    let file = HSTRING::from(path.to_string_lossy().as_ref());
    unsafe {
        ShellExecuteW(
            None,
            verb,
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}

fn shell_dialog(choice: Choice) -> bool {
    unsafe {
        let Ok(shell): windows::core::Result<IShellDispatch4> =
            CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        match choice {
            Choice::RunDialog => shell.FileRun().is_ok(),
            // Windows presents its own dialog. Never supply a shutdown
            // option or perform a power action on the user's behalf.
            Choice::PowerDialog => shell.ShutdownWindows().is_ok(),
            Choice::Desktop => shell.ToggleDesktop().is_ok(),
            _ => false,
        }
    }
}

fn external(choice: Choice) -> bool {
    use Choice::*;
    match choice {
        Settings(uri) => system::launch(uri, ""),
        SystemFile(name) => {
            system_dir().is_some_and(|dir| system::launch(&dir.join(name).to_string_lossy(), ""))
        }
        Explorer => system_dir()
            .and_then(|dir| dir.parent().map(|root| root.join("explorer.exe")))
            .is_some_and(|file| system::launch(&file.to_string_lossy(), "")),
        Terminal { elevated } => terminal(elevated),
        RunDialog | PowerDialog | Desktop => shell_dialog(choice),
        Panel(_) | MediaFile | Seconds | ToggleClock | AutoHide => false,
    }
}

pub fn execute(bar: &mut Bar, choice: Choice) {
    use Choice::*;
    match choice {
        Panel(page) => bar.switch(page),
        Seconds | ToggleClock | AutoHide => {
            if choice == Seconds {
                bar.cfg.seconds = !bar.cfg.seconds;
                bar.cfg.taskbar.clock = true;
            } else if choice == ToggleClock {
                bar.cfg.taskbar.clock = !bar.cfg.taskbar.clock;
            } else {
                bar.cfg.auto_hide = !bar.cfg.auto_hide;
            }
            bar.close(true);
            bar.settings_changed();
        }
        MediaFile => bar.execute(vec![Cmd::Close, Cmd::FilePicker]),
        _ => {
            bar.close(false);
            if bar.safe {
                return;
            }
            // Shell dialogs and the optional UAC prompt can wait for the user.
            // Keep the frame loop and the tray watchdog running independently.
            let tx = bar.tx.clone();
            let result = std::thread::Builder::new()
                .name("context-menu".into())
                .spawn(move || {
                    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                    let ok = ready && external(choice);
                    if ready {
                        unsafe { CoUninitialize() };
                    }
                    if !ok {
                        let message = if matches!(choice, Terminal { elevated: true }) {
                            "Терминал с правами администратора не открыт"
                        } else {
                            "Не удалось открыть выбранное средство Windows"
                        };
                        let _ = tx.send(Async::ContextError(message));
                    }
                });
            if result.is_err() {
                bar.toast("Не удалось запустить команду");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        apps::Apps,
        layout::body,
        ui::{Event, Kind, Ui, WHITE},
    };
    use std::collections::HashSet;

    const ZONES: [Zone; 15] = [
        Zone::Bar,
        Zone::Start,
        Zone::Search,
        Zone::Tasks,
        Zone::Tray,
        Zone::Network,
        Zone::Bluetooth,
        Zone::Display,
        Zone::Volume,
        Zone::Power,
        Zone::Language,
        Zone::Hub,
        Zone::Notifications,
        Zone::Time,
        Zone::Media,
    ];

    #[test]
    fn strip_controls_have_distinct_menus() {
        for (index, id, expected) in [
            (APPS, "s:launcher", Zone::Start),
            (APPS, "s:search", Zone::Search),
            (APPS, "s:windows", Zone::Tasks),
            (CONTROL, "s:speaker", Zone::Volume),
            (CONTROL, "s:tray", Zone::Tray),
            (CONTROL, "s:notices", Zone::Notifications),
            (CONTROL, "s:lang", Zone::Language),
            (CONTROL, "s:hub", Zone::Hub),
            (CONTROL, "s:controls", Zone::Network),
            (DATE, "s:calendar", Zone::Time),
            (DATE, "s:timer", Zone::Time),
            (DATE, "s:clock", Zone::Time),
            (MUSIC, "m:pill", Zone::Media),
            (MUSIC, "m:local:3:prev", Zone::Media),
            (MUSIC, "v:go:fixture", Zone::Media),
        ] {
            assert_eq!(zone(index, id, false, ""), Some(expected), "{id}");
            assert_eq!(zone(index, id, false, "appmenu"), Some(expected), "{id}");
        }
        for slot in 0..N {
            assert_eq!(zone(slot, "", false, ""), Some(Zone::Bar));
            assert_eq!(zone(slot, "", true, "calendar"), None);
        }
    }

    #[test]
    fn app_icons_tray_owners_and_editors_keep_their_own_events() {
        for (index, id, expanded, page) in [
            (APPS, "a:t:9", false, ""),
            (APPS, "a:more", false, ""),
            (APPS, "a:g:2", true, "launcher"),
            (APPS, "a:q", true, "search"),
            (CONTROL, "tray:item:0", true, "tray"),
            (CONTROL, "tray:item:5", false, ""),
            (CONTROL, "s:controls", true, "look"),
            (CONTROL, "s:close", true, "controls"),
            (MUSIC, "m:next", true, "music"),
            (MUSIC, "s:launcher", true, "hub"),
            (MUSIC, "v:go:fixture", true, "pip"),
            (DATE, "p:edit", true, "calendar"),
            (N, "a:m:1", false, "appmenu"),
            (N + 1, "", false, ""),
        ] {
            assert_eq!(zone(index, id, expanded, page), None, "{id}");
        }
        for (id, expected) in [
            ("s:power", Zone::Power),
            ("s:net", Zone::Network),
            ("s:bt", Zone::Bluetooth),
            ("s:light", Zone::Display),
            ("s:audio", Zone::Volume),
        ] {
            assert_eq!(zone(CONTROL, id, true, "controls"), Some(expected));
        }
    }

    #[test]
    fn win_x_dialogs_and_hardware_dependent_rows_are_explicit() {
        use Choice::*;
        let desktop = Options::default();
        let laptop = Options {
            battery: true,
            wifi: true,
            ..desktop
        };
        let choices = |place, opts| {
            items(place, opts)
                .1
                .into_iter()
                .map(|t| t.2)
                .collect::<Vec<_>>()
        };
        let win_x = choices(Zone::Start, desktop);
        assert_eq!(win_x.len(), 17);
        assert_eq!(choices(Zone::Start, laptop).len(), 18);
        assert!(win_x.ends_with(&[RunDialog, PowerDialog, Desktop]));
        assert!(win_x.contains(&Terminal { elevated: true }));
        assert!(!win_x.contains(&SystemFile("mblctr.exe")));
        assert!(!choices(Zone::Network, desktop).contains(&Settings("ms-settings:network-wifi")));
        assert!(choices(Zone::Network, laptop).contains(&Settings("ms-settings:network-wifi")));
        assert!(choices(Zone::Power, laptop).contains(&Settings("ms-settings:batterysaver")));
        for place in [Zone::Bar, Zone::Search, Zone::Tasks] {
            assert!(choices(place, desktop).starts_with(&[MANAGER.2, TASKBAR.2]));
        }
        for page in ["sizes", "gallery", "colors"] {
            assert!(choices(Zone::Bar, desktop).contains(&Panel(page)));
        }
        assert!(choices(Zone::Volume, desktop).contains(&MIXER.2));
        assert!(choices(Zone::Time, desktop).contains(&NOTIFICATIONS.2));
    }

    #[test]
    fn every_rendered_row_routes_to_its_own_typed_choice_offline() {
        // Decode the actual hit targets. No command is executed on Windows.
        let mut apps = Apps::offline();
        for place in ZONES {
            for on in [false, true] {
                let (title, rows) = items(
                    place,
                    Options {
                        battery: on,
                        wifi: on,
                        seconds: on,
                        clock: on,
                        auto_hide: on,
                    },
                );
                let mut labels = HashSet::new();
                for &(label, icon, choice) in &rows {
                    assert!(labels.insert(label) && !icon.is_empty() && !label.is_empty());
                    match choice {
                        Choice::Panel(page) => assert_ne!(body(page), (0., 0.)),
                        Choice::Settings(uri) => assert!(uri.starts_with("ms-settings:")),
                        Choice::SystemFile(file) => {
                            assert!(!file.contains(['/', '\\', ' ', ':']));
                            assert!([".exe", ".msc", ".cpl"].iter().any(|e| file.ends_with(e)));
                        }
                        Choice::Terminal { elevated: true } | Choice::PowerDialog => {
                            assert_eq!(place, Zone::Start);
                        }
                        _ => {}
                    }
                }
                let commands = apps.context_menu(title, rows.clone());
                assert!(matches!(commands.as_slice(), [Cmd::Open("appmenu")]));
                apps.open("appmenu");
                let (w, h) = apps.menu_size();
                let mut ui = Ui::new(w, h, WHITE);
                apps.draw(&mut ui, "appmenu");
                let buttons: Vec<_> = ui
                    .hits
                    .iter()
                    .filter(|hit| hit.id.starts_with("a:m:"))
                    .collect();
                assert_eq!(buttons.len(), rows.len(), "{title}");
                for (button, (_, _, choice)) in buttons.iter().zip(rows) {
                    let r = button.rect;
                    assert!(r.y >= 0. && r.y + r.h <= h);
                    let click = Event {
                        id: button.id.clone(),
                        x: 2.,
                        y: 2.,
                        kind: Kind::Click,
                    };
                    let result = apps.event(&click);
                    assert!(
                        matches!(result.as_slice(), [Cmd::Context(c)] if *c == choice),
                        "{title} {choice:?}"
                    );
                }
            }
        }
    }
}
