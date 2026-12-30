//! Native, cached notification cards. The aura is a separate transparent
//! texture so it cannot recolour a user-tinted card or intercept a click.
use crate::{
    bar::{Bar, Notice},
    graphics::{Layer, Renderer},
    i18n::pick,
    layout::{CONTROL, Place},
    ui::*,
};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::time::{Duration, Instant};

const GLOW: f32 = 12.;
const MARGIN: f32 = 18.;
const HEIGHT: f32 = 74.;
pub(crate) const DURATIONS: [u8; 3] = [3, 5, 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    #[default]
    #[serde(other)]
    BottomRight,
}

impl Position {
    pub(crate) const ALL: [Self; 6] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopCenter => "top-center",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomCenter => "bottom-center",
            Self::BottomRight => "bottom-right",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::TopLeft => pick("Сверху слева", "Top left", "左上"),
            Self::TopCenter => pick("Сверху по центру", "Top center", "顶部居中"),
            Self::TopRight => pick("Сверху справа", "Top right", "右上"),
            Self::BottomLeft => pick("Снизу слева", "Bottom left", "左下"),
            Self::BottomCenter => pick("Снизу по центру", "Bottom center", "底部居中"),
            Self::BottomRight => pick("Снизу справа", "Bottom right", "右下"),
        }
    }
    fn at_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopCenter | Self::TopRight)
    }
    fn anchor(self) -> f32 {
        match self {
            Self::TopLeft | Self::BottomLeft => 0.,
            Self::TopCenter | Self::BottomCenter => 0.5,
            Self::TopRight | Self::BottomRight => 1.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(crate) struct Options {
    pub(crate) position: Position,
    pub(crate) glow: bool,
    pub(crate) seconds: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            position: Position::default(),
            glow: true,
            seconds: 5,
        }
    }
}

impl Options {
    pub(crate) fn position_name(&self) -> &'static str {
        self.position.name()
    }
    pub(crate) fn glow_enabled(&self) -> bool {
        self.glow
    }
    pub(crate) fn at_top(&self) -> bool {
        self.position.at_top()
    }
    pub(crate) fn duration(self) -> u8 {
        if DURATIONS.contains(&self.seconds) {
            self.seconds
        } else {
            Self::default().seconds
        }
    }
    fn placement(self, area: Rect, dpi: f32) -> Option<Place> {
        if area.w < 240. || area.h < HEIGHT + 2. * MARGIN {
            return None;
        }
        let width = (area.w - 2. * MARGIN).min(374.);
        let at = Place {
            x: area.x + MARGIN + (area.w - 2. * MARGIN - width) * self.position.anchor(),
            bottom: if self.at_top() {
                area.y + MARGIN + HEIGHT
            } else {
                area.y + area.h - MARGIN
            },
            w: width,
            h: HEIGHT,
            r: 21.,
            alpha: 1.,
        };
        Some(at.aligned(dpi))
    }
}

// A rounded rectangle distance field in premultiplied BGRA. Only the outside
// is lit. The transparent middle preserves the normal Glass and colour paths.
fn halo(target: Place, accent: u32) -> Ui {
    let (width, height) = (target.w + GLOW * 2., target.h + GLOW * 2.);
    let (w, h) = ((width * 2.).ceil() as u32, (height * 2.).ceil() as u32);
    let mut pixels = vec![0_u8; (w * h * 4) as usize];
    let channels = [accent & 255, (accent >> 8) & 255, (accent >> 16) & 255];
    let distance = |n: u32, span: f32, count: u32| {
        let local = (n as f32 + 0.5) * span / count as f32;
        ((local - 0.5 * span).abs() - 0.5 * span + GLOW + target.r).max(0.)
    };
    for y in 0..h {
        let dy = distance(y, height, h);
        for x in 0..w {
            let dx = distance(x, width, w);
            if dx == 0. && dy == 0. {
                continue;
            }
            let d = (dx * dx + dy * dy).sqrt() - target.r;
            if !(-0.5..GLOW).contains(&d) {
                continue;
            }
            let soft = (1. - d / GLOW).min(1.).powi(2);
            let edge = (1. - d / 2.4).clamp(0., 1.).powi(2);
            let a = ((128. * soft + 86. * edge) * (d + 0.5).min(1.)).round() as u32;
            let i = ((y * w + x) * 4) as usize;
            for (dst, c) in pixels[i..i + 3].iter_mut().zip(channels) {
                *dst = ((a * c + 127) / 255) as u8;
            }
            pixels[i + 3] = a as u8;
        }
    }
    let mut ui = Ui::new(width, height, accent);
    ui.image(0., 0., width, height, 0., &Image::new(w, h, pixels));
    ui
}

