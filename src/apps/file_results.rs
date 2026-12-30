//! File results share the launcher's stable action tokens and keyboard focus.
//! Use item names and parent paths as plain text in all locales.
use super::{filesearch::Hit, *};
use crate::i18n::{pick, tr};

fn glyph(hit: &Hit) -> &'static str {
    if hit.directory {
        return "\u{e8b7}";
    }
    match hit
        .path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" | "webp" | "jpg" | "jpeg" | "bmp" | "gif" | "heic" | "avif" => "\u{e91b}",
        "mkv" | "mp4" | "mov" | "wmv" | "avi" | "webm" => "\u{e714}",
        "flac" | "mp3" | "wav" | "ogg" | "m4a" => "\u{e8d6}",
        "zip" | "7z" | "rar" | "tar" | "gz" => "\u{f012}",
        _ => "\u{e8a5}",
    }
}
fn kind(hit: &Hit) -> String {
    if hit.directory {
        return tr("Папка").into();
    }
    hit.path
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| s.chars().count() <= 8)
        .map(str::to_uppercase)
        .unwrap_or_else(|| pick("Файл", "File", "文件").to_owned())
}
fn crop(s: &str, width: usize) -> String {
    let count = s.chars().count();
    if count <= width {
        return s.to_owned();
    }
    let keep = width * 2 / 5;
    let start: String = s.chars().take(keep).collect();
    let end: String = s.chars().skip(count - (width - keep - 1)).collect();
    format!("{start}…{end}")
}
fn parent(hit: &Hit, width: usize) -> String {
    crop(
        hit.path.parent().and_then(Path::to_str).unwrap_or_default(),
        width,
    )
}

impl Apps {
    pub(crate) fn preview_files(&mut self) -> bool {
        if self.interactive
            || !self.profile.as_os_str().is_empty()
            || !self.searching()
            || self.query != "Luna"
        {
            return false;
        }
        let hits = [
            (r"D:\Studio\Luna.pdf", false),
            (r"C:\Users\Demo\Documents\Luna.pdf", false),
            (r"D:\Studio\Luna 2026", true),
            (r"D:\Studio\Luna colors.png", false),
            (r"C:\Users\Demo\Videos\Luna motion.mp4", false),
            (r"D:\Photos\Luna sky.jpg", false),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (path, directory))| Hit {
            path: path.into(),
            directory,
            score: 1024 + i as i32,
        })
        .collect();
        self.files.preview(&self.query, hits);
        self.refresh_results();
        true
    }

    pub(crate) fn stop_search(&mut self) {
        self.files.set("", true);
        self.files_only = false;
        self.results
            .retain(|entry| !matches!(entry.action, Action::Found(_)));
    }

    pub(super) fn rescan_files(&mut self) {
        if self.interactive && self.searching() && !self.query.trim().is_empty() {
            self.files.set("", true);
            self.files.set(&self.query, true);
            self.refresh_results();
        }
    }

    pub(super) fn add_files(&self, results: &mut Vec<(i32, Entry)>) {
        for hit in self.files.hits() {
            let Some(name) = hit.path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            // Preserve exact app/window matches and calculator results.
            // A filename match outranks loose aliases and initials.
            let score = match hit.score / 1024 {
                0 => 6,
                1 => 9,
                2 => 16,
                3 => 24,
                4 => 29,
                _ => 36,
            };
            results.push((
                score,
                Entry::new(
                    name,
                    kind(hit),
                    glyph(hit),
                    None,
                    Action::Found(hit.clone()),
                ),
            ));
        }
    }

    pub(super) fn draw_filters(&self, ui: &mut Ui, y: f32) {
        let n = self.files.hits().len();
        let count = if n == 60 {
            String::from("60+")
        } else {
            n.to_string()
        };
        for (x, w, on, id, label) in [
            (
                4.,
                91.,
                !self.files_only,
                "a:all",
                pick("Все", "All", "全部").to_owned(),
            ),
            (
                100.,
                124.,
                self.files_only,
                "a:files",
                format!("{}  {}", pick("Файлы", "Files", "文件"), count),
            ),
        ] {
            ui.rect(
                x,
                y + 3.,
                w,
                29.,
                12.,
                if on { ui.accent } else { 0x15ffffff },
            );
            ui.raw_button(id, x, y + 3., w, 29., 12., &label);
            ui.raw_center(
                x,
                y + 3.,
                w,
                29.,
                &label,
                12.9,
                if on { crate::ui::INK } else { WHITE },
                600,
            );
        }
        let status = if self.files.busy() {
            pick("Поиск…", "Searching…", "搜索中…").to_owned()
        } else {
            format!("{} · {}", tr("Найдено"), self.results.len())
        };
        ui.raw_center(227., y, 130., 35., &status, 12.4, GREY, 500);
    }
}

