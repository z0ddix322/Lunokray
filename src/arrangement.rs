//! Top and bottom rows share one model, hit map and monitor projection.
//! A floating Start surface leaves both rows intact.
use crate::{
    bar::Bar,
    i18n::pick,
    layout::{APPS, CONTROL, MARGIN, N, Place, Row, body},
    ui::*,
};
use serde::{Deserialize, Serialize};
use windows::{Win32::Graphics::Direct2D::ID2D1Bitmap, core::Result};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Options {
    #[serde(deserialize_with = "crate::clusters::read_edges")]
    pub top: [bool; N],
    pub groups: crate::clusters::Groups,
    pub centered: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            top: [false; N],
            groups: Default::default(),
            centered: true,
        }
    }
}
impl Options {
    pub fn edges(self, music: bool, islands: bool, portable: bool) -> (bool, bool) {
        let mut edges = (false, false);
        for (i, &upper) in self.top.iter().enumerate() {
            if !crate::layout::present(i, music, islands, portable) {
                continue;
            }
            if upper {
                edges.0 = true
            } else {
                edges.1 = true
            }
        }
        edges
    }
    fn popup(self, id: &str) -> bool {
        id == "arrange" || (self.centered && matches!(id, "launcher" | "search"))
    }
}
pub(crate) const SPLIT: [bool; N] = [false, false, true, true, true, true, true, true, true, true];
const PRESETS: [[bool; N]; 3] = [[false; N], SPLIT, [true; N]];

pub(crate) fn title() -> &'static str {
    pick("Расположение блоков", "Panel layout", "面板布局")
}
mod controls;

fn free_area(dimensions: (f32, f32), row: Row, top: [bool; N]) -> Rect {
    let (w, h) = dimensions;
    let mut above = 0f32;
    let mut below = h;
    for (i, p) in row.into_iter().enumerate() {
        if p.alpha < 0.5 {
            continue;
        }
        if top[i] {
            above = above.max(p.bottom)
        } else {
            below = below.min(p.rect().y)
        }
    }
    Rect::new(0., above, w, (below - above).max(1.))
}
fn centered(area: Rect, screen: (f32, f32), size: (f32, f32), zoom: f32, dpi: f32) -> Place {
    let (width, height) = (size.0 + 2. * MARGIN, size.1 + 2. * MARGIN);
    let z = zoom
        .min((area.w - 24.).max(1.) / width)
        .min((area.h - 24.).max(1.) / height);
    let (w, h) = (width * z, height * z);
    let lo = area.y + 12.;
    let hi = (area.y + area.h - 12. - h).max(lo);
    let top = ((screen.1 - h) / 2.).clamp(lo, hi);
    Place {
        x: area.x + (area.w - w) / 2.,
        bottom: top + h,
        w,
        h,
        r: 24. * z,
        alpha: 1.,
    }
    .aligned(dpi)
}
fn launch_pose(goal: Place, area: Rect, top: bool, calm: bool) -> Place {
    let mut p = goal;
    p.alpha = 0.;
    let aspect = if calm { 1. } else { 0.954 };
    p.h *= aspect;
    p.w *= aspect;
    p.x += (goal.w - p.w) * 0.5;
    p.bottom -= (goal.h - p.h) * 0.5;
    p.r *= aspect;
    if !calm {
        let travel = if top {
            (p.rect().y - area.y - 7.).clamp(0., 112.)
        } else {
            (area.y + area.h - p.bottom - 7.).clamp(0., 112.)
        };
        p.bottom += if top { -travel } else { travel };
    }
    p
}

#[derive(Default)]
pub(crate) struct Transition {
    old: Option<(ID2D1Bitmap, Place, usize)>,
    pub(crate) last: Option<Place>,
    entering: bool,
    from_top: bool,
}
impl Transition {
    pub fn live(&self) -> bool {
        self.old.is_some() || self.last.is_some() || self.entering
    }
}

