//! Only the acceptance harness owns this IFolderView2, its three entries
//! and its non-interactive desktop. Never enumerate interactive selections.
use super::{
    content::{self, Body},
    scene, selection,
};
use std::{fs::File, io::Write};
use windows::Win32::UI::Shell::{IFolderView2, IShellItem, SVGIO_ALLVIEW, SVGIO_SELECTION};

pub(crate) fn check_folder(folder: &IFolderView2) -> bool {
    if crate::shell::tray().is_some() {
        return false;
    }
    let save = std::env::var("LUNOKRAY_REVIEW_FILE_PREVIEW").as_deref() == Ok("1");
    let result = exercise(folder, save);
    if save {
        let report = serde_json::json!({"ok":result.is_ok(),"error":result.err(),"size":[674,508]});
        if let Ok(mut out) = File::create_new("private-preview.json") {
            let _ = writeln!(out, "{report}");
        }
    }
    result.is_ok()
}

fn sample(key: &str, frame: (u32, u32, Vec<u8>), save: bool) -> Result<(), &'static str> {
    let (w, h, pixels) = frame;
    if w != 674
        || h != 508
        || pixels.len() != w as usize * h as usize * 4
        || !pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0)
    {
        return Err("empty frame");
    }
    if save {
        File::create_new(format!("private-preview-{key}.bgra"))
            .and_then(|mut file| file.write_all(&pixels))
            .map_err(|_| "frame output")?;
    }
    Ok(())
}

fn exercise(folder: &IFolderView2, save: bool) -> Result<(), &'static str> {
    let root = std::env::current_dir()
        .map_err(|_| "working directory")?
        .join("private-folder");
    let counts = || unsafe {
        folder.ItemCount(SVGIO_ALLVIEW).ok() == Some(3)
            && folder.ItemCount(SVGIO_SELECTION).ok() == Some(1)
    };
    if !counts() {
        return Err("unexpected fixture");
    }
    let (start, _) = selection::selected(folder, None).ok_or("selection")?;
    if start.path.parent() != Some(root.as_path()) {
        return Err("unexpected selection");
    }
    let mut seen = 0;
    for index in 0..3 {
        let item: IShellItem = unsafe { folder.GetItem(index) }.map_err(|_| "item")?;
        let (info, item) = selection::describe(item, None, None).ok_or("item path")?;
        if info.path.parent() != Some(root.as_path()) {
            return Err("unexpected parent");
        }
        let (bit, key) = match info.path.file_name().and_then(|s| s.to_str()) {
            Some("child") => (1, "folder"),
            Some("first.txt") => (2, "text"),
            Some("second.txt") => (4, "second"),
            _ => return Err("unexpected name"),
        };
        let card = content::read(&info.path, &item);
        match &card.body {
            Body::Folder(rows, false) if bit == 1 && rows.is_empty() => (),
            Body::Text(lines, false)
                if bit != 1 && lines.len() == 1 && lines[0] == "Private folder fixture" => {}
            _ => return Err("different content"),
        }
        sample(key, scene::capture(&card).map_err(|_| "paint item")?, save)?;
        seen |= bit;
    }
    let (end, _) = selection::selected(folder, None).ok_or("selection lost")?;
    if seen != 7 || start != end || !counts() {
        return Err("selection changed");
    }
    sample(
        "gallery",
        super::preview().map_err(|_| "paint gallery")?,
        save,
    )
}
