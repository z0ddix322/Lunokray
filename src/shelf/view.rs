//! The shelf shares the live dock material, typography and monitor scale.
use super::model::{Bucket, Notice};
use crate::{
    edit::Editor,
    graphics::Renderer,
    i18n::pick,
    layout::Place,
    panel_color::MenuStyle,
    ui::{Rect, Ui},
};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    },
    core::Result,
};

const WIDTH: f32 = 404.;
const ROW: f32 = 52.;
const TOP: f32 = 56.;
pub(super) const PAGE: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hit {
    Close,
    Add,
    Prev,
    Next,
    DragAll,
    Copy,
    Clear,
    Confirm,
    Cancel,
    Item(usize),
    Reveal(usize),
    Remove(usize),
}

#[derive(Default)]
pub(super) struct Panel {
    pub focus: usize,
    pub hot: Option<Hit>,
    pub held: Option<Hit>,
    pub confirm: bool,
    pub dropping: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Geometry {
    pub left: i32,
    pub top: i32,
    width: i32,
    height: i32,
    pub scale: f32,
}

impl Geometry {
    pub fn locate(anchor: RECT, style: MenuStyle, count: usize) -> Option<Self> {
        unsafe {
            let monitor = MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let scale = (x as f32 / 96.).clamp(0.75, 5.) * style.scale;
            Some(Self::fit(anchor, info.rcWork, scale, count))
        }
    }

