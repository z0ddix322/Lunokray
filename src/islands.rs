//! Each system button owns one cell. The layout may join cells or move them
//! independently without changing the icon centre or the pointer hit area.
use crate::{
    devices::State,
    i18n::{pick, tr},
    layout::{ALERTS, CONTROL, LANG, POWER, SOUND, TODAY, TRAY},
    sound::Sound,
    system::Status,
    ui::*,
};
const LIGHT: u32 = 0xfffaf9ff;

fn button(ui: &mut Ui, id: &str, tip: &str) {
    let w = ui.width.min(34.);
    let x = (ui.width - w) * 0.5;
    if id == "s:power" && ui.width >= 60. {
        let hot = ui.raw_hit(id, 1., 5., ui.width - 2., 34., tip);
        // The highlight spans the battery and the percentage together. Its
        // outer margin is still available for the layout's drag gesture.
        if hot || ui.pressed == id {
            let ink = if ui.pressed == id {
                0x2dffffff
            } else {
                0x18ffffff
            };
            ui.ops.push(Draw::Highlight(
                Rect::new(1., 5., ui.width - 2., 34.),
                17.,
                ink,
            ));
        }
    } else {
        ui.raw_button(id, x, 5., w, 34., 17., tip);
    }
}

fn glyph(ui: &mut Ui, icon: &str, size: f32) {
    ui.icon(0., 0., ui.width, 44., icon, size, LIGHT);
}

fn source(d: &State) -> (Option<u8>, &'static str) {
    if let Some(level) = d.charge.filter(|n| *n <= 100 && d.battery != Some(false)) {
        return (
            Some(level),
            if d.charging == Some(true) {
                "Идёт зарядка"
            } else if d.ac == Some(true) {
                "От электросети"
            } else {
                "От аккумулятора"
            },
        );
    }
    (
        None,
        if d.ac == Some(true) || d.battery == Some(false) {
            "От электросети"
        } else {
            "Нет данных о заряде"
        },
    )
}
fn energy(ui: &mut Ui, d: &State) {
    let (level, desc) = source(d);
    let status = tr(desc);
    let tip = level.map_or_else(|| status.to_owned(), |p| format!("{status}  ·  {p}%"));
    let show_level = ui.width >= 60.;
    let x = ui.width * 0.5 - if show_level { 33. } else { 19.5 };
    button(ui, "s:power", &tip);
    let v = level.unwrap_or_default();
    let ink = if level.is_some() && v <= 15 && d.charging != Some(true) {
        0xffff797e
    } else {
        LIGHT
    };
    let text = match level {
        Some(p) => p.to_string(),
        None if d.ac == Some(true) || d.battery == Some(false) => pick("AC", "AC", "交流").into(),
        None => "—".into(),
    };
    // Two rounded rectangles give an outline with a consistent width at
    // fractional DPI, independent of the installed symbol font.
    ui.rect(x + 6., 15., 24., 14., 4.7, 0x68ffffff);
    ui.rect(x + 31., 19.5, 2., 5., 1., 0xaaffffff);
    if level.is_some() {
        if v > 0 {
            ui.rect(x + 7., 16., (22. * v as f32 / 100.).max(2.), 12., 3.7, ink)
        }
        if d.charging == Some(true) {
            ui.icon(
                x + 8.,
                14.,
                19.,
                16.,
                "\u{e945}",
                11.,
                if v >= 63 { INK } else { LIGHT },
            );
        }
    } else {
        ui.rect(x + 7.5, 16.5, 21., 11., 3.4, 0xff14131b);
        if d.ac == Some(true) || d.battery == Some(false) {
            ui.icon(x + 8., 14., 19., 16., "\u{e945}", 11., LIGHT);
        }
    }
    if show_level {
        ui.raw_center(
            x + 33.,
            0.,
            29.,
            44.,
            &text,
            if v == 100 { 12.4 } else { 13.4 },
            LIGHT,
            600,
        );
    }
}

fn network(ui: &mut Ui, info: &Status, d: &State, unread: usize) {
    let wifi = d.wifi.unwrap_or(info.wifi);
    let (name, _) = crate::quick::network(d, info);
    let name = if wifi { name.as_str() } else { tr(&name) };
    button(
        ui,
        "s:controls",
        &format!("{}  ·  {name}", tr("Быстрые настройки")),
    );
    // A fresh device sample can supersede an older Wi-Fi status snapshot.
    let network = Status {
        wifi,
        connected: info.connected,
        ..Default::default()
    };
    glyph(ui, crate::views::net(&network), 17.5);
    if unread > 0 {
        ui.rect(ui.width * 0.5 + 7., 8., 5., 5., 2.5, ui.accent);
    }
}