impl Bar {
    pub(crate) fn centered(&self) -> bool {
        self.cfg.arrangement.popup(self.page)
    }
    pub(crate) fn centered_apps(&self) -> bool {
        self.centered() && self.page != "arrange"
    }
    pub(crate) fn floating_page(&self) -> bool {
        self.centered() || matches!(self.page, "appmenu" | "sizes" | "colors")
    }
    pub(crate) fn banner_area(&self) -> Rect {
        let mut g = self.geometry();
        g.active = None;
        let mut row = g.row();
        for p in &mut row {
            *p = p.aligned(self.screen.dpi);
        }
        free_area(g.screen, row, g.top)
    }
    /// Keep a result toast beside the occupied edge, between both rails for
    /// a split layout. Tooltips follow the pointer, always clear of the Dock.
    pub(crate) fn feedback_bottom(&self, sticky: bool) -> f32 {
        const HEIGHT: f32 = 34.;
        let safe = self.banner_area();
        let top_only = !self
            .cfg
            .arrangement
            .edges(
                self.cfg.music,
                self.cfg.islands,
                self.devices.state.portable,
            )
            .1;
        let ceiling = safe.y + 7.;
        let limit = (safe.y + safe.h - 7.).max(ceiling + HEIGHT);
        if !sticky {
            let above = self.pointer.1 - 20.;
            let y = if above < ceiling + HEIGHT {
                self.pointer.1 + 57.
            } else {
                above
            };
            return y.clamp(ceiling + HEIGHT, limit);
        }
        let free = free_area(
            self.screen.logical(),
            self.motion.to,
            self.cfg.arrangement.top,
        );
        let top = (free.y + 9.).max(ceiling);
        let bottom = (free.y + free.h - 9.).min(limit);
        if bottom - top < HEIGHT {
            return if top_only { ceiling + HEIGHT } else { limit };
        }
        if let Some((_, p)) = self.menu.as_ref() {
            let above = p.rect().y - 9.;
            let below = p.bottom + 9. + HEIGHT;
            if above >= top + HEIGHT && !top_only {
                return above.min(bottom);
            }
            if below <= bottom {
                return below.max(top + HEIGHT);
            }
            if above >= top + HEIGHT {
                return above.min(bottom);
            }
        }
        if top_only { top + HEIGHT } else { bottom }
    }
    pub(crate) fn float_place(&self) -> Place {
        centered(
            self.banner_area(),
            self.screen.logical(),
            body(self.page),
            self.cfg.sizes.menu_scale(),
            self.screen.dpi,
        )
    }
    pub(crate) fn prepare_center(&mut self, next: &'static str) {
        let enter = self.cfg.arrangement.popup(next);
        if self.centered()
            && let Some((layer, _)) = &self.menu
            && let Some(last) = self.center.last
        {
            let slot = if self.centered_apps() { APPS } else { CONTROL };
            self.center.old = Some((layer.bmp.clone(), last, slot));
            self.center.from_top = self.cfg.arrangement.top[slot];
        } else if let Some(last) = self.center.last
            && let Some((_, p, _)) = &mut self.center.old
        {
            *p = last;
        }
        self.center.entering = enter;
        if enter && self.center.old.is_none() {
            self.center.from_top =
                self.cfg.arrangement.top[if next == "arrange" { CONTROL } else { APPS }];
        }
    }
    pub(crate) fn float_mask(&self) -> bool {
        self.center.live() || self.centered()
    }
    /// Share the exact eased bounds between composition and damage tracking.
    pub(crate) fn center_pose(&self, progress: f32) -> Option<(Place, usize, f32)> {
        if !self.float_mask() {
            return None;
        }
        let current = if self.centered() {
            self.menu.as_ref()
        } else {
            None
        };
        let old = self.center.old.as_ref();
        if current.is_none() && (old.is_none() || progress >= 1.) {
            return None;
        }
        let area = self.banner_area();
        let hidden = |p| launch_pose(p, area, self.center.from_top, self.cfg.calm);
        let t = if self.cfg.calm {
            progress * progress * (3. - 2. * progress)
        } else {
            1. - (1. - progress).powi(4) * (1. + 4. * progress)
        };
        let (place, slot) = if let Some((_, goal)) = current {
            let p = if self.center.entering {
                old.map(|o| o.1)
                    .unwrap_or_else(|| hidden(*goal))
                    .mix(*goal, t)
            } else {
                *goal
            };
            (p, if self.centered_apps() { APPS } else { CONTROL })
        } else if let Some((_, from, slot)) = old {
            (from.mix(hidden(*from), t), *slot)
        } else {
            return None;
        };
        Some((place, slot, t))
    }
    pub(crate) fn paint_center(
        &mut self,
        pose: Option<(Place, usize, f32)>,
        progress: f32,
    ) -> Result<()> {
        let Some((place, slot, t)) = pose else {
            self.center = Default::default();
            return Ok(());
        };
        let current = if self.centered() {
            self.menu.as_ref()
        } else {
            None
        };
        let old = self.center.old.as_ref();
        self.center.last = Some(place);
        self.renderer
            .popup_backdrop(place, 0xff121217, self.cfg.panel_colors.sections[slot]);
        if let Some((bmp, from, _)) = old {
            let alpha = if current.is_some() { 1. - t } else { 1. };
            self.renderer.reveal(bmp, place, *from, alpha, 1.)?;
        }
        if let Some((layer, goal)) = current {
            if old.is_some() {
                self.renderer.reveal(&layer.bmp, place, *goal, t, 1.)?;
            } else {
                self.renderer.composite(&layer.bmp, place, 1.)?;
            }
        }
        if progress >= 1. {
            self.center.old = None;
            self.center.entering = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        layout::{Geometry, slot},
        shell::Screen,
        sizing::Sizes,
    };
    #[test]
    fn projections_on_both_edges_keep_centered_content_clear() {
        for (width, height, dpi) in [
            (800, 600, 1.),
            (1366, 768, 1.25),
            (1920, 1080, 1.5),
            (3840, 2160, 3.),
            (1440, 2560, 1.75),
            (3440, 1440, 1.),
        ] {
            let display = Screen {
                width,
                height,
                left: -width,
                top: -height,
                dpi,
                reserved: 48.,
                reserved_top: 0.,
            };
            let screen = display.logical();
            for bits in (0..16).chain([0x3ff, 0x3fc, 0x21e, 0x1ac, 0x28, 0x180, 0x340, 0x54]) {
                let top = std::array::from_fn(|i| bits & (1 << i) != 0);
                for music in [true, false] {
                    let options = Options {
                        groups: Default::default(),
                        top,
                        centered: true,
                    };
                    let g = Geometry {
                        screen,
                        top,
                        music,
                        widths: [806., 254., 40., 142., 40., 44., 72., 0., 0., 0.],
                        groups: crate::clusters::Groups::default(),
                        bottom: 12.,
                        left: false,
                        islands: true,
                        flat: false,
                        order: [2, 4, 5, 6, 1, 0, 3, 7, 8, 9],
                        reserve: 48.,
                        active: None,
                        sizes: Sizes {
                            panel: 150,
                            menus: 125,
                            ..Default::default()
                        },
                    };
                    let visible = options.edges(music, true, true);
                    let idle = g.row();
                    let area = free_area(screen, idle, top);
                    assert!(area.h > 0.);
                    assert_eq!(
                        visible,
                        (
                            g.depth(display, false, true) > 0,
                            g.work_depth(display, false) > 0
                        )
                    );
                    assert_eq!(g.depth(display, true, true), 0);
                    for page in ["arrange", "launcher", "search"] {
                        let p = centered(area, screen, body(page), 1.25, dpi);
                        assert!(p.x >= 0. && p.x + p.w <= screen.0);
                        assert!((p.x + p.w / 2. - screen.0 / 2.).abs() <= 1. / dpi);
                        for upper in [true, false] {
                            let from = launch_pose(p, area, upper, false);
                            for t in 0..=10 {
                                let rect = from.mix(p, t as f32 / 10.);
                                assert!(
                                    rect.rect().y >= area.y + 4.
                                        && rect.bottom < area.y + area.h - 4.
                                );
                            }
                        }
                    }
                    for page in ["look", "calendar", "music", "controls", "clips", "launcher"] {
                        let test = Geometry {
                            active: Some((slot(page), body(page))),
                            ..g
                        };
                        assert_eq!(
                            test.depth(display, false, true),
                            g.depth(display, false, true)
                        );
                        assert_eq!(
                            test.work_depth(display, false),
                            g.work_depth(display, false)
                        );
                        let row = test.row();
                        for (i, p) in row.into_iter().enumerate() {
                            if p.alpha < 0.7 {
                                continue;
                            }
                            assert!(
                                p.x >= 0.
                                    && p.x + p.w <= screen.0 + 0.5
                                    && p.rect().y >= 0.
                                    && p.bottom <= screen.1,
                                "{page} {p:?} {screen:?}"
                            );
                            for other in row.iter().skip(i + 1).filter(|v| v.alpha > 0.5) {
                                assert!(
                                    other.x >= p.x + p.w
                                        || p.x >= other.x + other.w
                                        || p.bottom <= other.rect().y
                                        || other.bottom <= p.rect().y,
                                    "capsules overlapped on {page} {row:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn settings_survive_upgrade_and_reset_without_pushing_an_island() {
        let plain: crate::config::Config =
            serde_json::from_str(r#"{"Crown":{"Lens":true},"Music":true}"#).unwrap();
        assert_eq!(plain.arrangement, Options::default());
        let mut next = plain;
        next.arrangement = Options {
            top: PRESETS[1],
            groups: Default::default(),
            centered: false,
        };
        let round: crate::config::Config =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        assert_eq!(round.arrangement, next.arrangement);
        assert!(round.clip_history);
    }
}