    fn fit(anchor: RECT, work: RECT, scale: f32, count: usize) -> Self {
        let w = (work.right - work.left - 16).max(1);
        // Context menus pass a 1×1 point. Both the actual button and the
        // hotkey's fallback anchor are wider. In overlay mode rcWork extends
        // behind the dock. Fit the shelf on the inside of the active edge.
        let dock = anchor.right - anchor.left > 1;
        let lower = dock && anchor.top - work.top > work.bottom - anchor.bottom;
        let bottom = if lower {
            work.bottom.min(anchor.top)
        } else {
            work.bottom
        };
        let ceiling = if dock && !lower {
            work.top.max(anchor.bottom)
        } else {
            work.top
        };
        let h = (bottom - ceiling - 16).max(1);
        let logical = height(count);
        let scale = scale.max(0.5).min(w as f32 / WIDTH).min(h as f32 / logical);
        let width = (WIDTH * scale).round().max(1.) as i32;
        let height = (logical * scale).round().max(1.) as i32;
        let left = anchor.left + (anchor.right - anchor.left - width) / 2;
        let gap = (8. * scale).round() as i32;
        let above = anchor.top - gap - height;
        let below = anchor.bottom + gap;
        let top = if lower || !dock && below + height > work.bottom - 8 && above >= work.top + 8 {
            above
        } else {
            below
        };
        Self {
            left: left.clamp(work.left + 8, work.left + 8 + (w - width).max(0)),
            top: top.clamp(ceiling + 8, ceiling + 8 + (h - height).max(0)),
            width,
            height,
            scale,
        }
    }
}

fn height(count: usize) -> f32 {
    if count == 0 {
        253.
    } else {
        TOP + count.min(PAGE) as f32 * ROW + 98.
    }
}

fn tint(rgb: u32, opacity: u32) -> u32 {
    (rgb & 0x00ffffff) | (opacity << 24)
}

fn glyph(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    match ext.to_ascii_lowercase().as_str() {
        "jpeg" | "jpg" | "bmp" | "png" | "webp" | "gif" | "svg" | "avif" => "\u{eb9f}",
        "wav" | "mp3" | "opus" | "ogg" | "aac" | "flac" => "\u{e8d6}",
        "mp4" | "mkv" | "avi" | "webm" | "mov" => "\u{e714}",
        "zip" | "rar" | "7z" | "gz" | "tar" => "\u{f012}",
        "lnk" | "url" => "\u{e71b}",
        "" => "\u{e8b7}",
        _ => "\u{e8a5}",
    }
}

// Show the directory nearest to the file when its full path is too long.
fn parent_text(path: &Path) -> String {
    let dir = path.parent().unwrap_or(path).to_string_lossy();
    let mut tail = dir.chars().rev().take(42);
    let backwards: String = tail.by_ref().collect();
    if dir.len() == backwards.len() {
        dir.into_owned()
    } else {
        format!("…{}", backwards.chars().rev().collect::<String>())
    }
}

fn message(notice: Notice) -> String {
    match notice {
        Notice::Added(n) => format!("{} {n}", pick("Добавлено", "Added", "已添加")),
        Notice::Copied(n) => format!("{} {n}", pick("Скопировано", "Copied", "已复制")),
        Notice::Duplicate => pick("Уже на полке", "Already on shelf", "已在暂存架中").into(),
        Notice::Unsupported => pick(
            "Нужны локальные файлы",
            "Use local files and folders",
            "请使用本地文件或文件夹",
        )
        .into(),
        Notice::Capacity => pick(
            "Слишком много файлов",
            "Selection too large",
            "选择的文件过多",
        )
        .into(),
        Notice::ClipboardBusy => {
            pick("Буфер обмена занят", "Clipboard is busy", "剪贴板正忙").into()
        }
        Notice::RevealFailed => pick("Файл недоступен", "Item unavailable", "文件不可用").into(),
        Notice::PickerFailed => pick(
            "Не удалось выбрать",
            "Could not select files",
            "无法选择文件",
        )
        .into(),
        Notice::DropUnavailable => pick(
            "Доступна кнопка «Добавить»",
            "Use the Add button",
            "请使用添加按钮",
        )
        .into(),
    }
}

fn hint(hot: Option<Hit>) -> &'static str {
    match hot {
        Some(Hit::Remove(_)) => pick("Убрать с полки", "Remove from shelf", "从暂存架移除"),
        Some(Hit::Reveal(_)) => pick(
            "Показать в Проводнике",
            "Show in Explorer",
            "在资源管理器中显示",
        ),
        Some(Hit::Copy) => pick(
            "В буфер обмена  ·  Ctrl+C",
            "To clipboard  ·  Ctrl+C",
            "复制到剪贴板  ·  Ctrl+C",
        ),
        Some(Hit::Clear) => pick("Убрать всё с полки", "Clear the shelf", "清空暂存架"),
        Some(Hit::Prev | Hit::Next) => pick(
            "Листайте колёсиком",
            "Scroll to change pages",
            "滚动鼠标翻页",
        ),
        Some(Hit::DragAll) => pick("Потяните весь набор", "Drag the whole set", "拖动全部项目"),
        _ => pick("Перетащите для копирования", "Drag to copy", "拖动以复制"),
    }
}

pub(super) struct Canvas {
    area: Geometry,
    renderer: Renderer,
    targets: Vec<(Rect, Hit)>,
}

impl Canvas {
    pub fn new(area: Geometry) -> Result<Self> {
        let renderer = Renderer::new(area.width, area.height, area.left, area.top, area.scale)?;
        Ok(Self {
            area,
            renderer,
            targets: Vec::new(),
        })
    }

    pub fn geometry(&self) -> Geometry {
        self.area
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let dpi = self.area.scale;
        self.targets
            .iter()
            .find(|(r, _)| r.contains(x as f32 / dpi, y as f32 / dpi))
            .map(|(_, target)| *target)
    }

    pub fn draw(
        &mut self,
        hwnd: HWND,
        panel: &Panel,
        bucket: &Bucket,
        style: MenuStyle,
    ) -> Result<()> {
        self.compose(panel, bucket, style)?;
        self.renderer.surface.show(hwnd, None)
    }

    fn compose(&mut self, panel: &Panel, bucket: &Bucket, style: MenuStyle) -> Result<()> {
        self.targets.clear();
        let ui = panel.display(bucket, style, &mut self.targets);
        let place = Place {
            x: 0.,
            bottom: ui.height,
            w: ui.width,
            h: ui.height,
            r: style.radius,
            alpha: 1.,
        }
        .aligned(self.area.scale);
        let renderer = &mut self.renderer;
        renderer.set_glass(style.glass, style.glass_tint);
        let layer = renderer.texture_for(ui, 0., &mut Editor::default(), Some(place))?;
        renderer.begin();
        renderer.context_backdrop(place, style);
        renderer.composite(&layer.bmp, place, 1.)?;
        renderer.finish()
    }
}

