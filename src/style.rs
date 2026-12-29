//! Appearance and the local wallpaper library. No file IO while drawing.
use crate::{
    bar::{Async, Bar},
    config::Config,
    layout::CONTROL,
    system,
    ui::*,
    views::header,
    wallpaper::Controller,
};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows::Win32::System::Com::*;

const NAMES: [&str; 4] = ["Полярное сияние", "Закат", "Сапфир", "Снег"];
const PAGE: usize = 5;
pub(crate) fn poster(i: usize) -> &'static Image {
    static IMAGES: OnceLock<[Image; 4]> = OnceLock::new();
    &IMAGES.get_or_init(|| {
        [
            include_bytes!("../assets/aurora.bgra"),
            include_bytes!("../assets/dusk.bgra"),
            include_bytes!("../assets/sapphire.bgra"),
            include_bytes!("../assets/snow.bgra"),
        ]
        .map(|b: &[u8; 256 * 144 * 4]| Image::new(256, 144, b.to_vec()))
    })[i.min(NAMES.len() - 1)]
}
fn title(file: &Path) -> String {
    file.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}
fn selection(o: &Config) -> String {
    if !o.live_desktop {
        "Фон Windows".into()
    } else if let Some(f) = o.wallpaper_file() {
        title(f)
    } else {
        NAMES[o.wallpaper_palette.min(3) as usize].into()
    }
}
fn toggle(ui: &mut Ui, id: &str, label: &str, y: f32, on: bool) {
    ui.button(id, 3., y, ui.width - 6., 44., 15., label);
    ui.text(14., y, ui.width - 86., 44., label, 15., WHITE, 600);
    let x = ui.width - 53.;
    ui.rect(
        x,
        y + 11.,
        38.,
        22.,
        11.,
        if on { ui.accent } else { 0xff474857 },
    );
    ui.rect(
        if on { x + 19. } else { x + 3. },
        y + 14.,
        16.,
        16.,
        8.,
        if on { INK } else { WHITE },
    );
}
fn segments(
    ui: &mut Ui,
    id: &str,
    options: [&str; 3],
    current: Option<u8>,
    x: f32,
    y: f32,
    width: f32,
) {
    let cell = (width - 8.) / 3.;
    ui.rect(x, y, width, 39., 13., 0x64030611);
    for (i, name) in options.iter().enumerate() {
        let left = x + 4. + i as f32 * cell;
        let selected = current == Some(i as u8);
        if selected {
            ui.rect(left, y + 4., cell, 31., 10., ui.accent);
        }
        ui.button(&format!("{id}{i}"), left, y + 4., cell, 31., 10., name);
        ui.center(
            left,
            y + 4.,
            cell,
            31.,
            name,
            13.2,
            if selected { INK } else { WHITE },
            if selected { 600 } else { 400 },
        );
    }
}
pub fn entry(ui: &mut Ui, o: &Config, wall: &Controller) {
    ui.rect(0., 44., 360., 53., 17., CARD);
    if let Some(file) = o.wallpaper_file() {
        if let Some(img) = wall.thumbnails.get(file) {
            ui.image(9., 52., 66., 37., 10., img);
        } else {
            ui.icon(
                9.,
                52.,
                66.,
                37.,
                if system::is_video(file) {
                    "\u{e714}"
                } else {
                    "\u{eb9f}"
                },
                18.,
                ui.accent,
            );
        }
    } else {
        ui.image(9., 52., 66., 37., 10., poster(o.wallpaper_palette as usize));
    }
    ui.text(87., 49., 229., 22., "Glass и обои", 14.2, WHITE, 600);
    ui.text(87., 71., 229., 19., &selection(o), 12.5, GREY, 400);
    ui.icon(322., 44., 31., 53., "\u{e76c}", 14., WHITE);
    ui.button(
        "s:style",
        0.,
        44.,
        360.,
        53.,
        17.,
        "Эффект стекла и живой рабочий стол",
    );
}
pub fn desktop(ui: &mut Ui, o: &Config, wall: &Controller) {
    header(ui, "Glass и обои", "s:look");
    ui.rect(0., 44., 392., 100., 18., CARD);
    toggle(ui, "w:glass", "Эффект стекла", 44., o.glass);
    segments(
        ui,
        "w:level:",
        ["Лёгкое", "Баланс", "Плотное"],
        o.glass.then_some(o.glass_level.saturating_sub(1)),
        12.,
        92.,
        368.,
    );
    ui.rect(0., 154., 392., 143., 18., CARD);
    toggle(ui, "w:live", "Живой рабочий стол", 154., o.live_desktop);
    for (i, name) in NAMES.iter().enumerate() {
        let x = 12. + 94. * i as f32;
        let selected =
            o.live_desktop && o.wallpaper_choice.is_none() && o.wallpaper_palette as usize == i;
        if selected {
            ui.rect(x - 2., 200., 90., 54., 12., ui.accent);
        }
        ui.image(x, 202., 86., 50., 10., poster(i));
        if selected {
            ui.rect(x + 61., 207., 20., 20., 10., ui.accent);
            ui.icon(x + 61., 207., 20., 20., "\u{e73e}", 12., INK);
        }
        let label = if i == 0 { "Сияние" } else { *name };
        ui.center(
            x,
            254.,
            86.,
            34.,
            label,
            13.5,
            if selected { ui.accent } else { WHITE },
            if selected { 600 } else { 400 },
        );
        ui.button(&format!("w:scene:{i}"), x - 2., 200., 90., 90., 12., name);
    }
    ui.rect(0., 306., 392., 44., 15., CARD);
    toggle(
        ui,
        "w:snow",
        "Падающий снег",
        306.,
        o.live_desktop && o.snowfall(),
    );
    let file = o.wallpaper_file();
    if let Some(file) = file {
        if o.live_desktop && o.snowfall() {
            ui.button(
                "w:snow-rate",
                205.,
                311.,
                119.,
                34.,
                11.,
                "Изменить скорость снега",
            );
            ui.rect(205., 311., 119., 34., 11., 0x1fffffff);
            let name = ["Медленно", "Обычно", "Быстро"][o.wallpaper_speed.min(2) as usize];
            ui.center(205., 311., 92., 34., name, 12.6, WHITE, 500);
            ui.icon(294., 311., 24., 34., "\u{e72c}", 12., ui.accent);
        }
        ui.rect(0., 360., 392., 48., 14., CARD);
        let video = system::is_video(file);
        if let Some(img) = wall.thumbnails.get(file) {
            ui.image(7., 367., 60., 34., 9., img);
        } else {
            ui.icon(
                7.,
                360.,
                60.,
                48.,
                if video { "\u{e714}" } else { "\u{eb9f}" },
                17.,
                ui.accent,
            );
        }
        ui.text(77., 362., 258., 23., &title(file), 13., WHITE, 600);
        ui.text(
            77.,
            384.,
            258.,
            18.,
            if video {
                "По кругу · без звука"
            } else {
                "Фотография · по размеру экрана"
            },
            12.,
            GREY,
            400,
        );
    } else {
        segments(
            ui,
            "w:speed:",
            ["Медленно", "Обычно", "Быстро"],
            Some(o.wallpaper_speed),
            0.,
            364.,
            335.,
        );
    }
    if file.is_none_or(system::is_video) || o.snowfall() {
        let play = o.wallpaper_paused || !o.live_desktop;
        ui.rect(344., 363., 46., 42., 14., CARD);
        ui.button(
            "w:pause",
            344.,
            363.,
            46.,
            42.,
            14.,
            if play {
                "Запустить обои"
            } else {
                "Приостановить обои"
            },
        );
        ui.icon(
            344.,
            363.,
            46.,
            42.,
            if play { "\u{e768}" } else { "\u{e769}" },
            16.,
            WHITE,
        );
    }
    ui.rect(0., 418., 203., 48., 15., ui.accent);
    ui.button(
        "w:add",
        0.,
        418.,
        203.,
        48.,
        15.,
        "Выбрать видео или изображение с компьютера",
    );
    ui.icon(9., 418., 36., 48., "\u{e710}", 15., INK);
    ui.text(49., 418., 151., 48., "Добавить свои", 14., INK, 600);
    ui.rect(211., 418., 181., 48., 15., CARD);
    ui.button(
        "w:files",
        211.,
        418.,
        181.,
        48.,
        15.,
        "Выбрать из своей коллекции",
    );
    ui.center(
        211.,
        418.,
        157.,
        48.,
        &format!(
            "{} · {}",
            crate::i18n::tr("Мои обои"),
            o.wallpaper_files.len()
        ),
        13.5,
        WHITE,
        600,
    );
    ui.icon(355., 418., 31., 48., "\u{e76c}", 13., WHITE);
    let (info, error) = wall.summary(o);
    ui.rect(
        5.,
        487.,
        7.,
        7.,
        3.5,
        if error {
            0xffffa698
        } else if o.live_desktop {
            0xff80e1bd
        } else {
            GREY
        },
    );
    ui.text(
        20.,
        477.,
        372.,
        25.,
        info,
        12.7,
        if error { 0xffffb9ae } else { WHITE },
        500,
    );
    ui.text(
        20.,
        501.,
        372.,
        21.,
        if file.is_some_and(|p| !system::is_video(p)) && !o.snowfall() {
            "Фото заполняет экран с сохранением пропорций"
        } else {
            "Под игрой или развёрнутым окном анимация на паузе"
        },
        12.,
        GREY,
        400,
    );
}
pub fn library(ui: &mut Ui, o: &Config, wall: &Controller) {
    header(ui, "Мои обои", "s:style");
    let list = &o.wallpaper_files;
    let page = wall.page.min(list.len().saturating_sub(1) / PAGE);
    if list.is_empty() {
        ui.rect(0., 47., 392., 285., 20., CARD);
        ui.icon(0., 83., 392., 88., "\u{eb9f}", 52., ui.accent);
        ui.center(
            10.,
            175.,
            372.,
            36.,
            "Добавьте любимые обои",
            17.,
            WHITE,
            600,
        );
        ui.center(
            10.,
            214.,
            372.,
            26.,
            "Видео или картинку с компьютера",
            13.5,
            GREY,
            400,
        );
    }
    for (row, (index, file)) in list
        .iter()
        .enumerate()
        .skip(page * PAGE)
        .take(PAGE)
        .enumerate()
    {
        let y = 45. + row as f32 * 63.;
        let on = o.live_desktop && o.wallpaper_choice == Some(index);
        let video = system::is_video(file);
        let name = title(file);
        ui.rect(0., y, 392., 56., 15., if on { 0xff35334b } else { CARD });
        if let Some(img) = wall.thumbnails.get(file) {
            ui.image(8., y + 8., 71., 40., 9., img);
            if on {
                ui.rect(60., y + 5., 20., 20., 10., ui.accent);
                ui.icon(60., y + 5., 20., 20., "\u{e73e}", 11., INK);
            }
        } else {
            ui.rect(
                8.,
                y + 8.,
                71.,
                40.,
                10.,
                if on { ui.accent } else { 0x16ffffff },
            );
            ui.icon(
                8.,
                y + 8.,
                71.,
                40.,
                if on {
                    "\u{e73e}"
                } else if video {
                    "\u{e714}"
                } else {
                    "\u{eb9f}"
                },
                17.,
                if on { INK } else { ui.accent },
            );
        }
        ui.raw_text(90., y + 5., 249., 24., &name, 13.7, WHITE, 600);
        ui.text(
            90.,
            y + 29.,
            249.,
            21.,
            if wall.failed_file.as_ref() == Some(file) {
                "Файл недоступен · повторить"
            } else if on {
                "На рабочем столе"
            } else if video {
                "Видео · без звука"
            } else {
                "Изображение"
            },
            12.,
            GREY,
            400,
        );
        ui.button(&format!("w:use:{index}"), 0., y, 344., 56., 15., &name);
        ui.button(
            &format!("w:forget:{index}"),
            344.,
            y + 7.,
            42.,
            42.,
            13.,
            "Убрать из списка, оставив файл на диске",
        );
        ui.icon(344., y + 7., 42., 42., "\u{e711}", 13., GREY);
    }
    if list.len() > PAGE {
        ui.center(
            100.,
            359.,
            192.,
            34.,
            &format!("{} / {}", page + 1, list.len().div_ceil(PAGE)),
            13.,
            WHITE,
            500,
        );
        for (x, id, enabled, glyph, name) in [
            (0., "w:prev", page > 0, "\u{e76b}", "Назад"),
            (
                347.,
                "w:next",
                (page + 1) * PAGE < list.len(),
                "\u{e76c}",
                "Вперёд",
            ),
        ] {
            if enabled {
                ui.button(id, x, 358., 45., 36., 11., name);
            }
            ui.icon(
                x,
                358.,
                45.,
                36.,
                glyph,
                15.,
                if enabled { WHITE } else { GREY },
            );
        }
    }
    ui.rect(0., 404., 392., 46., 15., ui.accent);
    ui.button(
        "w:add",
        0.,
        404.,
        392.,
        46.,
        15.,
        "Выбрать файл с компьютера",
    );
    ui.center(0., 404., 392., 46., "Добавить свои обои", 14., INK, 600);
    ui.text(
        2.,
        459.,
        390.,
        23.,
        "Крестик убирает обои из списка. Файл остаётся на диске",
        12.3,
        GREY,
        400,
    );
}

