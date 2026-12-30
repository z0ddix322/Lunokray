//! Render a content-sized preview in the work area of the source monitor.
//! The live popup and the synthetic review share the same display list.
use super::{
    content::{Body, Card},
    input::Target,
    selection::Selection,
};
use crate::{
    edit::Editor,
    graphics::Renderer,
    i18n::pick,
    layout::Place,
    panel_color::MenuStyle,
    ui::{Image, Ui},
};
use std::mem::size_of;
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            MonitorFromWindow,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::GetCursorPos,
        },
    },
    core::Result,
};

const WIDTH: f32 = 650.;
const HEIGHT: f32 = 484.;
const PAD: f32 = 12.;
const VIEW_TOP: f32 = 78.;
const VIEW_H: f32 = 356.;
const TEXT_LINES: usize = 16;
const FOLDER_LINES: usize = 10;

#[derive(Clone, Copy)]
pub(super) struct Frame {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f32,
}

fn bounds(work: RECT, scale: f32) -> Option<Frame> {
    let w = work.right.checked_sub(work.left)?;
    let h = work.bottom.checked_sub(work.top)?;
    let scale = scale
        .min(2.6)
        .min(w as f32 / (WIDTH + PAD * 2.))
        .min(h as f32 / (HEIGHT + PAD * 2.));
    if scale < 0.5 {
        return None;
    }
    let width = ((WIDTH + PAD * 2.) * scale).round() as i32;
    let height = ((HEIGHT + PAD * 2.) * scale).round() as i32;
    Some(Frame {
        x: work.left + (w - width) / 2,
        y: work.top + (h - height) / 2,
        w: width,
        h: height,
        scale,
    })
}

impl Frame {
    pub fn locate(source: Target, selection: &Selection, style: MenuStyle) -> Option<Self> {
        unsafe {
            let monitor = if source.desktop {
                let mut pt = POINT::default();
                if let Some((x, y)) = selection.point {
                    pt = POINT { x, y };
                } else {
                    let _ = GetCursorPos(&mut pt);
                }
                MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(HWND(source.frame as _), MONITOR_DEFAULTTONEAREST)
            };
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            bounds(info.rcWork, dx as f32 / 96. * style.scale)
        }
    }

    pub fn close_hit(self, x: i32, y: i32) -> bool {
        let dx = x as f32 / self.scale - PAD - (WIDTH - 36.);
        let dy = y as f32 / self.scale - PAD - 37.;
        dx * dx + dy * dy <= 20. * 20.
    }

    pub fn paint(
        self,
        style: MenuStyle,
        card: &Card,
        first: usize,
        reuse: Option<Renderer>,
    ) -> Result<Renderer> {
        let mut renderer = match reuse {
            Some(r)
                if r.surface.size.cx == self.w
                    && r.surface.size.cy == self.h
                    && r.surface.dpi == self.scale =>
            {
                r
            }
            _ => Renderer::new(self.w, self.h, self.x, self.y, self.scale)?,
        };
        renderer.surface.origin = POINT {
            x: self.x,
            y: self.y,
        };
        renderer.set_glass(style.glass, style.glass_tint);
        let ui = display(card, style, first);
        let region = Place {
            x: 0.,
            bottom: HEIGHT + 2. * PAD,
            w: WIDTH + 2. * PAD,
            h: HEIGHT + 2. * PAD,
            r: 0.,
            alpha: 1.,
        }
        .aligned(self.scale);
        let layer = renderer.texture_for(ui, PAD, &mut Editor::default(), Some(region))?;
        let face = Place {
            x: PAD,
            bottom: PAD + HEIGHT,
            w: WIDTH,
            h: HEIGHT,
            r: style.radius,
            alpha: 1.,
        };
        renderer.begin();
        renderer.context_backdrop(face, style);
        renderer.composite(&layer.bmp, region, 1.)?;
        renderer.finish()?;
        Ok(renderer)
    }
}