fn audio(ui: &mut Ui, sound: &Sound, d: &State, preview: bool) {
    let mut hint = if preview {
        tr("Вывод звука").to_owned()
    } else {
        crate::views::volume_label(sound)
    };
    if let Some(name) = d
        .headset
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        hint.push_str("  ·  ");
        hint.push_str(name);
        if let Some(level) = d.headset_charge.filter(|n| *n <= 100) {
            hint.push_str(&format!("  {level}%"));
        }
    }
    button(ui, "s:speaker", &hint);
    glyph(
        ui,
        if preview {
            "\u{e995}"
        } else {
            crate::views::speaker(sound)
        },
        17.5,
    );
}

fn language(ui: &mut Ui, lang: &str) {
    let label = if lang.is_empty() { "—" } else { lang };
    let tip = pick(
        "Щёлкните для смены раскладки · Перетащите для перемещения",
        "Click to switch keyboard layout · Drag to move",
        "单击切换键盘布局 · 拖动可移动",
    );
    button(ui, "s:lang", &format!("{label}  ·  {tip}"));
    let size = if label.chars().count() > 2 { 11.6 } else { 13. };
    ui.raw_center(0., 0., ui.width, 44., label, size, LIGHT, 600);
}

fn alerts(ui: &mut Ui, unread: usize) {
    let label = tr("Уведомления");
    if unread == 0 {
        button(ui, "s:notices", label);
        glyph(ui, "\u{ea8f}", 17.);
        return;
    }
    button(ui, "s:notices", &format!("{label}  ·  {unread}"));
    let center = ui.width * 0.5;
    let (count, w) = if unread > 9 {
        ("9+".to_owned(), 16.)
    } else {
        (unread.to_string(), 14.)
    };
    ui.icon(center - 16., 0., 28., 44., "\u{ea8f}", 17., LIGHT);
    let x = center + 1.;
    ui.rect(x, 6., w, 14., 7., ui.accent);
    ui.raw_center(x, 6., w, 14., &count, 9.2, INK, 700);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn chip(
    ui: &mut Ui,
    index: usize,
    lang: &str,
    s: &Sound,
    info: &Status,
    d: &State,
    preview: bool,
    unread: usize,
) {
    if ui.width < 1. {
        return;
    }
    match index {
        CONTROL => network(ui, info, d, unread),
        SOUND => audio(ui, s, d, preview),
        LANG => language(ui, lang),
        POWER => energy(ui, d),
        TRAY => {
            button(ui, "s:tray", tr("Значки в трее"));
            glyph(ui, "\u{e70e}", 14.);
        }
        TODAY => {
            button(ui, "s:hub", tr("Сегодня и быстрый доступ"));
            glyph(ui, "\u{e787}", 17.);
        }
        ALERTS => alerts(ui, unread),
        _ => {}
    }
}
pub(crate) fn shortcuts(ui: &mut Ui, lang: &str, unread: usize, quiet: bool) {
    ui.rect(0., 433., 334., 42., 18., CARD);
    for (i, (id, g, label)) in [
        ("s:tray", "\u{e70e}", "Значки в трее"),
        ("s:lang", lang, "Сменить раскладку"),
        ("s:spaces", "\u{e8a9}", "Рабочие наборы"),
        ("s:hub", "\u{e787}", "Сегодня и быстрый доступ"),
        (
            "s:notices",
            if quiet { "\u{e7ed}" } else { "\u{ea8f}" },
            "Уведомления",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 4. + i as f32 * 65.;
        ui.button(id, x, 436., 65., 36., 14., label);
        if i == 1 {
            ui.raw_center(x, 436., 65., 36., g, 13., LIGHT, 600);
        } else {
            ui.icon(
                x,
                436.,
                65.,
                36.,
                g,
                16.,
                if i == 2 || (i == 4 && quiet) {
                    ui.accent
                } else {
                    LIGHT
                },
            );
        }
        if i == 4 && unread > 0 {
            ui.rect(x + 40., 440., 6., 6., 3., ui.accent);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_charge_never_uses_a_headset_battery() {
        let mut d = State::default();
        assert_eq!(source(&d).0, None);
        d.battery = Some(false);
        d.ac = Some(true);
        assert_eq!(source(&d), (None, "От электросети"));
        d.headset = Some("Studio".into());
        d.headset_charge = Some(27);
        assert_eq!(source(&d), (None, "От электросети"));
        d.battery = Some(true);
        d.charge = Some(100);
        assert_eq!(source(&d).0, Some(100));
        d.charge = Some(255);
        assert_eq!(source(&d).0, None);
        d.charge = Some(0);
        assert_eq!(source(&d).0, Some(0));
    }
    #[test]
    fn independent_buttons_keep_one_centered_target_at_every_width() {
        let sound = Sound::offline();
        let info = Status::default();
        let mut d = State {
            portable: true,
            ac: Some(true),
            headset: Some("Studio".into()),
            headset_charge: Some(65),
            ..Default::default()
        };
        for (index, id) in [
            (CONTROL, "s:controls"),
            (SOUND, "s:speaker"),
            (LANG, "s:lang"),
            (POWER, "s:power"),
            (TRAY, "s:tray"),
            (TODAY, "s:hub"),
            (ALERTS, "s:notices"),
        ] {
            for width in [34., 36., 40.5, 44., 72.] {
                for n in [None, Some(0), Some(9), Some(84), Some(100)] {
                    d.charge = n;
                    d.charging = n.map(|v| v == 84);
                    let mut ui = Ui::new(width, 44., 0xff7799ff);
                    ui.hover = id.into();
                    chip(&mut ui, index, "FIL", &sound, &info, &d, true, 13);
                    assert_eq!(ui.hits.len(), 1);
                    let hit = &ui.hits[0];
                    assert_eq!(hit.id, id);
                    assert!(!hit.tip.is_empty());
                    let span = if id == "s:power" && width >= 60. {
                        width - 2.
                    } else {
                        34.
                    };
                    assert_eq!(hit.rect, Rect::new((width - span) / 2., 5., span, 34.));
                    if index == SOUND {
                        assert!(hit.tip.contains("Studio  65%"));
                    }
                    for op in &ui.ops {
                        if let Draw::Box(r, ..) | Draw::Text(r, ..) | Draw::Highlight(r, ..) = op {
                            assert!(
                                r.x >= 0. && r.y >= 0. && r.x + r.w <= width && r.y + r.h <= 44.
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn compact_badge_keeps_exact_count_in_tip_and_language_remains_legible() {
        for (unread, expected) in [(0, None), (1, Some("1")), (9, Some("9")), (142, Some("9+"))] {
            let mut ui = Ui::new(34., 44., 0xff7799ff);
            alerts(&mut ui, unread);
            let badge = ui.ops.iter().find_map(|op| match op {
                Draw::Text(_, text, _, _, _, _, false) => Some(text.as_str()),
                _ => None,
            });
            assert_eq!(badge, expected);
            if unread > 0 {
                assert!(ui.hits[0].tip.ends_with(&unread.to_string()));
            }
        }
        for (code, expected) in [("EN", "EN"), ("RU", "RU"), ("FIL", "FIL"), ("", "—")] {
            let mut ui = Ui::new(34., 44., 0xff7799ff);
            language(&mut ui, code);
            assert!(ui.hits[0].tip.starts_with(expected));
            assert!(
                ui.ops
                    .iter()
                    .any(|op| matches!(op, Draw::Text(_, text, ..) if text == expected))
            );
        }
    }

    #[test]
    fn fresh_ethernet_and_offline_status_override_stale_wireless_data() {
        let mut state = State {
            wifi: Some(false),
            ..Default::default()
        };
        let mut status = Status {
            wifi: true,
            connected: true,
            ..Default::default()
        };
        for (connected, wifi, icon) in [
            (true, false, "\u{e839}"),
            (false, false, "\u{e774}"),
            (true, true, "\u{e701}"),
        ] {
            state.wifi = Some(wifi);
            status.connected = connected;
            let mut ui = Ui::new(38., 44., 0xff7799ff);
            network(&mut ui, &status, &state, 0);
            assert!(
                ui.ops
                    .iter()
                    .any(|op| matches!(op, Draw::Text(_, text, ..) if text == icon))
            );
        }
    }
}