pub(super) fn draw_row(ui: &mut Ui, id: &str, entry: &Entry, hit: &Hit, y: f32) {
    ui.raw_button(id, 0., y, 438., 38., 12., &hit.path.to_string_lossy());
    ui.icon(
        0.,
        y,
        42.,
        38.,
        entry.icon,
        18.,
        if hit.directory { 0xffffcd76 } else { ui.accent },
    );
    ui.raw_text(
        45.,
        y + 0.5,
        325.,
        20.,
        &crop(&entry.label, 42),
        13.3,
        WHITE,
        550,
    );
    ui.raw_text(45., y + 18.5, 338., 18., &parent(hit, 53), 11.2, DIM, 400);
    ui.raw_center(372., y, 63., 38., &entry.info, 11.4, GREY, 500);
}

pub(super) fn preview(ui: &mut Ui, entry: &Entry, hit: &Hit, y: f32, height: f32) {
    let token = entry.result_token();
    let actions = y + height - 46.;
    let side = if height < 220. { 38. } else { 55. };
    let top = y + (height - 90. - 53. - side) * 0.5;
    ui.rect(449., y, 243., height, 19., SURFACE);
    ui.rect(570.5 - side * 0.5, top, side, side, side * 0.32, 0x1cffffff);
    ui.icon(
        570.5 - side * 0.5,
        top,
        side,
        side,
        entry.icon,
        side * 0.53,
        if hit.directory { 0xffffcd76 } else { ui.accent },
    );
    ui.raw_center(
        455.,
        top + side + 3.,
        231.,
        26.,
        &crop(&entry.label, 27),
        14.,
        WHITE,
        600,
    );
    ui.raw_center(
        455.,
        top + side + 29.,
        231.,
        20.,
        &parent(hit, 33),
        11.8,
        GREY,
        400,
    );
    ui.raw_hit(
        "a:fileinfo",
        452.,
        y + 1.,
        237.,
        height - 90.,
        &hit.path.to_string_lossy(),
    );
    preview_action(
        ui,
        &format!("a:loc:{token}"),
        actions - 40.,
        "\u{e838}",
        "Расположение файла",
        false,
    );
    preview_action(
        ui,
        &format!("a:file:{token}"),
        actions,
        "\u{e8a7}",
        entry.name(),
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(dir: &str, score: i32) -> Entry {
        let hit = Hit {
            path: PathBuf::from(dir).join("Проект 2026.pdf"),
            directory: false,
            score,
        };
        Entry::new(
            "Проект 2026.pdf",
            kind(&hit),
            glyph(&hit),
            None,
            Action::Found(hit),
        )
    }
    #[test]
    fn stable_identity_includes_path_not_transient_rank() {
        let first = file(r"C:\first", 9);
        let same = file(r"C:\first", 3000);
        let other = file(r"D:\second", 9);
        assert_eq!(first.result_token(), same.result_token());
        assert_ne!(first.result_token(), other.result_token());
        assert!(crop("Документы в очень длинной папке 💻.pdf", 18).ends_with(".pdf"));
    }

    #[test]
    fn expired_entries_cannot_open_an_item_or_its_parent() {
        let mut a = Apps::offline();
        a.open("launcher");
        a.change("проект");
        let entry = file(r"D:\folder", 1);
        assert!(a.entry_event(entry.clone(), &Kind::Right).is_empty());
        a.set_interactive(true);
        assert!(a.entry_event(entry.clone(), &Kind::Click).is_empty());
        assert!(a.entry_event(entry, &Kind::Right).is_empty());
    }
}