fn size(len: u64) -> String {
    let units = pick(
        ["Б", "КБ", "МБ", "ГБ", "ТБ"],
        ["B", "KB", "MB", "GB", "TB"],
        ["字节", "KB", "MB", "GB", "TB"],
    );
    let mut value = len as f64;
    let mut n = 0;
    while n + 1 < units.len() && value >= 1024. {
        value /= 1024.;
        n += 1;
    }
    if n == 0 {
        format!("{len} {}", units[0])
    } else {
        format!("{value:.1} {}", units[n])
    }
}

fn kind_icon(card: &Card) -> &'static str {
    match &card.body {
        Body::Folder(..) => "\u{e8b7}",
        Body::Text(..) => "\u{e8a5}",
        Body::Image(..) => "\u{eb9f}",
        Body::NonLocal => "\u{e753}",
        Body::Unavailable => "\u{e7ba}",
        _ => match card.ext.as_str() {
            "pdf" => "\u{ea90}",
            "mp4" | "mkv" | "avi" | "mov" => "\u{e714}",
            "mp3" | "flac" | "aac" | "wav" => "\u{e8d6}",
            _ => "\u{e8a5}",
        },
    }
}

fn details(card: &Card) -> String {
    let mut line = Vec::new();
    if let Body::Folder(items, more) = &card.body {
        let suffix = if *more { "+" } else { "" };
        line.push(format!(
            "{} · {}{} {}",
            pick("Папка", "Folder", "文件夹"),
            items.len(),
            suffix,
            pick("эл.", "items", "项")
        ));
    } else if !card.ext.is_empty() {
        line.push(card.ext.to_ascii_uppercase());
    }
    if let Body::Image(_, w, h) = &card.body {
        line.push(format!("{w} × {h}"));
    }
    if let Some(n) = card.bytes {
        line.push(size(n));
    }
    if let Some(ref date) = card.changed {
        line.push(date.clone());
    }
    if matches!(card.body, Body::Thumbnail(_)) {
        line.push(pick("Эскиз Windows", "Windows thumbnail", "Windows 缩略图").into());
    }
    if line.is_empty() {
        line.push(pick("Быстрый просмотр", "Quick preview", "快速预览").into());
    }
    line.join("   ·   ")
}

fn image(ui: &mut Ui, pic: &Image) {
    let scale = ((WIDTH - 48.) / pic.w.max(1) as f32)
        .min((VIEW_H - 16.) / pic.h.max(1) as f32)
        .min(2.);
    let (w, h) = (pic.w as f32 * scale, pic.h as f32 * scale);
    ui.image(
        (WIDTH - w) / 2.,
        VIEW_TOP + (VIEW_H - h) / 2.,
        w,
        h,
        9.,
        pic,
    );
}

pub(super) fn last(card: &Card) -> usize {
    match &card.body {
        Body::Text(rows, _) => rows.len().saturating_sub(TEXT_LINES),
        Body::Folder(rows, _) => rows.len().saturating_sub(FOLDER_LINES),
        _ => 0,
    }
}

