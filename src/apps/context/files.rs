//! File shell actions always originate from a menu click. Do not query
//! the filesystem during drawing or pass user-entered text as arguments.
use super::*;
use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            SHOP_FILEPATH, SHObjectProperties, SHOpenFolderAndSelectItems, SHParseDisplayName,
            ShellExecuteW,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::apps) enum FileCommand {
    Properties,
    Reveal,
    AsAdmin,
    NewWindow,
    Private,
}

pub(in crate::apps) struct FileCommands {
    tx: mpsc::Sender<&'static str>,
    rx: mpsc::Receiver<&'static str>,
}
impl FileCommands {
    pub(in crate::apps) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }
}

fn local_file(path: &str) -> bool {
    local_path(path)
        && !path[3..].contains([':', '/', '*', '?', '<', '>', '|'])
        && !path.chars().any(char::is_control)
        && path[3..]
            .split('\\')
            .all(|s| !s.is_empty() && s != "." && s != "..")
}
fn reveal_item(target: &HSTRING) -> bool {
    let mut pidl = std::ptr::null_mut();
    let parsed = unsafe { SHParseDisplayName(target, None, &raw mut pidl, 0, None) };
    // A complete item ID with no children opens its parent and selects
    // the exact item, including names with commas and spaces.
    let ok = parsed.is_ok()
        && !pidl.is_null()
        && unsafe { SHOpenFolderAndSelectItems(pidl, None, 0) }.is_ok();
    if !pidl.is_null() {
        unsafe { CoTaskMemFree(Some(pidl.cast())) };
    }
    ok
}
impl Apps {
    pub(in crate::apps) fn file_result(&self, hit: &filesearch::Hit, reveal: bool) -> Vec<Cmd> {
        if !self.interactive || !self.searching() || !self.files.hits().contains(hit) {
            return vec![];
        }
        let tx = self.file_commands.tx.clone();
        let hit = hit.clone();
        let started = thread::Builder::new()
            .name("file-result".into())
            .spawn(move || {
                let _sta = os::Apartment::new();
                if !hit.still_local() {
                    let _ = tx.send("Файл больше недоступен");
                    return;
                }
                if reveal {
                    if !reveal_item(&HSTRING::from(hit.path.as_os_str())) {
                        let _ = tx.send("Не удалось показать файл в Проводнике");
                    }
                } else if !hit
                    .path
                    .to_str()
                    .is_some_and(|p| crate::system::launch(p, ""))
                {
                    let _ = tx.send("Не удалось открыть выбранный файл");
                }
            });
        if started.is_ok() {
            vec![Cmd::Close]
        } else {
            vec![Cmd::Toast("Не удалось открыть выбранный файл".into())]
        }
    }
}

fn desktop_exe(app: &App) -> Option<&str> {
    let path = if is_exe(&app.exe) {
        app.exe.as_str()
    } else {
        app.launch.as_str()
    };
    (app.can_launch()
        && local_file(path)
        && is_exe(path)
        && !app.model.contains('!')
        && !path.to_ascii_lowercase().contains("\\windowsapps\\"))
    .then_some(path)
}

fn file(app: &App) -> Option<&str> {
    desktop_exe(app).or_else(|| {
        (local_file(&app.launch) && app.launch.to_ascii_lowercase().ends_with(".lnk"))
            .then_some(&app.launch)
    })
}

fn browser(app: &App) -> Option<(&'static str, &'static str, &'static str)> {
    match stem(desktop_exe(app)?).to_ascii_lowercase().as_str() {
        "chrome" | "brave" => Some(("--new-window", "--incognito", "Новое окно инкогнито")),
        "msedge" => Some(("--new-window", "--inprivate", "Новое окно InPrivate")),
        "firefox" => Some((
            "-new-window about:blank",
            "-private-window",
            "Новое приватное окно",
        )),
        _ => None,
    }
}

