//! Placement and animation settings are independent of Windows access.
//! The six miniatures are the hit targets themselves, not a static poster.
use super::{Bar, Config, header, pick};
use crate::{
    banner::{DURATIONS, Options, Position},
    ui::*,
};

const LINK: &str = "notice:appearance";
fn label() -> &'static str {
    pick("Положение и свечение", "Position and glow", "位置和光晕")
}

fn toggle(ui: &mut Ui, y: f32, on: bool) {
    ui.rect(
        335.,
        y,
        38.,
        20.,
        10.,
        if on { ui.accent } else { 0xff474857 },
    );
    ui.rect(
        if on { 354. } else { 338. },
        y + 3.,
        14.,
        14.,
        7.,
        if on { INK } else { WHITE },
    );
}

pub(super) fn shortcut(ui: &mut Ui) {
    ui.raw_button(LINK, 267., 0., 34., 35., 12., label());
    ui.icon(267., 0., 34., 35., "\u{e7f4}", 16., WHITE);
}

pub(super) fn access(ui: &mut Ui, cfg: &Config) {
    ui.rect(0., 44., 390., 72., 17., CARD);
    ui.button(
        "notice:banners",
        0.,
        44.,
        390.,
        37.,
        14.,
        "Показывать всплывающие баннеры «Лунокрая»",
    );
    ui.text(15., 44., 301., 37., "Баннеры «Лунокрая»", 15., WHITE, 600);
    toggle(ui, 53., cfg.notice_banners);
    ui.line(16., 81., 374., 81., 1., 0x14ffffff);
    ui.raw_button(LINK, 0., 82., 390., 34., 14., label());
    ui.raw_text(15., 82., 188., 34., label(), 13.6, WHITE, 500);
    ui.raw_center(
        201.,
        82.,
        150.,
        34.,
        cfg.banners.position.label(),
        12.5,
        ui.accent,
        500,
    );
    ui.icon(350., 82., 31., 34., "\u{e76c}", 11.5, GREY);
}

fn screen(ui: &mut Ui, cfg: &Config) {
    ui.rect(0., 44., 390., 239., 19., CARD);
    ui.raw_text(
        16.,
        51.,
        180.,
        33.,
        pick("Где показывать", "Placement", "显示位置"),
        15.,
        WHITE,
        600,
    );
    ui.raw_center(
        196.,
        51.,
        184.,
        33.,
        cfg.banners.position.label(),
        13.2,
        ui.accent,
        600,
    );
    ui.image(
        13.,
        89.,
        364.,
        181.,
        13.,
        crate::style::poster(usize::from(cfg.wallpaper_palette)),
    );
    ui.rect(13., 89., 364., 181., 13., 0x49060614);
    for (i, position) in Position::ALL.into_iter().enumerate() {
        let x = 25. + (i % 3) as f32 * 115.;
        let y = if i < 3 { 101. } else { 207. };
        let id = format!("notice:placement:{}", position.name());
        let selected = cfg.banners.position == position;
        let over = ui.raw_hit(&id, x - 2.5, y - 6., 115., 50., position.label());
        if selected && cfg.banners.glow_enabled() {
            for (grow, alpha) in [(7., 0x20_u32), (4., 0x32), (2., 0x48)] {
                ui.rect(
                    x - grow,
                    y - grow,
                    110. + 2. * grow,
                    38. + 2. * grow,
                    12. + grow,
                    (ui.accent & 0x00ff_ffff) | (alpha << 24),
                );
            }
        }
        let edge = if selected {
            ui.accent
        } else if over {
            0xddff_ffff
        } else {
            0x4aff_ffff
        };
        let ink = if selected { INK } else { WHITE };
        let fill = if selected {
            ui.accent
        } else if over {
            0xe42d_3246
        } else {
            0xcc0b_0d18
        };
        ui.rect(x, y, 110., 38., 12., edge);
        ui.rect(x + 1., y + 1., 108., 36., 11., fill);
        ui.rect(
            x + 9.,
            y + 9.,
            20.,
            20.,
            10.,
            if selected { INK } else { 0x40ff_ffff },
        );
        ui.icon(
            x + 9.,
            y + 9.,
            20.,
            20.,
            if selected { "\u{e73e}" } else { "\u{ea8f}" },
            10.5,
            if selected { ui.accent } else { WHITE },
        );
        ui.rect(x + 37., y + 12., 49., 4., 2., ink);
        ui.rect(
            x + 37.,
            y + 22.,
            62.,
            3.,
            1.5,
            (ink & 0x00ff_ffff) | 0x9100_0000,
        );
    }
    for (x, w) in [(111., 73.), (187., 36.), (226., 32.), (261., 18.)] {
        ui.rect(x, 254., w, 9., 4.5, 0xc4070710);
    }
    for i in 0..7 {
        let x = 118. + i as f32 * 9.;
        ui.rect(
            x,
            256.,
            5.,
            5.,
            1.6,
            if i % 2 == 0 { ui.accent } else { WHITE },
        );
    }
    ui.rect(191., 256., 5., 5., 2.5, ui.accent);
    ui.rect(199., 257.5, 18., 2., 1., GREY);
    for i in 0..3 {
        ui.rect(232. + i as f32 * 8., 256.5, 4., 4., 2., WHITE);
    }
    ui.rect(265., 257.5, 10., 2., 1., WHITE);
}