fn use_file(cfg: &mut Config, i: usize) -> bool {
    if i >= cfg.wallpaper_files.len() {
        return false;
    }
    cfg.wallpaper_choice = Some(i);
    cfg.live_desktop = true;
    cfg.wallpaper_paused = false;
    true
}
fn add(cfg: &mut Config, mut files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    files.append(&mut cfg.wallpaper_files);
    let mut seen = std::collections::HashSet::new();
    files.retain(|p| seen.insert(p.to_string_lossy().to_lowercase()));
    cfg.wallpaper_files = files;
    use_file(cfg, 0);
}
fn forget(cfg: &mut Config, index: usize) -> bool {
    if index >= cfg.wallpaper_files.len() {
        return false;
    }
    cfg.wallpaper_files.remove(index);
    if cfg.wallpaper_choice == Some(index) {
        cfg.wallpaper_choice = None;
        cfg.wallpaper_paused = false;
    } else if let Some(i) = cfg.wallpaper_choice
        && i > index
    {
        cfg.wallpaper_choice = Some(i - 1);
    }
    true
}
impl Bar {
    fn wall_step(&mut self, step: i32) {
        self.wall.page = self
            .wall
            .page
            .saturating_add_signed(step as isize)
            .min(self.cfg.wallpaper_files.len().saturating_sub(1) / PAGE);
        self.dirty(CONTROL);
    }
    pub fn wall_previews(&mut self) {
        let start = self.wall.page * PAGE;
        let count = if self.page == "wallfiles" { PAGE } else { 0 };
        let files = self.cfg.wallpaper_file().into_iter().chain(
            self.cfg
                .wallpaper_files
                .iter()
                .skip(start)
                .take(count)
                .map(PathBuf::as_path),
        );
        if self.wall.thumbnails.update(files) {
            self.dirty(CONTROL);
            self.dirty_page();
        }
    }
    pub fn accept_wallpaper(&mut self, paths: Vec<PathBuf>) {
        self.wall.choosing = false;
        let library = std::mem::take(&mut self.wall.from_library);
        if !paths.is_empty() {
            self.wall.failed_file = None;
            self.wall.thumbnails.clear();
            add(&mut self.cfg, paths);
            self.wall.page = 0;
            self.settings_changed();
            if self.page.is_empty() || self.page == "wallfiles" {
                self.switch("style");
            }
        } else if self.page.is_empty() {
            self.switch(if library { "wallfiles" } else { "style" });
        }
    }
    pub fn style_event(&mut self, e: &Event) -> bool {
        if self.page == "wallfiles"
            && let Kind::Wheel(n) = e.kind
        {
            self.wall_step(-n.signum());
            return true;
        }
        let id = e.id.as_str();
        if e.kind != Kind::Click || !id.starts_with("w:") {
            return false;
        }
        let idx = |prefix: &str| {
            id.strip_prefix(prefix)
                .and_then(|v| v.parse::<usize>().ok())
        };
        match id {
            "w:glass" => self.cfg.glass = !self.cfg.glass,
            "w:live" => {
                self.cfg.live_desktop = !self.cfg.live_desktop;
                self.cfg.wallpaper_paused = false;
            }
            "w:snow" => self.cfg.toggle_snowfall(),
            "w:snow-rate" if self.cfg.snowfall() && self.cfg.wallpaper_file().is_some() => {
                self.cfg.wallpaper_speed = (self.cfg.wallpaper_speed.min(2) + 1) % 3;
            }
            "w:pause" => {
                self.cfg.wallpaper_paused = self.cfg.live_desktop && !self.cfg.wallpaper_paused;
                self.cfg.live_desktop = true;
            }
            "w:files" => {
                self.wall.page = self.cfg.wallpaper_choice.unwrap_or(0) / PAGE;
                self.switch("wallfiles");
                return true;
            }
            "w:prev" | "w:next" => {
                self.wall_step(if id == "w:next" { 1 } else { -1 });
                return true;
            }
            "w:add" => {
                if !self.safe && !self.wall.choosing {
                    self.wall.from_library = self.page == "wallfiles";
                    self.wall.choosing = true;
                    let tx = self.tx.clone();
                    self.close(false);
                    std::thread::spawn(move || {
                        let path = unsafe {
                            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                                let result = system::wallpaper_picker();
                                CoUninitialize();
                                result
                            } else {
                                Vec::new()
                            }
                        };
                        let _ = tx.send(Async::WallpaperFile(path));
                    });
                }
                return true;
            }
            _ if let Some(i) = idx("w:level:").filter(|n| *n < 3) => {
                self.cfg.glass_level = i as u8 + 1;
                self.cfg.glass = true;
            }
            _ if let Some(i) = idx("w:scene:").filter(|n| *n < NAMES.len()) => {
                self.wall.failed_file = None;
                self.cfg.wallpaper_palette = i as u8;
                if i == 3 {
                    self.cfg.winter_snow = true;
                }
                self.cfg.wallpaper_choice = None;
                self.cfg.live_desktop = true;
                self.cfg.wallpaper_paused = false;
            }
            _ if let Some(i) = idx("w:speed:").filter(|n| *n < 3) => {
                self.cfg.wallpaper_speed = i as u8;
                self.cfg.live_desktop = true;
                self.cfg.wallpaper_paused = false;
            }
            _ if let Some(i) = idx("w:use:") => {
                if !use_file(&mut self.cfg, i) {
                    return true;
                }
                self.wall.failed_file = None;
                self.switch("style");
            }
            _ if let Some(i) = idx("w:forget:") => {
                if self.wall.failed_file.as_ref() == self.cfg.wallpaper_files.get(i) {
                    self.wall.failed_file = None;
                }
                if !forget(&mut self.cfg, i) {
                    return true;
                }
                self.wall_step(0);
            }
            _ => return true,
        }
        self.settings_changed();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_pick_keeps_order_and_selects_first() {
        let mut cfg = Config::default();
        add(
            &mut cfg,
            vec!["city.png".into(), "Movie.mp4".into(), "CITY.png".into()],
        );
        assert_eq!(cfg.wallpaper_file(), Some(Path::new("city.png")));
        assert_eq!(cfg.wallpaper_files.len(), 2);
        add(&mut cfg, vec![]);
        assert_eq!(cfg.wallpaper_files.len(), 2);
        add(&mut cfg, vec!["movie.mp4".into(), "sunset.jpg".into()]);
        assert_eq!(cfg.wallpaper_files.len(), 3);
        assert_eq!(cfg.wallpaper_file(), Some(Path::new("movie.mp4")));
        add(&mut cfg, vec!["Сияние.jpg".into(), "сияние.JPG".into()]);
        assert_eq!(cfg.wallpaper_files.len(), 4);
    }
    #[test]
    fn library_tracks_selection_without_touching_original_files() {
        let mut cfg = Config::default();
        for p in [
            r"C:\bg\Aurora.mp4",
            r"D:\Фон\Горы.jpg",
            r"C:\bg\City.mp4",
            r"c:\bg\aurora.MP4",
        ] {
            add(&mut cfg, vec![PathBuf::from(p)]);
        }
        assert!(cfg.live_desktop && !cfg.wallpaper_paused);
        assert_eq!(cfg.wallpaper_files.len(), 3);
        assert!(use_file(&mut cfg, 2));
        let current = cfg.wallpaper_file().unwrap().to_path_buf();
        assert!(forget(&mut cfg, 0));
        assert_eq!(cfg.wallpaper_file(), Some(current.as_path()));
        assert!(!forget(&mut cfg, 88));
        assert!(forget(&mut cfg, 1));
        assert_eq!(cfg.wallpaper_choice, None);
        assert!(cfg.live_desktop);
    }
}