fn display(card: &Card, style: MenuStyle, first: usize) -> Ui {
    let ink = style.ink();
    let mut ui = Ui::new(WIDTH, HEIGHT, ink.accent);
    ui.rect(18., 16., 46., 46., 14., ink.hover);
    ui.icon(18., 16., 46., 46., kind_icon(card), 22., ink.accent);
    ui.raw_text(78., 14., WIDTH - 148., 26., &card.name, 18., ink.text, 600);
    ui.raw_text(
        78.,
        40.,
        WIDTH - 148.,
        22.,
        &details(card),
        12.,
        ink.secondary,
        400,
    );
    ui.rect(WIDTH - 52., 21., 32., 32., 16., ink.hover);
    ui.icon(WIDTH - 52., 21., 32., 32., "\u{e711}", 13., ink.text);
    ui.rect(16., VIEW_TOP, WIDTH - 32., VIEW_H, 15., ink.hover);
    let first = first.min(last(card));
    let mut range = String::new();
    match &card.body {
        Body::Image(pic, ..) | Body::Thumbnail(pic) => image(&mut ui, pic),
        Body::Text(rows, clipped) if !rows.is_empty() => {
            for (i, line) in rows.iter().skip(first).take(TEXT_LINES).enumerate() {
                let y = VIEW_TOP + 10. + i as f32 * 21.;
                ui.raw_center(
                    22.,
                    y,
                    44.,
                    21.,
                    &(i + first + 1).to_string(),
                    11.,
                    ink.secondary,
                    400,
                );
                ui.raw_text(76., y, WIDTH - 112., 21., line, 13.4, ink.text, 400);
            }
            ui.line(
                65.,
                VIEW_TOP + 12.,
                65.,
                VIEW_TOP + VIEW_H - 12.,
                1.,
                ink.rule,
            );
            range = position(first, TEXT_LINES, rows.len(), *clipped);
        }
        Body::Folder(rows, clipped) if !rows.is_empty() => {
            for (i, entry) in rows.iter().skip(first).take(FOLDER_LINES).enumerate() {
                let y = VIEW_TOP + 8. + i as f32 * 34.;
                if i > 0 {
                    ui.line(34., y, WIDTH - 34., y, 1., ink.rule);
                }
                let (glyph, color) = if entry.folder {
                    ("\u{e8b7}", ink.accent)
                } else {
                    ("\u{e8a5}", ink.symbol)
                };
                ui.icon(30., y, 30., 34., glyph, 16., color);
                ui.raw_text(70., y, WIDTH - 212., 34., &entry.name, 13.5, ink.text, 500);
                if !entry.folder {
                    ui.raw_center(
                        WIDTH - 136.,
                        y,
                        100.,
                        34.,
                        &size(entry.size),
                        12.,
                        ink.secondary,
                        400,
                    );
                }
            }
            range = position(first, FOLDER_LINES, rows.len(), *clipped);
        }
        _ => {
            let caption = match &card.body {
                Body::Folder(..) => {
                    pick("Нет видимых элементов", "No visible items", "没有可见项目")
                }
                Body::Text(..) => pick("Нет текста", "Empty text", "没有文本"),
                Body::NonLocal => pick(
                    "Для просмотра нужен локальный файл",
                    "Preview requires a local file",
                    "仅预览本地文件",
                ),
                Body::Unavailable => pick("Файл недоступен", "File unavailable", "文件不可用"),
                _ => pick(
                    "Для этого формата доступны сведения о файле",
                    "File details only for this format",
                    "该格式仅支持查看文件信息",
                ),
            };
            ui.icon(
                0.,
                VIEW_TOP + 82.,
                WIDTH,
                100.,
                kind_icon(card),
                68.,
                ink.accent,
            );
            ui.raw_center(
                40.,
                VIEW_TOP + 190.,
                WIDTH - 80.,
                28.,
                caption,
                15.,
                ink.text,
                500,
            );
        }
    }
    if let Some((y, size)) = scroll_thumb(
        first,
        last(card),
        if matches!(&card.body, Body::Folder(..)) {
            FOLDER_LINES
        } else {
            TEXT_LINES
        },
    ) {
        ui.rect(WIDTH - 27., y, 3., size, 1.5, ink.accent);
    }
    for (x, k) in [(20., "\u{e72b}"), (50., "\u{e72a}")] {
        ui.rect(x, 447., 26., 24., 7., ink.hover);
        ui.icon(x, 447., 26., 24., k, 11., ink.symbol);
    }
    ui.raw_text(
        84.,
        446.,
        174.,
        26.,
        pick("Выбор файла", "Select file", "切换文件"),
        12.,
        ink.secondary,
        500,
    );
    ui.raw_center(237., 446., 176., 26., &range, 12., ink.secondary, 400);
    let dismiss = pick("Пробел или Esc", "Space or Esc", "空格或 Esc");
    ui.rect(WIDTH - 154., 447., 134., 24., 8., ink.hover);
    ui.raw_center(WIDTH - 154., 447., 134., 24., dismiss, 12., ink.text, 500);
    style.desktop_content(&mut ui, ink);
    ui
}