fn duration(ui: &mut Ui, opt: Options) {
    ui.rect(0., 368., 390., 66., 17., CARD);
    ui.raw_text(
        16.,
        368.,
        170.,
        66.,
        pick("Время показа", "Duration", "显示时长"),
        15.,
        WHITE,
        600,
    );
    ui.rect(186., 379., 190., 44., 14., 0x37000000);
    for (i, seconds) in DURATIONS.into_iter().enumerate() {
        let id = format!("notice:seconds:{seconds}");
        let x = 190. + i as f32 * 62.;
        let active = seconds == opt.duration();
        if active {
            ui.rect(x, 383., 58., 36., 11., ui.accent);
        }
        let label = format!("{seconds} {}", pick("с", "s", "秒"));
        ui.raw_button(&id, x, 383., 58., 36., 11., &label);
        ui.raw_center(
            x,
            383.,
            58.,
            36.,
            &label,
            14.,
            if active { INK } else { WHITE },
            600,
        );
    }
}

pub(super) fn draw(ui: &mut Ui, cfg: &Config) {
    header(
        ui,
        pick("Баннеры уведомлений", "Notification banners", "通知横幅"),
        "notice:sources",
    );
    screen(ui, cfg);
    ui.rect(0., 292., 390., 68., 17., CARD);
    let name = pick("Мягкое свечение", "Soft glow", "柔和光晕");
    ui.raw_button("notice:glow", 0., 292., 390., 68., 17., name);
    ui.raw_text(16., 298., 308., 26., name, 15., WHITE, 600);
    let desc = if cfg.motion && !cfg.calm {
        pick(
            "Пульсация в цвете акцента",
            "A gentle pulse in your accent color",
            "使用强调色轻缓脉动",
        )
    } else {
        pick(
            "Без пульсации в этом режиме анимации",
            "Static with the current motion setting",
            "当前动效设置下保持静态",
        )
    };
    ui.raw_text(16., 324., 308., 27., desc, 12.7, GREY, 400);
    toggle(ui, 316., cfg.banners.glow_enabled());
    duration(ui, cfg.banners);
    let test = pick("Показать пример", "Show a sample", "显示示例");
    ui.rect(0., 446., 327., 56., 18., ui.accent);
    ui.raw_button("notice:preview", 0., 446., 327., 56., 18., test);
    ui.raw_center(0., 446., 327., 56., test, 15., INK, 600);
    ui.rect(335., 446., 55., 56., 18., CARD);
    ui.button("notice:reset", 335., 446., 55., 56., 18., "Сбросить");
    ui.icon(335., 446., 55., 56., "\u{e72c}", 17., WHITE);
}