impl Panel {
    fn display(&self, bucket: &Bucket, style: MenuStyle, targets: &mut Vec<(Rect, Hit)>) -> Ui {
        let n = bucket.paths.len();
        let h = height(n);
        let mut ui = Ui::new(WIDTH, h, style.accent);
        let ink = style.ink();
        let state = |hit: Hit, idle: u32| {
            if self.held == Some(hit) {
                ink.pressed
            } else if self.hot == Some(hit) {
                ink.hover
            } else {
                idle
            }
        };
        let mut button = |ui: &mut Ui, hit: Hit, rect: Rect, normal: u32| {
            targets.push((rect, hit));
            let color = state(hit, normal);
            if color != 0 {
                ui.rect(rect.x, rect.y, rect.w, rect.h, 11., color);
            }
        };
        ui.gradient(
            15.,
            12.,
            32.,
            32.,
            11.,
            tint(ink.accent, 70),
            tint(ink.accent, 22),
        );
        ui.icon(15., 12., 32., 32., "\u{e8b7}", 17., ink.accent);
        ui.raw_text(
            57.,
            10.,
            112.,
            36.,
            pick("Полка", "File shelf", "文件暂存架"),
            17.,
            ink.text,
            650,
        );
        if n > 0 {
            ui.rect(168., 16., 54., 24., 12., ink.hover);
            ui.raw_center(168., 16., 54., 24., &n.to_string(), 12., ink.secondary, 600);
        }
        button(
            &mut ui,
            Hit::Add,
            Rect::new(239., 11., 108., 34.),
            tint(ink.accent, 41),
        );
        ui.icon(246., 11., 23., 34., "\u{e710}", 12., ink.accent);
        ui.raw_center(
            269.,
            11.,
            71.,
            34.,
            pick("Добавить", "Add files", "添加文件"),
            12.5,
            ink.text,
            600,
        );
        button(&mut ui, Hit::Close, Rect::new(355., 11., 34., 34.), 0);
        ui.icon(355., 11., 34., 34., "\u{e711}", 13., ink.symbol);
        if n == 0 {
            ui.rect(14., 55., 376., 184., 16., tint(ink.accent, 15));
            ui.gradient(
                177.,
                76.,
                50.,
                50.,
                18.,
                tint(ink.accent, 49),
                tint(ink.accent, 15),
            );
            ui.icon(177., 76., 50., 50., "\u{e896}", 25., ink.accent);
            ui.raw_center(
                22.,
                136.,
                360.,
                28.,
                pick(
                    "Перетащите файлы и папки",
                    "Drop files and folders here",
                    "将文件和文件夹拖到这里",
                ),
                16.,
                ink.text,
                600,
            );
            ui.raw_center(
                22.,
                166.,
                360.,
                23.,
                pick(
                    "Здесь хранятся только пути до выхода из приложения",
                    "Only paths are kept, until you quit Lunokray",
                    "仅暂存路径，退出应用后自动清空",
                ),
                12.,
                ink.secondary,
                400,
            );
            let subtitle = bucket.notice.map(message).unwrap_or_else(|| {
                pick(
                    "Перетаскивание с полки создаёт копии",
                    "Drag from the shelf to make copies",
                    "从暂存架拖出即可复制",
                )
                .into()
            });
            ui.raw_center(
                22.,
                192.,
                360.,
                26.,
                &subtitle,
                12.5,
                if bucket.notice.is_some() {
                    ink.danger
                } else {
                    ink.accent
                },
                500,
            );
        } else {
            let start = self.focus.min(n - 1) / PAGE * PAGE;
            let visible = n.min(PAGE);
            let footer = TOP + visible as f32 * ROW;
            ui.line(16., 53., 388., 53., 1., ink.rule);
            for (slot, path) in bucket.paths.iter().skip(start).take(PAGE).enumerate() {
                let idx = start + slot;
                let top = TOP + slot as f32 * ROW;
                let selected = self.focus == idx;
                let row = Hit::Item(idx);
                button(
                    &mut ui,
                    row,
                    Rect::new(12., top + 2., 298., ROW - 4.),
                    if selected { tint(ink.accent, 30) } else { 0 },
                );
                if selected {
                    ui.rect(12., top + 16., 3., 20., 1.5, ink.accent);
                }
                ui.icon(
                    20.,
                    top,
                    32.,
                    ROW,
                    glyph(path),
                    19.,
                    if selected { ink.accent } else { ink.symbol },
                );
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                ui.raw_text(58., top + 5., 244., 22., &name, 13.4, ink.text, 600);
                ui.raw_text(
                    58.,
                    top + 26.,
                    244.,
                    18.,
                    &parent_text(path),
                    11.4,
                    ink.secondary,
                    400,
                );
                button(
                    &mut ui,
                    Hit::Reveal(idx),
                    Rect::new(314., top + 9., 35., 34.),
                    0,
                );
                ui.icon(314., top + 9., 35., 34., "\u{e838}", 15., ink.symbol);
                button(
                    &mut ui,
                    Hit::Remove(idx),
                    Rect::new(353., top + 9., 35., 34.),
                    0,
                );
                let remove_color = if self.hot == Some(Hit::Remove(idx)) {
                    ink.danger
                } else {
                    ink.secondary
                };
                ui.icon(353., top + 9., 35., 34., "\u{e711}", 11., remove_color);
            }
            ui.line(16., footer + 1., 388., footer + 1., 1., ink.rule);
            let pages = n.div_ceil(PAGE);
            let number = start / PAGE + 1;
            let page_label = format!("{number} / {pages}");
            let status_x = if pages > 1 {
                for (target, x, on, icon) in [
                    (Hit::Prev, 12., number > 1, "\u{e76b}"),
                    (Hit::Next, 122., number < pages, "\u{e76c}"),
                ] {
                    if on {
                        button(&mut ui, target, Rect::new(x, footer + 6., 28., 28.), 0);
                    }
                    ui.icon(
                        x,
                        footer + 6.,
                        28.,
                        28.,
                        icon,
                        11.,
                        if on { ink.symbol } else { ink.disabled },
                    );
                }
                ui.raw_center(
                    40.,
                    footer + 6.,
                    82.,
                    28.,
                    &page_label,
                    11.5,
                    ink.secondary,
                    500,
                );
                150.
            } else {
                14.
            };
            let status = bucket
                .notice
                .map(message)
                .unwrap_or_else(|| hint(self.hot).into());
            let status_color = match bucket.notice {
                Some(Notice::Copied(_) | Notice::Added(_) | Notice::Duplicate) => ink.accent,
                Some(_) => ink.danger,
                None => ink.secondary,
            };
            ui.raw_center(
                status_x,
                footer + 6.,
                390. - status_x,
                28.,
                &status,
                12.,
                status_color,
                500,
            );
            let y = footer + 41.;
            if self.confirm {
                ui.raw_text(
                    18.,
                    y,
                    162.,
                    42.,
                    pick("Убрать всё с полки?", "Clear the shelf?", "清空暂存架？"),
                    13.,
                    ink.text,
                    600,
                );
                button(
                    &mut ui,
                    Hit::Cancel,
                    Rect::new(286., y, 104., 42.),
                    ink.hover,
                );
                ui.raw_center(
                    286.,
                    y,
                    104.,
                    42.,
                    pick("Отмена", "Cancel", "取消"),
                    13.,
                    ink.text,
                    550,
                );
                button(
                    &mut ui,
                    Hit::Confirm,
                    Rect::new(184., y, 94., 42.),
                    tint(ink.danger, 35),
                );
                ui.raw_center(
                    184.,
                    y,
                    94.,
                    42.,
                    pick("Убрать", "Clear", "清空"),
                    13.,
                    ink.danger,
                    600,
                );
            } else {
                button(
                    &mut ui,
                    Hit::DragAll,
                    Rect::new(14., y, 176., 42.),
                    tint(ink.accent, 50),
                );
                for x in [30., 35.] {
                    for dy in [15., 20., 25.] {
                        ui.rect(x, y + dy, 2.7, 2.7, 1.35, ink.accent);
                    }
                }
                ui.raw_center(
                    42.,
                    y,
                    141.,
                    42.,
                    pick("Перетащить всё", "Drag all", "拖动全部"),
                    13.4,
                    ink.text,
                    600,
                );
                button(&mut ui, Hit::Copy, Rect::new(198., y, 142., 42.), ink.hover);
                ui.icon(206., y, 24., 42., "\u{e8c8}", 14., ink.symbol);
                ui.raw_center(
                    230.,
                    y,
                    103.,
                    42.,
                    pick("Копировать", "Copy all", "复制全部"),
                    13.,
                    ink.text,
                    550,
                );
                button(&mut ui, Hit::Clear, Rect::new(348., y, 42., 42.), ink.hover);
                ui.icon(348., y, 42., 42., "\u{e894}", 16., ink.symbol);
            }
        }
        if self.dropping {
            ui.rect(
                3.,
                3.,
                WIDTH - 6.,
                h - 6.,
                style.radius - 2.,
                tint(ink.accent, 47),
            );
            ui.rect(
                27.,
                h / 2. - 25.,
                WIDTH - 54.,
                50.,
                17.,
                tint(
                    if ink.text & 0x00ffffff > 0x007fffff {
                        0x15151c
                    } else {
                        0xf6f6fb
                    },
                    246,
                ),
            );
            ui.raw_center(
                27.,
                h / 2. - 25.,
                WIDTH - 54.,
                50.,
                pick(
                    "Отпустите, чтобы добавить",
                    "Release to add to shelf",
                    "松开以添加到暂存架",
                ),
                15.,
                ink.text,
                600,
            );
        }
        style.desktop_content(&mut ui, ink);
        ui
    }
}