pub(super) fn launch_items(menu: &mut Menu, app: &App, running: bool) {
    if let Some((_, _, name)) = browser(app) {
        menu.program(
            "Новое окно",
            "\u{e8a7}",
            Action::Program(FileCommand::NewWindow),
        );
        menu.program(name, "\u{e72e}", Action::Program(FileCommand::Private));
    } else {
        let text = if !running {
            "Открыть"
        } else if app.exe.eq_ignore_ascii_case(&explorer()) {
            "Новое окно"
        } else {
            "Запустить ещё раз"
        };
        menu.program(text, "\u{e710}", Action::Launch);
    }
}

fn may_elevate(app: &App) -> bool {
    desktop_exe(app).is_some_and(|path| !path.eq_ignore_ascii_case(&explorer()))
}

pub(super) fn file_items(menu: &mut Menu, app: &App) {
    if file(app).is_none() {
        return;
    }
    menu.program(
        "Расположение файла",
        "\u{e8da}",
        Action::Program(FileCommand::Reveal),
    );
    menu.program(
        "Свойства",
        "\u{e946}",
        Action::Program(FileCommand::Properties),
    );
    if may_elevate(app) {
        menu.program(
            "Запуск от имени администратора",
            "\u{ea18}",
            Action::Program(FileCommand::AsAdmin),
        );
    }
}

impl Apps {
    pub fn take_menu_error(&mut self) -> Option<&'static str> {
        self.file_commands.rx.try_recv().ok()
    }
    pub(in crate::apps) fn program_command(&mut self, app: &App, command: FileCommand) -> Vec<Cmd> {
        if !self.interactive {
            return vec![];
        }
        let Some(path) = file(app) else {
            return vec![Cmd::Close, Cmd::Toast("Нет файла приложения".into())];
        };
        match command {
            FileCommand::NewWindow | FileCommand::Private => {
                let Some((new, private, _)) = browser(app) else {
                    return vec![Cmd::Close];
                };
                let args = if command == FileCommand::NewWindow {
                    new
                } else {
                    private
                };
                return vec![Cmd::Close, Cmd::Launch(path.to_owned(), args.into())];
            }
            FileCommand::AsAdmin if !may_elevate(app) => return vec![Cmd::Close],
            _ => {}
        }
        let tx = self.file_commands.tx.clone();
        let path = path.to_owned();
        let mut cmds = vec![Cmd::Close];
        // Shell property sheets and UAC can block their caller. They must
        // never stall rendering, the input loop or the taskbar guard.
        let result = thread::Builder::new()
            .name("app-properties".into())
            .spawn(move || {
                let _sta = os::Apartment::new();
                if !Path::new(&path).is_file() {
                    let _ = tx.send("Файл приложения не найден");
                    return;
                }
                let target = HSTRING::from(path.as_str());
                match command {
                    FileCommand::Reveal => {
                        if !reveal_item(&target) {
                            let _ = tx.send("Не удалось показать файл в Проводнике");
                        }
                    }
                    FileCommand::Properties => {
                        if !unsafe {
                            SHObjectProperties(None, SHOP_FILEPATH, &target, PCWSTR::null())
                        }
                        .as_bool()
                        {
                            let _ = tx.send("Не удалось открыть свойства файла");
                        }
                    }
                    FileCommand::AsAdmin => {
                        // The Windows shell owns the normal consent prompt.
                        // Never pass arguments, accept a shortcut or retry a refusal.
                        let result = unsafe {
                            ShellExecuteW(
                                None,
                                w!("runas"),
                                &target,
                                PCWSTR::null(),
                                PCWSTR::null(),
                                SW_SHOWNORMAL,
                            )
                        };
                        if result.0 as isize <= 32 {
                            let _ =
                                tx.send("Запуск от имени администратора отменён или недоступен");
                        }
                    }
                    FileCommand::NewWindow | FileCommand::Private => {}
                }
            });
        if result.is_err() {
            cmds.push(Cmd::Toast("Не удалось открыть команду приложения".into()));
        }
        cmds
    }
}
