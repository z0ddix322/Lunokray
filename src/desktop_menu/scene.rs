//! DPI-aware list layout and paint. The same display lists feed the isolated
//! preview renderer and the popup on the monitor under the original click.
use super::model::{Action, Background, Flyout, Row, Selection, Sort, Target};
use crate::{
    edit::Editor,
    graphics::{Layer, Renderer},
    i18n::tr,
    layout::Place,
    panel_color::MenuStyle,
    ui::{Rect, Ui},
};
use std::mem::size_of;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    },
    core::Result,
};

static CLEARANCE: AtomicU32 = AtomicU32::new(55);
pub(crate) fn set_clearance(dip: f32, (top, bottom): (bool, bool)) {
    let edge = dip.ceil().clamp(20., 100.) as u32;
    CLEARANCE.store(
        (if top { edge << 16 } else { 0 }) | if bottom { edge } else { 0 },
        Ordering::Relaxed,
    );
}
const WIDTH: f32 = 320.;
const SIDE: f32 = 242.;
const GAP: f32 = 5.;
const PAD: f32 = 8.;
const SHADOW: f32 = 12.;
const ROW: f32 = 35.;
const RULE: f32 = 9.;
const QUICK: f32 = 55.;
const HEADER: f32 = 33.;

#[derive(Clone, Copy, Debug)]
pub(super) struct Button {
    pub row: Row,
    pub rect: Rect,
    quick: bool,
    rule: bool,
}
pub(super) struct Panel {
    pub bounds: Rect,
    pub style: MenuStyle,
    pub buttons: Vec<Button>,
    count: Option<u32>,
    layer: Option<Layer>,
}
impl Panel {
    pub fn new(target: Target, sub: Option<Flyout>) -> Self {
        Self::styled(target, sub, MenuStyle::default())
    }
    pub fn styled(target: Target, sub: Option<Flyout>, style: MenuStyle) -> Self {
        let width = if sub.is_none() { WIDTH } else { SIDE };
        let count = match (target, sub) {
            (Target::Selected(s), Some(Flyout::Delete)) => Some(s.count),
            _ => None,
        };
        let quick = matches!(target, Target::Selected(_)) && sub.is_none();
        let mut y = PAD + if count.is_some() { HEADER } else { 0. };
        let mut buttons = Vec::new();
        for (i, row) in target.rows(sub).into_iter().enumerate() {
            let small = quick && i < 4;
            if row.line {
                y += RULE;
            }
            let rect = if small {
                let slots = [0., 65., 140., 240., 304.];
                let r = Rect::new(PAD + slots[i], y, slots[i + 1] - slots[i], QUICK);
                if i == 3 {
                    y += QUICK;
                }
                r
            } else {
                let r = Rect::new(PAD, y, width - PAD * 2., ROW);
                y += ROW;
                r
            };
            buttons.push(Button {
                row,
                rect,
                quick: small,
                rule: row.line,
            });
        }
        Self {
            bounds: Rect::new(0., 0., width, y + PAD),
            style,
            buttons,
            count,
            layer: None,
        }
    }
    pub fn hit(&self, p: (f32, f32)) -> Option<Action> {
        let local = (p.0 - self.bounds.x, p.1 - self.bounds.y);
        self.buttons
            .iter()
            .find(|b| b.row.enabled && b.rect.contains(local.0, local.1))
            .map(|b| b.row.action)
    }
    pub fn attach(&mut self, host: &Panel, sub: Flyout, left: bool) {
        self.style = host.style;
        self.bounds.x = if left {
            host.bounds.x - GAP - self.bounds.w
        } else {
            host.bounds.x + host.bounds.w + GAP
        };
        let y = host
            .buttons
            .iter()
            .find(|b| b.row.action == Action::Fly(sub))
            .map(|b| b.rect.y - PAD)
            .unwrap_or_default();
        self.bounds.y = host.bounds.y + y.clamp(0., (host.bounds.h - self.bounds.h).max(0.));
    }
    fn display_list(
        &self,
        hot: Option<Action>,
        pressed: Option<Action>,
        sub: Option<Flyout>,
        left: bool,
    ) -> Ui {
        let (w, h) = (self.bounds.w, self.bounds.h);
        let colors = self.style.ink();
        let mut ui = Ui::new(w, h, colors.accent);
        if let Some(n) = self.count {
            let question = format!("{} · {n}", tr("Удалить выбранное?"));
            ui.raw_center(
                PAD,
                PAD,
                w - 2. * PAD,
                HEADER,
                &question,
                13.,
                colors.text,
                600,
            );
        }
        for b in &self.buttons {
            let r = b.rect;
            let row = b.row;
            let selected = hot == Some(row.action);
            let held = selected && pressed == hot;
            let active = matches!(row.action,Action::Fly(f) if sub==Some(f));
            let danger = matches!(
                row.action,
                Action::ConfirmDelete | Action::Fly(Flyout::Delete)
            );
            let special = matches!(row.action, Action::Settings);
            let muted = !row.enabled;
            let ink = if muted {
                colors.disabled
            } else if danger {
                colors.danger
            } else {
                colors.text
            };
            let icon = if muted {
                colors.disabled
            } else if danger {
                colors.danger
            } else if selected || row.checked || special || active {
                colors.accent
            } else {
                colors.symbol
            };
            if b.rule {
                let y = r.y - RULE * 0.5;
                ui.line(18., y, w - 18., y, 1., colors.rule);
            }
            if selected || active {
                ui.rect(
                    r.x,
                    r.y + 0.5,
                    r.w,
                    r.h - 1.,
                    colors.radius.min((r.h - 1.) * 0.5),
                    colors.highlight(danger, held, active && !selected),
                );
            }
            if b.quick {
                ui.icon(r.x, r.y + 3., r.w, 27., row.glyph, 17., icon);
                ui.center(
                    r.x + 1.,
                    r.y + 28.,
                    r.w - 2.,
                    21.,
                    row.label,
                    10.8,
                    ink,
                    500,
                );
            } else {
                let glyph = if row.checked { "\u{e73e}" } else { row.glyph };
                ui.icon(r.x + 2., r.y, 36., r.h, glyph, 15.5, icon);
                let arrow = matches!(row.action, Action::Fly(_));
                let reserve = if arrow {
                    34.
                } else if !row.shortcut.is_empty() {
                    80.
                } else {
                    9.
                };
                ui.text(
                    r.x + 40.,
                    r.y,
                    r.w - 40. - reserve,
                    r.h,
                    row.label,
                    13.4,
                    ink,
                    if selected { 600 } else { 400 },
                );
                if arrow {
                    ui.icon(
                        w - 41.,
                        r.y,
                        30.,
                        r.h,
                        if left { "\u{e76b}" } else { "\u{e76c}" },
                        11.5,
                        if muted {
                            colors.disabled
                        } else {
                            colors.secondary
                        },
                    );
                } else if !row.shortcut.is_empty() {
                    let wide = (row.shortcut.chars().count() as f32 * 6.6 + 10.).max(22.);
                    ui.raw_center(
                        w - PAD - wide - 8.,
                        r.y,
                        wide,
                        r.h,
                        row.shortcut,
                        11.5,
                        if muted {
                            colors.disabled
                        } else {
                            colors.secondary
                        },
                        400,
                    );
                }
            }
        }
        self.style.desktop_content(&mut ui, colors);
        ui
    }
    pub fn update(
        &mut self,
        renderer: &mut Renderer,
        hot: Option<Action>,
        pressed: Option<Action>,
        sub: Option<Flyout>,
        left: bool,
    ) -> Result<()> {
        renderer.set_glass(self.style.glass, self.style.glass_tint);
        let ui = self.display_list(hot, pressed, sub, left);
        // Fractional monitor and menu scales must round to the same pixel
        // grid for the texture and its stationary destination.
        self.layer = Some(renderer.texture_for(
            ui,
            SHADOW,
            &mut Editor::default(),
            Some(self.pose(1., left, false)),
        )?);
        Ok(())
    }
    pub fn pose(&self, t: f32, left: bool, up: bool) -> Place {
        animated(self.bounds, t, left, up)
    }
    pub fn paint_at(&self, renderer: &Renderer, p: Place) -> Result<()> {
        if let Some(layer) = &self.layer {
            // The layer includes the animation margin. Keep the material
            // inside it and snap both layers to the same presented pose.
            let p = p.aligned(renderer.surface.dpi);
            let sx = p.w / (self.bounds.w + SHADOW * 2.);
            let sy = p.h / (self.bounds.h + SHADOW * 2.);
            let face = Place {
                x: p.x + SHADOW * sx,
                bottom: p.bottom - SHADOW * sy,
                w: self.bounds.w * sx,
                h: self.bounds.h * sy,
                r: self.style.radius * sx.min(sy),
                alpha: p.alpha,
            };
            renderer.context_backdrop(face, self.style);
            renderer.composite(&layer.bmp, p, 1.)?;
        }
        Ok(())
    }
}
fn animated(r: Rect, t: f32, left: bool, up: bool) -> Place {
    let t = 1. - (1. - t.clamp(0., 1.)).powi(3);
    let scale = 0.94 + 0.06 * t;
    let x = r.x + if left { r.w * (1. - scale) } else { 0. };
    let y = r.y + if up { r.h * (1. - scale) } else { 0. };
    Place {
        x: x - SHADOW * scale,
        bottom: y + (r.h + SHADOW) * scale,
        w: (r.w + 2. * SHADOW) * scale,
        h: (r.h + 2. * SHADOW) * scale,
        r: 0.,
        alpha: 0.22 + 0.78 * t,
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub origin: POINT,
    pub width: i32,
    pub height: i32,
    pub left: bool,
    pub up: bool,
    pub dpi: f32,
}
impl Bounds {
    pub fn locate(point: POINT, panel: &mut Panel) -> Option<Self> {
        unsafe {
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let dpi = (x as f32 / 96.).clamp(0.75, 5.);
            let mut work = info.rcWork;
            // Respect both rows, including in overlay mode. The monitor may
            // also contain other toolbars, so never grow its working area.
            let edges = CLEARANCE.load(Ordering::Relaxed);
            let above = ((edges >> 16) as f32 * dpi).ceil() as i32;
            let below = ((edges & 65535) as f32 * dpi).ceil() as i32;
            work.top = work.top.max(info.rcMonitor.top + above);
            work.bottom = work.bottom.min(info.rcMonitor.bottom - below);
            // Menu size follows the user's setting independently of DPI.
            // Shrink the complete pair only if needed on a small display.
            let fit_x = (work.right - work.left) as f32 / (WIDTH + SIDE + GAP + 2. * SHADOW);
            let fit_y = (work.bottom - work.top) as f32 / (panel.bounds.h + 2. * SHADOW);
            let scale = (dpi * panel.style.scale).min(fit_x).min(fit_y);
            if scale < 0.60 {
                return None;
            }
            bounds(point, work, scale, panel)
        }
    }
}
fn bounds(point: POINT, work: RECT, dpi: f32, panel: &mut Panel) -> Option<Bounds> {
    let width = ((WIDTH + SIDE + GAP + 2. * SHADOW) * dpi).ceil() as i32;
    let height = ((panel.bounds.h + 2. * SHADOW) * dpi).ceil() as i32;
    if width > work.right - work.left || height > work.bottom - work.top {
        return None;
    }
    let left = point.x - work.left > work.right - point.x;
    let up = work.bottom - point.y < height;
    let pad = (SHADOW * dpi).round() as i32;
    let x = if left {
        point.x - width + pad - 2
    } else {
        point.x - pad + 2
    };
    let y = if up {
        point.y - height + pad - 2
    } else {
        point.y - pad + 2
    };
    let origin = POINT {
        x: x.clamp(work.left, work.right - width),
        y: y.clamp(work.top, work.bottom - height),
    };
    panel.bounds.x = SHADOW + if left { SIDE + GAP } else { 0. };
    panel.bounds.y = SHADOW;
    Some(Bounds {
        origin,
        width,
        height,
        left,
        up,
        dpi,
    })
}

pub(super) fn preview(items: bool) -> Result<(u32, u32, Vec<u8>)> {
    let sub = (!items).then_some(Flyout::View);
    let hot = Some(if items {
        Action::Open
    } else {
        Action::Size(48)
    });
    preview_frame(items, sub, hot, 1., 1.)
}

fn preview_frame(
    items: bool,
    sub: Option<Flyout>,
    hot: Option<Action>,
    opening: f32,
    unfolding: f32,
) -> Result<(u32, u32, Vec<u8>)> {
    let target = if items {
        Target::Selected(Selection {
            count: 1,
            cut: true,
            copy: true,
            rename: true,
            delete: true,
            folder: false,
        })
    } else {
        Target::Background(Background {
            can_create: true,
            size: 48,
            arrange: false,
            snap: true,
            sort: Some((Sort::Name, true)),
            ..Background::default()
        })
    };
    paint_preview(target, sub, hot, opening, unfolding)
}

pub(crate) fn preview_folder() -> Result<(u32, u32, Vec<u8>)> {
    let target = Target::Background(Background {
        explorer: true,
        can_create: true,
        can_paste: true,
        sort: Some((Sort::Name, true)),
        ..Default::default()
    });
    paint_preview(target, Some(Flyout::Create), Some(Action::Folder), 1., 1.)
}

fn paint_preview(
    target: Target,
    sub: Option<Flyout>,
    hot: Option<Action>,
    opening: f32,
    unfolding: f32,
) -> Result<(u32, u32, Vec<u8>)> {
    let mut first = Panel::new(target, None);
    first.bounds.x = SHADOW;
    first.bounds.y = SHADOW;
    let mut second = sub.map(|s| {
        let mut p = Panel::new(target, Some(s));
        p.attach(&first, s, false);
        p
    });
    let width = WIDTH
        + 2. * SHADOW
        + if matches!(target, Target::Selected(_)) {
            0.
        } else {
            SIDE + GAP
        };
    let height = first.bounds.h + 2. * SHADOW;
    let (w, h) = ((width * 2.) as i32, (height * 2.) as i32);
    let mut renderer = Renderer::new(w, h, 0, 0, 2.)?;
    first.update(&mut renderer, hot, None, sub, false)?;
    if let Some(p) = second.as_mut() {
        p.update(&mut renderer, hot, None, None, false)?;
    }
    renderer.begin();
    first.paint_at(&renderer, first.pose(opening, false, false))?;
    if let Some(p) = second.as_ref() {
        p.paint_at(&renderer, p.pose(unfolding, false, false))?;
    }
    renderer.finish()?;
    Ok((w as u32, h as u32, renderer.surface.pixels().to_vec()))
}

// Record only synthetic menu states. This path never asks Explorer for
// a selection and cannot invoke actions, even if a test is interrupted.
#[cfg(test)]
pub(crate) fn record_samples(folder: &std::path::Path) -> std::io::Result<()> {
    use Action::*;
    use Flyout::*;
    let write = |key: &str, file: bool, sub: Option<Flyout>, hot: Option<Action>, t: f32| {
        let (w, h, pixels) =
            preview_frame(file, sub, hot, if sub.is_some() { 1. } else { t }, t).unwrap();
        std::fs::write(folder.join(format!("menu-{key}-{w}x{h}.bgra")), pixels)
    };
    for i in 0..=4 {
        let t = (i as f32 / 3.9).min(1.);
        write(&format!("root{i}"), false, None, None, t)?;
        write(&format!("file{i}"), true, None, None, t)?;
        write(&format!("view{i}"), false, Some(View), Some(Fly(View)), t)?;
        write(
            &format!("new{i}"),
            false,
            Some(Create),
            Some(Fly(Create)),
            t,
        )?;
    }
    for (name, sub, action) in [
        ("on-view", None, Fly(View)),
        ("medium", Some(View), Size(48)),
        ("large", Some(View), Size(96)),
        ("on-new", None, Fly(Create)),
        ("folder", Some(Create), Folder),
        ("document", Some(Create), Document),
        ("personalize", None, Personalize),
    ] {
        write(name, false, sub, Some(action), 1.)?;
    }
    for (name, action) in [
        ("copy", Copy),
        ("rename", Rename),
        ("open", Open),
        ("shelf", AddToShelf),
        ("properties", Properties),
    ] {
        write(name, true, None, Some(action), 1.)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "appearance_tests.rs"]
mod appearance_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shelf_row_can_be_clicked_for_a_single_file_or_large_group() {
        for count in [1, 653] {
            let panel = Panel::new(
                Target::Selected(Selection {
                    count,
                    ..Default::default()
                }),
                None,
            );
            let row = panel
                .buttons
                .iter()
                .find(|b| b.row.action == Action::AddToShelf)
                .unwrap();
            let r = row.rect;
            assert!(r.y + r.h <= panel.bounds.h);
            assert_eq!(
                panel.hit((r.x + r.w / 2., r.y + r.h / 2.)),
                Some(Action::AddToShelf)
            );
        }
    }

    #[test]
    fn disabled_folder_actions_have_no_hit_target() {
        let panel = Panel::new(
            Target::Background(Background {
                explorer: true,
                ..Background::default()
            }),
            None,
        );
        for action in [
            Action::Paste,
            Action::Fly(Flyout::Create),
            Action::FolderProperties,
        ] {
            let button = panel
                .buttons
                .iter()
                .find(|b| b.row.action == action)
                .unwrap();
            let r = button.rect;
            let hit = panel.hit((r.x + r.w / 2., r.y + r.h / 2.));
            assert_eq!(hit, (action == Action::FolderProperties).then_some(action));
        }
    }
    #[test]
    fn both_corners_and_mixed_dpi_keep_every_button_inside_work_area() {
        let work = RECT {
            left: -2557,
            top: -600,
            right: -17,
            bottom: 730,
        };
        for dpi in [1., 1.25, 1.5, 2., 2.5] {
            for point in [
                POINT { x: -2556, y: 729 },
                POINT { x: -18, y: -599 },
                POINT { x: -1280, y: 140 },
            ] {
                let target = Target::Background(Background {
                    can_create: true,
                    can_paste: true,
                    ..Background::default()
                });
                let mut root = Panel::new(target, None);
                let b = bounds(point, work, dpi, &mut root).unwrap();
                assert!(b.origin.x >= work.left && b.origin.x + b.width <= work.right);
                assert!(b.origin.y >= work.top && b.origin.y + b.height <= work.bottom);
                for f in [Flyout::View, Flyout::Sort, Flyout::Create] {
                    let mut sub = Panel::new(target, Some(f));
                    sub.attach(&root, f, b.left);
                    assert!(sub.bounds.x >= 0. && sub.bounds.y >= 0.);
                    assert!((sub.bounds.x + sub.bounds.w) * dpi <= b.width as f32);
                    assert!((sub.bounds.y + sub.bounds.h) * dpi <= b.height as f32);
                    for button in &sub.buttons {
                        let p = (
                            sub.bounds.x + button.rect.x + 10.,
                            sub.bounds.y + button.rect.y + 5.,
                        );
                        assert_eq!(sub.hit(p), Some(button.row.action));
                        assert_eq!(root.hit(p), None);
                    }
                }
            }
        }
    }
    #[test]
    fn opening_keeps_its_anchor_and_reaches_the_final_size() {
        let r = Rect::new(100., 50., 320., 200.);
        for left in [false, true] {
            for up in [false, true] {
                let end = animated(r, 1., left, up);
                for n in 0..=20 {
                    let p = animated(r, n as f32 / 20., left, up);
                    let x = if left { p.x + p.w } else { p.x };
                    let y = if up { p.bottom } else { p.bottom - p.h };
                    assert!((x - if left { end.x + end.w } else { end.x }).abs() < 1.);
                    assert!((y - if up { end.bottom } else { end.bottom - end.h }).abs() < 1.);
                    assert!(p.alpha <= 1. && p.w <= end.w && p.h <= end.h);
                }
            }
        }
    }
}