fn position(start: usize, page: usize, total: usize, clipped: bool) -> String {
    if total <= page && !clipped {
        return String::new();
    }
    let suffix = if clipped { "+" } else { "" };
    format!(
        "{}–{} / {total}{suffix}",
        start + 1,
        (start + page).min(total)
    )
}

fn scroll_thumb(first: usize, last: usize, visible: usize) -> Option<(f32, f32)> {
    if last == 0 {
        return None;
    }
    let track = VIEW_H - 28.;
    let size = (track * visible as f32 / (visible + last) as f32).clamp(22., track);
    let y = VIEW_TOP + 14. + (track - size) * first.min(last) as f32 / last as f32;
    Some((y, size))
}

#[cfg(test)]
#[test]
fn scrollbar_tracks_visible_fraction_and_bounds() {
    assert!(scroll_thumb(0, 0, 10).is_none());
    let (a, tall) = scroll_thumb(0, 1, 10).unwrap();
    let (b, short) = scroll_thumb(490, 490, 10).unwrap();
    assert!(tall > (VIEW_H - 28.) * 0.9 && tall > short && short >= 22.);
    assert_eq!(a, VIEW_TOP + 14.);
    assert_eq!(b + short, VIEW_TOP + VIEW_H - 14.);
}

#[cfg(feature = "review")]
pub(crate) fn preview() -> Result<(u32, u32, Vec<u8>)> {
    use super::content::Entry;
    let rows = [
        ("Audio", true, 0),
        ("Footage", true, 0),
        ("Sketches", true, 0),
        ("Autumn.png", false, 3456000),
        ("City at night.jpg", false, 1325000),
        ("Layout.pdf", false, 210228),
        ("Moodboard.jpg", false, 840280),
        ("Notes.md", false, 5431),
        ("Scene.mp4", false, 21340345),
        ("Titles.txt", false, 653),
        ("Tracks.csv", false, 1064),
    ];
    let card = Card {
        name: "Studio".into(),
        ext: String::new(),
        bytes: None,
        changed: Some("30.12.2026   10:45".into()),
        body: Body::Folder(
            rows.into_iter()
                .map(|(name, folder, size)| Entry {
                    name: name.into(),
                    folder,
                    size,
                })
                .collect(),
            false,
        ),
    };
    capture(&card)
}

#[cfg(feature = "review")]
pub(super) fn capture(card: &Card) -> Result<(u32, u32, Vec<u8>)> {
    let frame = Frame {
        x: 0,
        y: 0,
        w: (WIDTH + 2. * PAD) as i32,
        h: (HEIGHT + 2. * PAD) as i32,
        scale: 1.,
    };
    let rendered = frame.paint(MenuStyle::default(), card, 0, None)?;
    Ok((
        frame.w as u32,
        frame.h as u32,
        rendered.surface.pixels().to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_tracks_work_area_on_negative_and_small_displays() {
        for area in [
            RECT {
                left: -1600,
                top: 0,
                right: 0,
                bottom: 825,
            },
            RECT {
                left: 1000,
                top: -600,
                right: 1800,
                bottom: -62,
            },
        ] {
            for scale in [1., 1.25, 1.5, 2., 4.] {
                let frame = bounds(area, scale).unwrap();
                assert!(frame.x >= area.left && frame.y >= area.top);
                assert!(frame.x + frame.w <= area.right && frame.y + frame.h <= area.bottom);
                assert!(frame.close_hit(
                    ((PAD + WIDTH - 36.) * frame.scale) as i32,
                    ((PAD + 37.) * frame.scale) as i32
                ));
                assert!(!frame.close_hit(frame.w / 2, frame.h / 2));
            }
        }
    }
    #[test]
    fn position_distinguishes_truncated_data() {
        assert_eq!(position(0, 10, 7, false), "");
        assert_eq!(position(2, 10, 12, true), "3–12 / 12+");
    }
}
