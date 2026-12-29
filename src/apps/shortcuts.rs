//! Resolve external drops on the catalog STA. Never launch, resolve via
//! tracking dialogs, or ask Explorer to move the user's original files.
use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::fs::MetadataExt;
use windows::Win32::{
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
    UI::Shell::{IShellLinkW, PropertiesSystem::IPropertyStore, ShellLink},
};
use windows::core::{BSTR, HSTRING, Interface};

fn local(s: &str) -> bool {
    local_path(s)
        && s.len() <= 32768
        && !s[3..].contains([':', '/', '*', '?', '<', '>', '|'])
        && !s.chars().any(char::is_control)
        && s[3..]
            .split('\\')
            .all(|c| !c.is_empty() && c != "." && c != ".." && !c.ends_with(['.', ' ']))
}
pub(super) fn allowed_link(s: &str) -> bool {
    local(s)
        && Path::new(s)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url"))
}
fn wide(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|&s| s == 0)?;
    String::from_utf16(&buf[..end]).ok()
}

fn tag(data: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

fn store(dir: &Path, source: &str, data: &[u8], ext: &str) -> Option<String> {
    use std::io::Write;
    fs::create_dir_all(dir).ok()?;
    let folder = fs::symlink_metadata(dir).ok()?;
    if !folder.is_dir() || folder.file_attributes() & 0x400 != 0 {
        return None;
    }
    let path = dir.join(format!("{:016x}.{ext}", tag((source.to_lowercase(), data))));
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if !meta.is_file()
            || meta.file_attributes() & 0x400 != 0
            || meta.len() != data.len() as u64
            || fs::read(&path).ok()?.as_slice() != data
        {
            return None;
        }
    } else if ext == "lnk" {
        // CopyFile keeps the shell shortcut's original metadata and zone.
        // Never overwrite an existing destination, even after a concurrent copy.
        use windows::Win32::Storage::FileSystem::CopyFileW;
        unsafe {
            CopyFileW(
                &HSTRING::from(source),
                &HSTRING::from(path.as_os_str()),
                true,
            )
        }
        .ok()?;
        if fs::read(&path).ok()?.as_slice() != data {
            let _ = fs::remove_file(path);
            return None;
        }
    } else {
        let mut out = fs::File::create_new(&path).ok()?;
        if out.write_all(data).is_err() {
            drop(out);
            let _ = fs::remove_file(path);
            return None;
        }
    }
    path.to_str().map(str::to_owned)
}

fn steam(data: &[u8]) -> Option<String> {
    let text = if let Some(data) = data.strip_prefix(&[0xff, 0xfe]) {
        if data.len() % 2 != 0 {
            return None;
        }
        String::from_utf16(
            &data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        )
        .ok()?
    } else {
        String::from_utf8_lossy(data).into_owned()
    };
    let mut urls = text.lines().filter_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        key.eq_ignore_ascii_case("URL").then_some(value.trim())
    });
    let text = urls.next()?.to_ascii_lowercase();
    let game = text
        .strip_prefix("steam://rungameid/")?
        .strip_suffix('/')
        .unwrap_or(&text["steam://rungameid/".len()..]);
    if urls.next().is_some()
        || !game.bytes().all(|c| c.is_ascii_digit())
        || game.parse::<u64>().ok()? == 0
    {
        return None;
    }
    Some(format!("steam://rungameid/{game}"))
}

fn by_model(catalog: &[App], model: &str) -> Option<App> {
    catalog
        .iter()
        .find(|a| {
            a.launch.starts_with(SHELL)
                && (a.model.eq_ignore_ascii_case(model)
                    || a.launch
                        .strip_prefix(SHELL)
                        .is_some_and(|s| s.eq_ignore_ascii_case(model)))
        })
        .cloned()
}

fn link(file: &str, data: &[u8], catalog: &[App], dir: &Path) -> Option<App> {
    let shortcut: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = shortcut.cast().ok()?;
    unsafe { persist.Load(&HSTRING::from(file), STGM_READ) }.ok()?;
    let model = shortcut
        .cast::<IPropertyStore>()
        .ok()
        .and_then(|store| unsafe { store.GetValue(&os::APP_ID) }.ok())
        .and_then(|v| BSTR::try_from(&v).ok())
        .map(|v| v.to_string())
        .unwrap_or_default();
    let mut buf = vec![0u16; 32768];
    let path = unsafe { shortcut.GetPath(&mut buf, std::ptr::null_mut(), 0) }
        .ok()
        .and_then(|_| wide(&buf))
        .unwrap_or_default();
    if path.is_empty()
        || (model.contains('!') && path.to_ascii_lowercase().contains("\\windowsapps\\"))
    {
        return (!model.is_empty())
            .then(|| by_model(catalog, &model))
            .flatten();
    }
    if !local(&path)
        || !is_exe(&path)
        || !Path::new(&path).is_file()
        || std::env::current_exe()
            .ok()
            .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&path))
    {
        return None;
    }
    buf.fill(0);
    unsafe { shortcut.GetArguments(&mut buf) }.ok()?;
    let args = wide(&buf)?;
    let id = if !model.trim().is_empty() {
        model
    } else if !args.trim().is_empty() {
        // Different profiles or games may share a launcher. Never put its
        // actual command line in app-pins.json or in the access keys.
        format!("shortcut.{:016x}", tag((path.to_lowercase(), args)))
    } else {
        pins::unambiguous(catalog, &path)
            .map(|a| a.model.clone())
            .unwrap_or_default()
    };
    let launch = store(dir, file, data, "lnk")?;
    Some(App::new(friendly(stem(file)), launch, path, id))
}