pub struct Banner {
    pub born: Instant,
    pub target: Place,
    enter: Duration,
    exit: Duration,
    position: Position,
    zoom: f32,
    pulse: bool,
    glow: Option<Layer>,
    painted: Cell<Option<Instant>>,
    pub(crate) preview: bool,
}
impl Banner {
    fn new(now: Instant, at: Place, opt: Options, motion: bool, calm: bool) -> Self {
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
            position: opt.position,
            zoom: if calm { 0. } else { 0.07 },
            pulse: opt.glow_enabled() && motion && !calm,
            glow: None,
            painted: Cell::new(None),
            preview: false,
        }
    }
    pub fn moving(&self, now: Instant, until: Instant) -> bool {
        now.saturating_duration_since(self.born) < self.enter
            || until.saturating_duration_since(now) < self.exit
            || (self.pulse
                && self.glow.is_some()
                && self
                    .painted
                    .get()
                    .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(40)))
    }
    fn intensity(&self, now: Instant) -> f32 {
        if !self.pulse {
            return 0.68;
        }
        let t = now.saturating_duration_since(self.born).as_secs_f32();
        0.71 - 0.28 * (std::f32::consts::TAU * t / 2.35).cos()
    }
    pub(crate) fn extent(&self, at: Place) -> Place {
        if self.glow.is_none() {
            return at;
        }
        let pad = GLOW * at.w / self.target.w;
        Place {
            x: at.x - pad,
            bottom: at.bottom + pad,
            w: at.w + pad * 2.,
            h: at.h + pad * 2.,
            r: 0.,
            alpha: at.alpha,
        }
    }
    pub(crate) fn paint_glow(
        &self,
        renderer: &Renderer,
        at: Place,
        now: Instant,
    ) -> windows::core::Result<()> {
        if let Some(glow) = &self.glow {
            let outer = self.extent(at);
            renderer.composite(&glow.bmp, outer, self.intensity(now))?;
            self.painted.set(Some(now));
        }
        Ok(())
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
        let offset = (1. - t).powi(3);
        let scale = 1. - self.zoom * offset;
        let mut dest = self.target;
        dest.w *= scale;
        dest.h *= scale;
        dest.r *= scale;
        dest.x += (self.target.w - dest.w) * self.position.anchor();
        if self.position.at_top() {
            dest.bottom -= self.target.h - dest.h + 5. * offset;
        } else {
            dest.bottom += 5. * offset;
        }
        dest.alpha = t * t * (3. - 2. * t);
        dest
    }
}
impl Bar {
    pub fn push_banner(&mut self, token: u64, source: &str, text: &str) {
        if self.cfg.notice_banners && self.page != "notices" && !self.spaces.muted() {
            self.show_banner(Some(token), source, text);
        }
    }
    pub(crate) fn preview_banner(&mut self) {
        if self
            .toast
            .as_ref()
            .is_some_and(|n| n.banner.as_ref().is_some_and(|b| !b.preview))
        {
            return;
        }
        self.show_banner(
            None,
            pick("Лунокрай", "Lunokray", "Lunokray"),
            pick(
                "Так выглядит уведомление",
                "Your notifications will appear here",
                "通知将显示在这里",
            ),
        );
    }
    fn show_banner(&mut self, item: Option<u64>, source: &str, text: &str) {
        if !self.visible
            || self.pause_until.is_some()
            || self.visibility.fullscreen
            || self.visibility.presented > 0.
        {
            return;
        }
        let opt = self.cfg.banners;
        let Some(target) = opt.placement(self.banner_area(), self.screen.dpi) else {
            return;
        };
        let theme = self.theme_choice(CONTROL, "notices");
        let (width, height) = (target.w, target.h);
        let mut ui = Ui::new(width, height, theme.color(self.cfg.accent));
        let serial = self.notices.banner_id();
        let preview = item.is_none();
        let token = item.unwrap_or_default();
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
        let body = if preview {
            format!("banner:test:{serial}")
        } else {
            format!("banner:open:{serial}:{token}")
        };
        ui.hit(&body, 0., 0., edge, height, "");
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
            "Закрыть",
        );
        ui.icon(width - 43., 16., 37., 42., "\u{e8bb}", 13., GREY);
        if let Some(tint) = self.cfg.panel_colors.sections[CONTROL] {
            theme.tinted(&mut ui, tint);
        } else {
            theme.decorate(&mut ui, 0., self.cfg.glass, None);
        }
        let accent = ui.accent;
        let Ok(layer) = self.renderer.texture(ui, 0., &mut self.editor) else {
            return;
        };
        let glow = if opt.glow_enabled() {
            self.renderer
                .texture(halo(target, accent), 0., &mut self.editor)
                .ok()
        } else {
            None
        };
        self.hide_peek();
        self.tip.clear();
        let now = Instant::now();
        let until = now + Duration::from_secs(u64::from(opt.duration()));
        let mut banner = Banner::new(now, target, opt, self.cfg.motion, self.cfg.calm);
        banner.glow = glow;
        banner.preview = preview;
        self.toast = Some(Notice {
            layer,
            place: banner.sample(now, until),
            until,
            sticky: true,
            banner: Some(banner),
        });
        self.redraw = true;
    }
    pub fn banner_event(&mut self, e: &Event) -> bool {
        if !e.id.starts_with("banner:") {
            return false;
        }
        let current = self
            .toast
            .as_ref()
            .is_some_and(|n| n.banner.is_some() && n.layer.ui.hits.iter().any(|h| h.id == e.id));
        if current && matches!(e.kind, Kind::Click | Kind::Middle) {
            self.toast = None;
            self.redraw = true;
            if e.kind == Kind::Click
                && let Some(token) = e.id.rsplit(':').next().and_then(|v| v.parse().ok())
            {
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
            let banner = Banner::new(a, target, Options::default(), true, calm);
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
        let still = Banner::new(a, target, Options::default(), false, false);
        assert_eq!(still.sample(a, until), target);
        assert!(!still.moving(a, until));
    }

    #[test]
    fn six_positions_clear_both_edges_at_every_dpi() {
        let start = Instant::now();
        let end = start + Duration::from_secs(3);
        for dpi in [1., 1.25, 1.5, 2., 3.] {
            for area in [
                Rect::new(0., 0., 240., 112.),
                Rect::new(0., 76., 1920., 920.),
                Rect::new(22., 34., 1157., 551.),
            ] {
                for position in Position::ALL {
                    let opt = Options {
                        position,
                        ..Options::default()
                    };
                    let at = opt.placement(area, dpi).unwrap();
                    let rect = at.rect();
                    let edge = if opt.at_top() {
                        rect.y - area.y
                    } else {
                        area.y + area.h - at.bottom
                    };
                    assert!((edge - MARGIN).abs() <= 1.);
                    let x = area.x + MARGIN + (area.w - 2. * MARGIN - at.w) * position.anchor();
                    assert!((at.x - x).abs() <= 1.);
                    let banner = Banner::new(start, at, opt, true, false);
                    for ms in [0, 40, 80, 130, 170, 230, 900, 2890, 2960, 3000] {
                        let p = banner.sample(start + Duration::from_millis(ms), end);
                        assert!(p.x - GLOW >= area.x && p.x + p.w + GLOW <= area.x + area.w);
                        assert!(p.rect().y - GLOW >= area.y && p.bottom + GLOW <= area.y + area.h);
                    }
                }
            }
        }
        let o = Options::default();
        assert!(o.placement(Rect::new(0., 0., 500., 95.), 1.).is_none());
        assert!(o.placement(Rect::new(0., 0., 155., 295.), 1.).is_none());
    }

    #[test]
    fn unknown_position_falls_back_and_duration_is_bounded() {
        let empty: Options = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, Options::default());
        let invalid: Options =
            serde_json::from_str(r#"{"Position":"other","Seconds":0,"Glow":false}"#).unwrap();
        assert_eq!(invalid.position_name(), "bottom-right");
        assert_eq!(invalid.duration(), 5);
        assert!(!invalid.glow_enabled());
        for position in Position::ALL {
            for seconds in DURATIONS {
                let opts = Options {
                    position,
                    glow: false,
                    seconds,
                };
                let json = serde_json::to_value(opts).unwrap();
                assert_eq!(json["Position"], opts.position_name());
                assert_eq!(opts, serde_json::from_value::<Options>(json).unwrap());
            }
        }
    }

    #[test]
    fn halo_uses_premultiplied_outer_pixels_and_leaves_the_card_clear() {
        let target = Options::default()
            .placement(Rect::new(0., 0., 1440., 960.), 1.)
            .unwrap();
        let ui = halo(target, 0xff932dff);
        assert!(ui.hits.is_empty());
        let Draw::Art(_, _, image, _) = &ui.ops[0] else {
            panic!("missing aura");
        };
        let idx = |x: u32| ((image.h / 2 * image.w + x) * 4 + 3) as usize;
        assert_eq!(image.bgra[idx(image.w / 2)], 0);
        assert_eq!(image.bgra[idx(0)], 0);
        assert!(image.bgra[idx(20)] > image.bgra[idx(10)]);
        assert!(
            image
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .all(|px| px[..3].iter().all(|v| *v <= px[3]))
        );
    }

    #[test]
    fn pulse_respects_calm_and_no_motion() {
        let now = Instant::now();
        for motion in [false, true] {
            for calm in [false, true] {
                for glow in [false, true] {
                    let options = Options {
                        glow,
                        ..Options::default()
                    };
                    let at = options
                        .placement(Rect::new(0., 0., 900., 500.), 1.)
                        .unwrap();
                    let banner = Banner::new(now, at, options, motion, calm);
                    let a = banner.intensity(now);
                    let b = banner.intensity(now + Duration::from_millis(1175));
                    assert_eq!(a < b, glow && motion && !calm);
                    assert!(a > 0. && b <= 1.);
                }
            }
        }
    }
}