#[cfg(feature = "review")]
pub(super) fn preview() -> Result<(u32, u32, Vec<u8>)> {
    // All names are synthetic. Do not query Explorer, user files or clipboard.
    let mut shelf = Bucket::default();
    shelf.add(
        [
            r"D:\Studio\Wallpapers\Aurora.png",
            r"D:\Studio\Audio\Night Drive.wav",
            r"D:\Studio\Design\Lunokray.svg",
            r"D:\Studio\Video\Snowfall.mp4",
            r"D:\Studio\Notes\Storyboard.pdf",
            r"D:\Studio\Design\Icons.svg",
            r"D:\Studio\Wallpapers\Frost.jpg",
        ]
        .into_iter()
        .map(Into::into)
        .collect(),
    );
    shelf.notice = None;
    let scale = 2.;
    let area = Geometry {
        left: 0,
        top: 0,
        width: (WIDTH * scale) as i32,
        height: (height(shelf.paths.len()) * scale) as i32,
        scale,
    };
    let mut canvas = Canvas::new(area)?;
    canvas.compose(&Panel::default(), &shelf, MenuStyle::default())?;
    Ok((
        area.width as u32,
        area.height as u32,
        canvas.renderer.surface.pixels().to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_keeps_the_shelf_on_its_monitor() {
        let work = RECT {
            left: -1920,
            top: -1080,
            right: 0,
            bottom: -50,
        };
        let anchor = RECT {
            left: -1060,
            top: -1075,
            right: -860,
            bottom: -1020,
        };
        for scale in [1., 1.25, 1.5, 2., 4.] {
            for n in [0, 1, PAGE, 653] {
                let area = Geometry::fit(anchor, work, scale, n);
                assert!(area.left >= work.left && area.top >= work.top);
                assert!(
                    area.left + area.width <= work.right && area.top + area.height <= work.bottom
                );
                assert!((area.left + area.width / 2 + 960).abs() <= 1);
            }
        }
        let edge = RECT {
            left: -33,
            top: -90,
            right: -22,
            bottom: -79,
        };
        let area = Geometry::fit(edge, work, 1.5, 653);
        assert!(area.left + area.width <= work.right);
        assert!(area.top + area.height <= edge.top);
    }

    #[test]
    fn dock_shelf_stays_above_button_with_overlay_and_reserved_work_areas() {
        for (x, y, width, height) in [(0, 0, 1280, 720), (-2560, -900, 2560, 1440)] {
            for reserve in [0, 102] {
                let work = RECT {
                    left: x,
                    top: y,
                    right: x + width,
                    bottom: y + height - reserve,
                };
                let anchor = RECT {
                    left: x + width / 2 - 36,
                    right: x + width / 2 + 36,
                    top: y + height - 98,
                    bottom: y + height - 10,
                };
                for scale in [0.85, 1., 1.5, 2., 4.] {
                    for count in [0, 1, 653] {
                        let popup = Geometry::fit(anchor, work, scale, count);
                        assert!(popup.top >= work.top + 8);
                        assert!(popup.top + popup.height <= anchor.top - 4);
                        assert!(popup.top + popup.height <= work.bottom - 8);
                        let upper = RECT {
                            top: work.top + 6,
                            bottom: work.top + (65. * scale) as i32,
                            ..anchor
                        };
                        let under = Geometry::fit(upper, work, scale, 200);
                        assert!(under.top >= upper.bottom + 4);
                        assert!(under.top + under.height <= work.bottom - 8);
                        assert!((popup.left + popup.width / 2 - (x + width / 2)).abs() <= 1);
                        let hotkey = RECT {
                            right: anchor.left + 2,
                            bottom: anchor.top + 1,
                            ..anchor
                        };
                        let keyboard = Geometry::fit(hotkey, work, scale, count);
                        assert!(keyboard.top + keyboard.height <= hotkey.top - 4);
                    }
                }
            }
        }
    }

    #[test]
    #[cfg(feature = "review")]
    fn dock_shelf_uses_the_work_area_of_each_connected_display() {
        for screen in crate::shell::Screen::all() {
            let x = screen.left + screen.width / 2;
            let y = screen.top + screen.height;
            let pixel = |n: f32| (n * screen.dpi).round() as i32;
            let anchor = RECT {
                left: x - pixel(18.),
                right: x + pixel(18.),
                top: y - pixel(52.),
                bottom: y - pixel(8.),
            };
            let area = Geometry::locate(anchor, MenuStyle::default(), 655).unwrap();
            assert!(area.left >= screen.left && area.top >= screen.top);
            assert!(area.left + area.width <= screen.left + screen.width);
            assert!(area.top + area.height <= anchor.top - 4);
            println!("display={screen:?} dock={anchor:?} shelf={area:?}");
        }
    }

    #[test]
    fn last_page_can_reach_every_path_without_overlapping_buttons() {
        let mut bucket = Bucket::default();
        assert!(
            bucket.add(
                (0..653)
                    .map(|i| format!(r"D:\files\{i}.txt").into())
                    .collect()
            )
        );
        let style = MenuStyle::default();
        let panel = Panel {
            focus: 652,
            ..Default::default()
        };
        let mut targets = Vec::new();
        let ui = panel.display(&bucket, style, &mut targets);
        for (i, (a, _)) in targets.iter().enumerate() {
            assert!(a.x >= 0. && a.y >= 0. && a.x + a.w <= ui.width && a.y + a.h <= ui.height);
            for (b, _) in &targets[i + 1..] {
                assert!(
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
                );
            }
        }
        for action in [
            Hit::Prev,
            Hit::Item(652),
            Hit::Reveal(652),
            Hit::Remove(652),
            Hit::DragAll,
        ] {
            assert!(targets.iter().any(|(_, h)| *h == action));
        }
        assert!(
            !targets
                .iter()
                .any(|(_, h)| *h == Hit::Next || *h == Hit::Item(653))
        );
    }
}