fn one(file: &str, catalog: &[App], dir: &Path) -> Option<App> {
    if let Some(model) = file.strip_prefix(SHELL) {
        return by_model(catalog, model);
    }
    if !local(file) || (!is_exe(file) && !allowed_link(file)) {
        return None;
    }
    let meta = fs::symlink_metadata(file).ok()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return None;
    }
    if is_exe(file) {
        if std::env::current_exe()
            .ok()
            .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(file))
        {
            return None;
        }
        return Some(
            pins::unambiguous(catalog, file)
                .cloned()
                .unwrap_or_else(|| App::executable(file)),
        );
    }
    if meta.len() == 0 || meta.len() > 1024 * 1024 {
        return None;
    }
    let data = fs::read(file).ok()?;
    if data.len() as u64 != meta.len() {
        return None;
    }
    if file.to_ascii_lowercase().ends_with(".url") {
        let uri = steam(&data)?;
        let cleaned = format!("[InternetShortcut]\r\nURL={uri}\r\n");
        let launch = store(dir, file, cleaned.as_bytes(), "url")?;
        return Some(App::new(friendly(stem(file)), launch, String::new(), uri));
    }
    link(file, &data, catalog, dir)
}
pub(super) fn resolve(sources: &[String], catalog: &[App], dir: &Path) -> Vec<App> {
    sources
        .iter()
        .take(32)
        .filter_map(|s| one(s, catalog, dir))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_apps_local_files_and_steam_game_ids() {
        for file in [
            r"\\server\app.lnk",
            r"C:\a\..\app.lnk",
            r"C:\file.pdf:app.lnk",
            r"C:\file.lnk ",
            r"C:\bad.cmd",
            "shell:AppsFolder\\unknown",
        ] {
            assert!(!allowed_link(file));
            assert!(one(file, &[], Path::new("")).is_none());
        }
        assert!(allowed_link(r"C:\Мой каталог\Моя игра.LNK"));
        assert_eq!(
            steam(b"[InternetShortcut]\r\nURL=steam://rungameid/123\r\n").as_deref(),
            Some("steam://rungameid/123")
        );
        for bad in [
            "https://example.invalid",
            "steam://run/3",
            "steam://rungameid/0",
            "steam://rungameid/5?args",
            "steam://rungameid/7\nURL=second",
        ] {
            assert!(steam(format!("URL={bad}").as_bytes()).is_none());
        }
    }

    #[test]
    fn real_shortcuts_keep_arguments_without_launching_or_moving_the_original() {
        let _apartment = os::Apartment::new();
        let dir = std::env::temp_dir().join(format!(
            "Lunokray-links-{}-{}",
            std::process::id(),
            tag(Instant::now())
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("Пример 1.lnk");
        let original = path.to_str().unwrap();
        let exe = explorer();
        let create = |args: &str| unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(&exe)).unwrap();
            l.SetArguments(&HSTRING::from(args)).unwrap();
            let pf: IPersistFile = l.cast().unwrap();
            pf.Save(&HSTRING::from(original), true).unwrap();
        };
        let copies = dir.join("Shortcuts");
        create("/select,Example");
        let bytes = fs::read(&path).unwrap();
        let app = one(original, &[], &copies).unwrap();
        assert_eq!(app.name, "Пример 1");
        assert_eq!(fs::read(&app.launch).unwrap(), bytes);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(one(original, &[], &copies).unwrap(), app);
        assert_ne!(app.launch, original);
        create("/select,Other");
        let second = one(original, &[], &copies).unwrap();
        assert_ne!(app.key, second.key);
        fs::remove_file(path).unwrap();
        assert!(Path::new(&app.launch).is_file());
        for link in [&app.launch, &second.launch] {
            fs::remove_file(link).unwrap();
        }
        fs::remove_dir(copies).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