fn change(opt: &mut Options, id: &str) -> bool {
    if id == "notice:glow" {
        opt.glow = !opt.glow;
    } else if id == "notice:reset" {
        *opt = Options::default();
    } else if let Some(key) = id.strip_prefix("notice:placement:")
        && let Some(p) = Position::ALL.into_iter().find(|p| p.name() == key)
    {
        opt.position = p;
    } else if let Some(key) = id.strip_prefix("notice:seconds:")
        && let Ok(seconds) = key.parse()
        && DURATIONS.contains(&seconds)
    {
        opt.seconds = seconds;
    } else {
        return false;
    }
    true
}

pub(super) fn event(bar: &mut Bar, id: &str) -> bool {
    if id == "notice:preview" {
        bar.preview_banner();
        return true;
    }
    if id == "notice:sources" {
        bar.notices.appearance = false;
    } else {
        let before = bar.cfg.banners;
        if !change(&mut bar.cfg.banners, id) {
            return false;
        }
        if before != bar.cfg.banners {
            bar.settings_changed();
        }
    }
    if bar
        .toast
        .as_ref()
        .is_some_and(|n| n.banner.as_ref().is_some_and(|b| b.preview))
    {
        bar.toast = None;
    }
    bar.dirty(super::CONTROL);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooser_uses_real_buttons_and_never_touches_listener_permissions() {
        let mut cfg = Config::default();
        let mut ui = Ui::new(390., 513., cfg.color());
        draw(&mut ui, &cfg);
        let mut selected = Vec::new();
        for hit in &ui.hits {
            let r = hit.rect;
            assert!(r.x >= 0. && r.x + r.w <= ui.width, "{}", hit.id);
            assert!(r.y >= 0. && r.y + r.h <= ui.height, "{}", hit.id);
            assert_eq!(
                ui.hits
                    .iter()
                    .filter(|h| { h.rect.contains(r.x + 0.5 * r.w, r.y + 0.5 * r.h) })
                    .count(),
                1,
                "{}",
                hit.id,
            );
            if let Some(position) = hit.id.strip_prefix("notice:placement:") {
                assert!(change(&mut cfg.banners, &hit.id));
                assert_eq!(cfg.banners.position_name(), position);
                selected.push(cfg.banners.position);
            }
        }
        assert_eq!(selected, Position::ALL);
        assert!(change(&mut cfg.banners, "notice:glow"));
        assert!(!cfg.banners.glow_enabled());
        for seconds in DURATIONS {
            assert!(change(
                &mut cfg.banners,
                &format!("notice:seconds:{seconds}")
            ));
            assert_eq!(cfg.banners.duration(), seconds);
        }
        assert!(!change(&mut cfg.banners, "notice:seconds:0"));
        assert!(!change(&mut cfg.banners, "notice:placement:right"));
        assert!(!change(&mut cfg.banners, "notice:exclusive"));
        assert!(change(&mut cfg.banners, "notice:reset"));
        assert_eq!(cfg.banners, Options::default());
        assert!(!cfg.windows_notices && !cfg.exclusive_banners);
    }

    #[test]
    fn appearance_is_reachable_even_with_banners_switched_off() {
        let cfg: Config = serde_json::from_str(r#"{"NoticeBanners":false}"#).unwrap();
        let mut ui = Ui::new(390., 513., cfg.color());
        access(&mut ui, &cfg);
        assert!(ui.hits.iter().any(|h| h.id == LINK));
        assert!(ui.hits.iter().any(|h| h.id == "notice:banners"));
        let mut ui = Ui::new(390., 513., cfg.color());
        draw(&mut ui, &cfg);
        assert!(ui.hits.iter().any(|h| h.id == "notice:preview"));
        assert!(ui.hits.iter().all(|h| h.id != "notice:enable"));
    }
}
