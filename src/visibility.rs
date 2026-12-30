//! Independent per-monitor reveal state. The layered window never moves.
//! A hidden panel has a transparent surface and cannot intercept video input.
use crate::{
    config::Config,
    layout::{HEIGHT, Place},
    shell::Screen,
};
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};

const LINGER: Duration = Duration::from_millis(650);
const SCREEN_CHECK: Duration = Duration::from_millis(135);

#[derive(Clone, Copy)]
struct Slide {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

#[derive(Default)]
pub struct Visibility {
    /// 0 is visible, 1 is fully below the last pixel.
    amount: f32,
    extra: f32,
    slide: Option<Slide>,
    linger: Option<Instant>,
    probe: Option<Instant>,
    pub fullscreen: bool,
    has_top: bool,
    no_bottom: bool,
    pub presented: f32,
    /// Set only after the actual surface has been cleared. A paused panel
    /// may still display a notification even though its offset is maximal.
    pub blank: bool,
}
impl Visibility {
    pub fn moving(&self) -> bool {
        self.slide.is_some()
    }
    pub fn visible(&self) -> bool {
        // The reveal starts below the screen. Its first frame still has
        // to be rendered to begin the synchronized menu transition.
        self.amount < 1. || self.slide.is_some_and(|s| s.to == 0.)
    }
    pub fn offset(&self, s: Screen) -> f32 {
        (self.amount * self.distance() * s.dpi).round() / s.dpi
    }
    fn distance(&self) -> f32 {
        HEIGHT + 14. + self.extra
    }
    pub fn translated(&self, mut p: Place, s: Screen, top: bool) -> Place {
        p.bottom += if top { -self.offset(s) } else { self.offset(s) };
        p
    }
    /// Clear the bounds of both the old and new positions in the DIB.
    pub fn sweep(&self, mut p: Place, offset: f32, top: bool) -> Place {
        let travel = offset.max(self.presented);
        p.h += travel;
        if !top {
            p.bottom += travel;
        }
        p
    }
    pub fn open(&mut self, now: Instant, animate: bool) {
        self.linger = Some(now + LINGER);
        self.set(now, true, animate && !self.fullscreen);
        self.probe = None;
    }
    /// Anchor the first menu frame to the last pixels the user actually
    /// saw, even when preparing the menu took longer than a slide.
    pub fn begin_reveal(&mut self, now: Instant) {
        if self.presented > 0. && !self.fullscreen {
            self.amount = (self.presented / self.distance()).min(1.);
            self.slide = None;
            self.set(now, true, true);
        }
    }
    pub(crate) fn sample(&mut self, now: Instant) {
        if let Some(slide) = self.slide {
            let time = now.saturating_duration_since(slide.start);
            if time >= slide.duration {
                self.slide = None;
                self.amount = slide.to;
            } else {
                let t = time.as_secs_f32() / slide.duration.as_secs_f32();
                self.amount = slide.from + (slide.to - slide.from) * (t * t * (3. - 2. * t));
            }
        }
    }
    pub(crate) fn set(&mut self, now: Instant, shown: bool, animate: bool) {
        let to = if shown { 0. } else { 1. };
        if !animate {
            self.slide = None;
            self.amount = to;
        } else if self.slide.map_or(self.amount, |s| s.to) != to {
            let distance = (to - self.amount).abs();
            let ms = if shown { 145. } else { 175. };
            self.slide = Some(Slide {
                from: self.amount,
                to,
                start: now,
                duration: Duration::from_millis((distance * ms).ceil().max(1.) as u64),
            });
        }
    }
    fn pointer(&self, s: Screen, p: POINT) -> bool {
        if !(s.left..s.left + s.width).contains(&p.x) || !(s.top..s.top + s.height).contains(&p.y) {
            return false;
        }
        let threshold = if !self.visible() {
            3.
        } else if self.slide.is_some_and(|m| m.to == 1.) {
            (self.distance() - self.offset(s)).max(3.)
        } else {
            self.distance() + 8.
        };
        let edge = (threshold * s.dpi).ceil() as i32;
        (self.has_top && p.y < s.top + edge) || (!self.no_bottom && p.y >= s.top + s.height - edge)
    }
    fn automatic(
        &mut self,
        now: Instant,
        screen: Screen,
        cursor: Option<POINT>,
        busy: bool,
        motion: bool,
    ) {
        if (busy && self.visible()) || cursor.is_some_and(|p| self.pointer(screen, p)) {
            self.linger = Some(now + LINGER);
        }
        let until = *self.linger.get_or_insert(now + LINGER);
        self.set(now, now < until, motion);
    }
    pub fn update(&mut self, now: Instant, screen: Screen, cfg: &Config, state: Activity) {
        let edges = cfg
            .arrangement
            .edges(cfg.music, cfg.islands, state.portable);
        self.has_top = edges.0;
        self.no_bottom = !edges.1;
        let depth = cfg.strip_height(screen.reserved) + cfg.bottom + 2.;
        self.extra = (depth - (HEIGHT + 14.)).max(0.);
        self.sample(now);
        if state.paused {
            self.set(now, false, false);
            self.probe = None;
            return;
        }
        if state.safe || state.menu {
            self.open(now, !state.safe && cfg.auto_hide && cfg.motion);
            return;
        }
        if !cfg.hide_in_games {
            self.probe = None;
            self.fullscreen = false;
        } else if self.probe.is_none_or(|next| now >= next) {
            self.probe = Some(now + SCREEN_CHECK);
            self.fullscreen = screen.covered_fullscreen();
        }
        if self.fullscreen {
            // Moving the mouse over a game's HUD or the video time bar
            // must never bring back either taskbar.
            self.linger = Some(now);
            self.set(now, false, false);
        } else if cfg.auto_hide {
            let mut cursor = POINT::default();
            self.automatic(
                now,
                screen,
                unsafe { GetCursorPos(&mut cursor) }.ok().map(|_| cursor),
                state.busy,
                cfg.motion,
            );
        } else {
            self.linger = None;
            self.set(now, true, false);
        }
    }
}
#[derive(Default, Copy, Clone)]
pub struct Activity {
    pub portable: bool,
    pub safe: bool,
    pub paused: bool,
    pub menu: bool,
    pub busy: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> Screen {
        Screen {
            left: -3840,
            top: -720,
            width: 3840,
            height: 2160,
            dpi: 3.,
            reserved: 48.,
            reserved_top: 0.,
        }
    }
    #[test]
    fn hidden_edge_is_local_and_never_appears_in_fullscreen() {
        let mut v = Visibility::default();
        let now = Instant::now();
        let s = screen();
        let mut cfg = Config::default();
        assert!(cfg.hide_in_games && !cfg.auto_hide);
        v.fullscreen = true;
        v.probe = Some(now + Duration::from_secs(1));
        for auto in [false, true] {
            cfg.auto_hide = auto;
            v.update(
                now,
                s,
                &cfg,
                Activity {
                    busy: true,
                    ..Default::default()
                },
            );
            assert!(!v.visible() && !v.moving());
        }
        let edge = POINT { x: -1, y: 1439 };
        assert!(v.pointer(s, edge));
        assert!(v.pointer(s, POINT { x: -3840, y: 1431 }));
        for p in [
            POINT { x: 0, y: 1439 },
            POINT { x: -3841, y: 1439 },
            POINT { x: -1, y: 1430 },
            POINT { x: -1, y: 1440 },
        ] {
            assert!(!v.pointer(s, p));
        }
        v.update(
            now,
            s,
            &cfg,
            Activity {
                menu: true,
                ..Default::default()
            },
        );
        assert!(v.visible() && !v.moving());
        cfg.auto_hide = false;
        cfg.hide_in_games = false;
        v.update(now, s, &cfg, Activity::default());
        assert!(!v.fullscreen && v.visible());
    }
    #[test]
    fn reverses_from_current_frame_without_a_jump() {
        let now = Instant::now();
        for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
            let s = Screen { dpi, ..screen() };
            let mut v = Visibility::default();
            v.automatic(now, s, None, false, true);
            v.automatic(now + LINGER, s, None, false, true);
            assert!(v.moving() && v.offset(s) == 0.);
            let mut last = 0.;
            for t in 0..=100 {
                v.sample(now + LINGER + Duration::from_millis(t));
                let at = v.offset(s) * dpi;
                assert!(at >= last && (at - at.round()).abs() < 0.001);
                last = at;
            }
            let at = now + LINGER + Duration::from_millis(100);
            let before = v.offset(s);
            assert!(before > 0.);
            v.automatic(at, s, Some(POINT { x: -10, y: 1431 }), false, true);
            assert_eq!(v.offset(s), before);
            v.sample(at + Duration::from_millis(180));
            assert_eq!(v.offset(s), 0.);
            assert!(!v.moving());
        }
    }
    #[test]
    fn launcher_reveal_reuses_the_last_drawn_frame_at_all_scales() {
        let start = Instant::now();
        let mut cfg = Config::default();
        cfg.auto_hide = true;
        cfg.motion = true;
        for dpi in [1., 1.25, 1.5, 1.75, 2., 3.] {
            for elapsed in [70, 180] {
                let s = Screen { dpi, ..screen() };
                let mut v = Visibility::default();
                v.set(start, false, true);
                let key = start + Duration::from_millis(elapsed);
                v.sample(key);
                let last = v.offset(s);
                assert!(last > 0.);
                v.presented = last;
                v.open(key, true);
                let menu = Activity {
                    menu: true,
                    ..Default::default()
                };
                let first = key + Duration::from_millis(260);
                v.update(first, s, &cfg, menu);
                v.begin_reveal(first);
                assert!(v.moving() && v.visible());
                assert_eq!(v.offset(s), last);
                v.update(first + Duration::from_millis(32), s, &cfg, menu);
                assert!(v.offset(s) < last);
                v.update(first + Duration::from_millis(170), s, &cfg, menu);
                assert_eq!(v.offset(s), 0.);
                assert!(!v.moving());
                v.set(first, false, false);
                v.open(first, false);
                assert!(v.visible() && !v.moving());
            }
        }
    }
    #[test]
    fn auto_hide_holds_while_busy_and_respects_disabled_motion() {
        let mut v = Visibility::default();
        let s = screen();
        let at = Instant::now();
        v.automatic(at, s, None, false, false);
        v.automatic(at + LINGER, s, None, true, false);
        assert!(v.visible());
        v.automatic(at + LINGER * 2, s, None, false, false);
        assert!(!v.visible() && !v.moving());
        v.automatic(at + LINGER * 3, s, None, true, false);
        assert!(!v.visible());
        v.automatic(
            at + LINGER * 3,
            s,
            Some(POINT { x: -12, y: 1439 }),
            false,
            false,
        );
        assert!(v.visible() && !v.moving());
    }
}
