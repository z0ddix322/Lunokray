use crate::{sizing::Sizes, ui::Rect};
use std::time::{Duration, Instant};
pub const N: usize = 4;
pub const APPS: usize = 0;
pub const MUSIC: usize = 1;
pub const CONTROL: usize = 2;
pub const DATE: usize = 3;
pub const IDS: [&str; 4] = ["apps", "music", "controls", "date"];
pub const HEIGHT: f32 = 44.0;
pub const MARGIN: f32 = 16.0;
pub const MS: u64 = 224;
pub fn slot(page: &str) -> usize {
    match page {
        "music" | "notes" | "calc" | "hub" => MUSIC,
        "clock" | "calendar" => DATE,
        "pip" => MUSIC,
        "controls" | "quick_power" | "links" | "themes" | "notices" | "notices_access" | "look"
        | "gallery" | "sizes" | "spaces" | "personal" | "hotkeys" | "outputs" | "tray"
        | "style" | "wallfiles" | "taskbar" | "system_tools" => CONTROL,
        _ => APPS,
    }
}
pub fn body(page: &str) -> (f32, f32) {
    match page {
        "launcher" => (692., 460.),
        "search" => (692., 302.),
        "windows" => (692., 470.),
        "pip" => (386., 496.),
        "controls" => (334., 475.),
        "personal" => (384., 500.),
        "spaces" => (740., 464.),
        "tray" => (354., 214.),
        "outputs" => (348., 354.),
        "themes" => (404., 526.),
        "gallery" => (384., 566.),
        "notices" => (390., 485.),
        "notices_access" => (390., 428.),
        "quick_power" => (350., 425.),
        "links" => (350., 386.),
        "look" => (360., 560.),
        "sizes" => crate::sizing::BODY,
        "taskbar" => (384., 552.),
        "system_tools" => (384., 486.),
        "style" => (392., 533.),
        "wallfiles" => (392., 490.),
        "hotkeys" => (382., 493.),
        "clock" => (382., 482.),
        "calendar" => (720., 442.),
        "notes" => (752., 456.),
        "calc" => (312., 460.),
        "music" => (348., 494.),
        "hub" => (390., 410.),
        _ => (0., 0.),
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub x: f32,
    pub bottom: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub alpha: f32,
}
impl Place {
    pub fn rect(self) -> Rect {
        Rect::new(self.x, self.bottom - self.h, self.w, self.h)
    }
    // Quantise only final destinations. Animated positions stay continuous.
    pub fn aligned(mut self, dpi: f32) -> Self {
        let snap = |v: f32| (v * dpi).round() / dpi;
        self.x = snap(self.x);
        self.w = snap(self.w);
        self.h = snap(self.h);
        self.bottom = snap(self.bottom);
        self
    }
    fn mix(self, b: Self, p: f32) -> Self {
        if p >= 1.0 {
            return b;
        }
        if p <= 0.0 {
            return self;
        }
        let f = |x: f32, y: f32| x + (y - x) * p;
        Self {
            x: f(self.x, b.x),
            bottom: f(self.bottom, b.bottom),
            w: f(self.w, b.w),
            h: f(self.h, b.h),
            r: f(self.r, b.r),
            alpha: f(self.alpha, b.alpha),
        }
    }
}
pub type Row = [Place; N];
#[derive(Clone, Copy)]
pub struct Geometry {
    pub left: bool,
    pub screen: (f32, f32),
    pub widths: [f32; 4],
    pub bottom: f32,
    pub islands: bool,
    pub sizes: Sizes,
    pub flat: bool,
    pub order: [usize; 4],
    pub music: bool,
    pub active: Option<(usize, (f32, f32))>,
    pub reserve: f32,
}
impl Geometry {
    pub fn row(self) -> Row {
        let (width, height) = self.screen;
        let mut out = [Place::default(); 4];
        let active = self.active.map(|a| a.0);
        let mut s = self.sizes.scale(self.islands, self.reserve);
        let space = (width - 22.).max(1.);
        let gap = (self.sizes.gap as f32).min(space * 0.04);
        let shown = |i: usize| i != MUSIC || self.music || active == Some(i);
        let n = self.order.iter().filter(|&&i| shown(i)).count();
        let gaps = gap * (n - 1) as f32;
        let need: f32 = self
            .order
            .iter()
            .filter(|&&i| shown(i) && Some(i) != active)
            .map(|&i| self.widths[i])
            .sum();
        let (pw, ph) = if let Some((_, (w, h))) = self.active {
            (w + 2. * MARGIN, h + 2. * MARGIN)
        } else {
            (0., 0.)
        };
        let z = if pw > 0. {
            self.sizes
                .menu_scale()
                .min(space / pw)
                .min((height - 18. - self.bottom).max(1.) / ph)
        } else {
            1.0
        };
        let fits = need * s + gaps + pw * z <= space;
        let single = !fits && active.is_some() && (space - gaps - pw * z) < need * 0.73;
        if single {
            // Keep the disappearing blocks on-screen throughout the transition.
            let idle: f32 = self.widths.iter().sum();
            s = s.min((space - gaps) / idle.max(1.));
        } else if !fits {
            s = s.min((space - gaps - pw * z).max(1.) / need.max(1.));
        }
        let total = if single {
            pw * z
        } else {
            need * s + gaps + pw * z
        };
        let mut x = if self.left {
            11.
        } else {
            ((width - total) * 0.5).round()
        };
        for i in self.order {
            let expanded = Some(i) == active;
            let visible = shown(i) && (!single || expanded);
            let (w, h) = if expanded {
                (pw * z, ph * z)
            } else {
                (self.widths[i] * s, HEIGHT * s)
            };
            let r = if expanded {
                if self.flat { 18. } else { 26. }
            } else if self.flat {
                13.
            } else {
                22.
            };
            let lx = if visible {
                x
            } else {
                (x - w * 0.5).clamp(0., (width - w).max(0.))
            };
            out[i] = Place {
                x: lx.round(),
                bottom: height - self.bottom,
                w: w.round(),
                h: h.round(),
                r: r * if expanded { z } else { s },
                alpha: if visible { 1. } else { 0. },
            };
            if visible {
                x += w + gap;
            }
        }
        out
    }
}
pub struct Motion {
    pub from: Row,
    pub to: Row,
    pub since: Instant,
    pub length: Duration,
    pub calm: bool,
}
impl Motion {
    pub fn new(row: Row, now: Instant) -> Self {
        Self {
            from: row,
            to: row,
            since: now,
            length: Duration::ZERO,
            calm: false,
        }
    }
    pub fn progress(&self, now: Instant) -> f32 {
        if self.length.is_zero() {
            return 1.;
        }
        (now.saturating_duration_since(self.since).as_secs_f32() / self.length.as_secs_f32())
            .clamp(0., 1.)
    }
    pub fn moving(&self, now: Instant) -> bool {
        self.progress(now) < 1.
    }
    pub fn at(&self, now: Instant) -> Row {
        let p = self.progress(now);
        // All edges use exactly the same monotone curve. Never animate top and height separately.
        let t = if self.calm {
            p * p * (3. - 2. * p)
        } else {
            1. - (1. - p).powi(4) * (1. + 4. * p)
        };
        std::array::from_fn(|i| self.from[i].mix(self.to[i], t))
    }
    // Only the texture springs. Its clipping shape and the other blocks
    // remain monotone and keep their bottom edges locked to the same pixel.
    pub fn content_scale(&self, entering: f32) -> f32 {
        if self.calm {
            return 1.;
        }
        let t = entering.clamp(0., 1.);
        1. - 0.04 * (1. - t).powi(2) * (1. - 4. * t)
    }
    pub fn transition(&mut self, displayed: Row, target: Row, now: Instant, ms: u64) {
        self.from = displayed;
        self.to = target;
        self.since = now;
        self.length = Duration::from_millis(ms);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn g() -> Geometry {
        Geometry {
            left: false,
            screen: (1920., 600.),
            widths: [464., 254., 165., 118.],
            bottom: 4.,
            islands: false,
            sizes: Sizes::default(),
            flat: false,
            order: [0, 1, 2, 3],
            music: true,
            active: None,
            reserve: 48.,
        }
    }
    #[test]
    fn opens_without_a_jump() {
        let mut layout = g();
        let now = Instant::now();
        let idle = layout.row();
        assert_eq!(idle[0].x, 449.);
        let mut m = Motion::new(idle, now);
        for page in [
            "launcher",
            "controls",
            "look",
            "style",
            "wallfiles",
            "calendar",
            "clock",
            "hub",
            "music",
            "notes",
            "search",
            "windows",
        ] {
            layout.active = Some((slot(page), body(page)));
            let old = m.at(now + Duration::from_millis(32));
            m.transition(old, layout.row(), now, MS);
            for k in 0..=250 {
                let r = m.at(now + Duration::from_millis(k));
                for (i, p) in r.iter().enumerate() {
                    if k == 0 {
                        assert_eq!(p.x, old[i].x);
                        assert_eq!(p.h, old[i].h);
                    }
                    assert_eq!(p.bottom, 596.);
                    assert!(p.x >= 0. && p.rect().y >= 0. && p.x + p.w <= 1920.);
                    if i > 0 {
                        assert!((p.x - r[i - 1].x - r[i - 1].w) >= 5.98);
                    }
                }
            }
        }
    }
    #[test]
    fn calm_motion_is_uniform_and_spring_stays_within_the_mask() {
        let mut layout = g();
        let now = Instant::now();
        let from = layout.row();
        layout.active = Some((APPS, body("launcher")));
        let to = layout.row();
        let mut motion = Motion::new(from, now);
        motion.transition(from, to, now, MS);
        let mut peak = 0f32;
        for i in 0..=100 {
            let z = motion.content_scale(i as f32 / 100.);
            assert!((0.959..=1.011).contains(&z));
            peak = peak.max(z);
        }
        assert!(peak > 1.005);
        assert_eq!(motion.content_scale(1.), 1.);
        let at = now + Duration::from_millis(MS / 2);
        let spring = motion.at(at);
        motion.calm = true;
        assert_eq!(motion.content_scale(0.5), 1.);
        assert_ne!(spring, motion.at(at));
        assert_eq!(motion.at(at)[APPS], from[APPS].mix(to[APPS], 0.5));
        assert_eq!(motion.at(now), from);
        assert_eq!(motion.at(now + Duration::from_millis(MS)), to);
    }
    #[test]
    fn fits_different_desktops() {
        for width in [800., 1024., 1280., 1536., 1920., 2560.] {
            for page in [
                "launcher", "controls", "calendar", "clock", "music", "notes",
            ] {
                let mut a = g();
                a.screen = (width, 600_f32.min(width * 0.5625));
                a.active = Some((slot(page), body(page)));
                for p in a.row() {
                    if p.alpha > 0. {
                        assert!(p.x >= 0. && p.x + p.w <= width && p.rect().y >= 0.);
                    }
                }
            }
        }
    }
}
