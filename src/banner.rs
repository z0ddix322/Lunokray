//! The notification pill is an additional cached layer in the existing host.
//! No new HWND, focus changes or changes to the geometry of the dock.
use crate::{
    bar::{Bar, Notice},
    layout::{CONTROL, Place},
    ui::*,
};
use std::time::{Duration, Instant};

pub struct Banner {
    pub born: Instant,
    pub target: Place,
    enter: Duration,
    exit: Duration,
    origin: f32,
}
impl Banner {
    fn new(now: Instant, at: Place, origin: f32, motion: bool, calm: bool) -> Self {
        Self {
            born: now,
            target: at,
            enter: Duration::from_millis(if !motion {
                0
            } else if calm {
                135
            } else {
                230
            }),
            exit: Duration::from_millis(if !motion {
                0
            } else if calm {
                100
            } else {
                148
            }),
            origin,
        }
    }
    pub fn moving(&self, now: Instant, until: Instant) -> bool {
        now.saturating_duration_since(self.born) < self.enter
            || until.saturating_duration_since(now) < self.exit
    }
    pub fn sample(&self, now: Instant, until: Instant) -> Place {
        let ratio = |n: Duration, d: Duration| {
            if d.is_zero() {
                1.
            } else {
                (n.as_secs_f32() / d.as_secs_f32()).clamp(0., 1.)
            }
        };
        let enter = ratio(now.saturating_duration_since(self.born), self.enter);
        let exit = ratio(until.saturating_duration_since(now), self.exit);
        let t = enter.min(exit);
        if t == 1. {
            return self.target;
        }
        let ease = 1. - (1. - t).powi(3);
        let mut dest = self.target;
        let x = dest.x + dest.w * 0.5;
        dest.w *= 0.54 + 0.46 * ease;
        dest.h *= 0.64 + 0.36 * ease;
        dest.r = dest.r.min(dest.h * 0.5);
        dest.x = self.origin + (x - self.origin) * ease - dest.w * 0.5;
        dest.bottom += 14. * (1. - ease);
        dest.alpha = t * t * (3. - 2. * t);
        dest
    }
}
impl Bar {
    pub fn push_banner(&mut self, token: u64, source: &str, text: &str) {
        if !self.cfg.notice_banners
            || !self.visible
            || self.pause_until.is_some()
            || self.visibility.fullscreen
        {
            return;
        }
        if !self.page.is_empty() {
            if self.page != "notices" && self.page != "notices_access" {
                self.toast(text)
            }
            return;
        }
        let (sw, sh) = self.screen.logical();
        if sw < 240. || sh < 180. || self.visibility.presented > 0. {
            return;
        }
        let theme = self.theme_choice(CONTROL, "notices");
        let width = (sw - 20.).min(374.);
        let height = 74.;
        let mut ui = Ui::new(width, height, theme.color(self.cfg.accent));
        let serial = self.notices.banner_id();
        ui.rect(11., 16., 42., 42., 21., ui.accent);
        ui.icon(
            11.,
            16.,
            42.,
            42.,
            if source == "Таймер" {
                "\u{e823}"
            } else if source == "Календарь" {
                "\u{e787}"
            } else {
                "\u{ea8f}"
            },
            18.,
            INK,
        );
        let detail = source == "Windows" && width >= 300.;
        let edge = if detail { width - 80. } else { width - 43. };
        if source == "Windows"
            && let Some((app, status)) = text.rsplit_once("  ·  ")
        {
            ui.raw_text(66., 10., edge - 69., 24., app, 13.4, ui.accent, 600);
            ui.raw_text(66., 35., edge - 69., 26., status, 14., WHITE, 500);
        } else {
            ui.text(66., 10., edge - 69., 24., source, 13.4, ui.accent, 600);
            ui.raw_text(66., 35., edge - 69., 26., text, 14., WHITE, 500);
        }
        ui.hit(
            &format!("banner:open:{serial}:{token}"),
            0.,
            0.,
            edge,
            height,
            "",
        );
        if detail {
            ui.button(
                &format!("banner:detail:{serial}:{token}"),
                edge,
                16.,
                37.,
                42.,
                12.,
                "Показать сообщение",
            );
            ui.icon(edge, 16., 37., 42., "\u{e946}", 15., GREY);
        }
        ui.button(
            &format!("banner:close:{serial}"),
            width - 43.,
            16.,
            37.,
            42.,
            12.,
            "",
        );
        ui.icon(width - 43., 16., 37., 42., "\u{e8bb}", 13., GREY);
        if let Some(tint) = self.cfg.panel_colors.sections[CONTROL] {
            theme.tinted(&mut ui, tint);
        } else {
            theme.decorate(&mut ui, 0., self.cfg.glass, None);
        }
        let tray = self.shown[CONTROL];
        let origin = (tray.x + tray.w - 22.).clamp(width * 0.28 + 5., sw - width * 0.28 - 5.);
        let target = Place {
            x: (origin - width * 0.5).clamp(7., sw - width - 7.).round(),
            bottom: (sh - self.strip_inset() - 10.).round(),
            w: width,
            h: height,
            r: 21.,
            alpha: 1.,
        };
        if let Ok(layer) = self.renderer.texture(ui, 0., &mut self.editor) {
            self.hide_peek();
            self.tip.clear();
            let now = Instant::now();
            let until = now + Duration::from_millis(4400);
            let banner = Banner::new(now, target, origin, self.cfg.motion, self.cfg.calm);
            self.toast = Some(Notice {
                layer,
                place: banner.sample(now, until),
                until,
                sticky: true,
                banner: Some(banner),
            });
            self.redraw = true;
        }
    }
    pub fn banner_event(&mut self, e: &Event) -> bool {
        if !e.id.starts_with("banner:") {
            return false;
        }
        let current = self
            .toast
            .as_ref()
            .is_some_and(|n| n.banner.is_some() && n.layer.ui.hits.iter().any(|h| h.id == e.id));
        if current && e.kind == Kind::Click {
            self.toast = None;
            self.redraw = true;
            if let Some(token) = e.id.rsplit(':').next().and_then(|v| v.parse().ok()) {
                if e.id.starts_with("banner:open:") {
                    self.open_notice(token);
                } else if e.id.starts_with("banner:detail:") {
                    self.notice_details(token);
                }
            }
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_entrance_hold_exit_and_reduced_motion() {
        let a = Instant::now();
        let until = a + Duration::from_secs(3);
        let target = Place {
            x: 200.,
            bottom: 550.,
            w: 368.,
            h: 74.,
            r: 21.,
            alpha: 1.,
        };
        for calm in [false, true] {
            let banner = Banner::new(a, target, 350., true, calm);
            assert_eq!(banner.sample(a, until).alpha, 0.);
            let mut last = 0.;
            for t in 0..250 {
                let p = banner.sample(a + Duration::from_millis(t), until);
                assert!(p.alpha >= last && p.alpha <= 1. && p.w <= target.w && p.bottom < 570.);
                last = p.alpha;
            }
            assert_eq!(banner.sample(a + Duration::from_millis(400), until), target);
            assert!(!banner.moving(a + Duration::from_secs(1), until));
            assert!(banner.moving(until - Duration::from_millis(50), until));
            assert_eq!(banner.sample(until, until).alpha, 0.);
        }
        let still = Banner::new(a, target, 350., false, false);
        assert_eq!(still.sample(a, until), target);
        assert!(!still.moving(a, until));
    }
}
