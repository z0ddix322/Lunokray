//! A short status strip. Keep the four hit regions stable as charge and
//! connectivity change, including while a display is being reconnected.
use crate::{
    devices::State,
    i18n::{pick, tr},
    sound::Sound,
    system::Status,
    ui::*,
};
pub(crate) const WIDTH: f32 = 170.;
const LIGHT: u32 = 0xfffaf9ff;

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
    if d.battery == Some(false)
        && d.headset.is_some()
        && let Some(n) = d.headset_charge.filter(|n| *n <= 100)
    {
        return (Some(n), "Заряд наушников");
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
    ui.raw_button("s:power", 101., 5., 62., 34., 15., &tip);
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
    ui.rect(107., 15., 24., 14., 4.7, 0x68ffffff);
    ui.rect(132., 19.5, 2., 5., 1., 0xaaffffff);
    if level.is_some() {
        if v > 0 {
            ui.rect(108., 16., (22. * v as f32 / 100.).max(2.), 12., 3.7, ink)
        }
        if d.charging == Some(true) {
            ui.icon(
                109.,
                14.,
                19.,
                16.,
                "\u{e945}",
                11.,
                if v >= 63 { INK } else { LIGHT },
            );
        }
    } else {
        ui.rect(108.5, 16.5, 21., 11., 3.4, 0xff14131b);
        if d.ac == Some(true) || d.battery == Some(false) {
            ui.icon(109., 14., 19., 16., "\u{e945}", 11., LIGHT);
        }
    }
    ui.raw_center(
        134.,
        0.,
        29.,
        44.,
        &text,
        if v == 100 { 12.4 } else { 13.4 },
        LIGHT,
        600,
    );
}
pub(crate) fn strip(
    ui: &mut Ui,
    s: &Sound,
    info: &Status,
    d: &State,
    preview: bool,
    unread: usize,
) {
    let wifi = d.wifi.unwrap_or(info.wifi);
    let (network, _) = crate::quick::network(d, info);
    let tip = format!("{}  ·  {}", tr("Быстрые настройки"), network);
    ui.raw_button("s:controls", 6., 5., 32., 34., 15., &tip);
    ui.icon(
        6.,
        0.,
        32.,
        44.,
        if wifi {
            "\u{e701}"
        } else {
            crate::views::net(info)
        },
        17.5,
        LIGHT,
    );
    if unread > 0 {
        ui.rect(30., 9., 5., 5., 2.5, ui.accent);
    }
    let hint = crate::views::volume_label(s);
    ui.button("s:speaker", 38., 5., 32., 34., 15., &hint);
    ui.icon(
        38.,
        0.,
        32.,
        44.,
        if preview {
            "\u{e995}"
        } else {
            crate::views::speaker(s)
        },
        17.5,
        LIGHT,
    );
    let mut device = tr("Устройства воспроизведения").to_owned();
    if let Some(name) = &d.headset {
        device.push_str("  ·  ");
        device.push_str(name);
        if let Some(level) = d.headset_charge.filter(|n| *n <= 100) {
            device.push_str(&format!("  {level}%"));
        }
    }
    ui.raw_button("s:audio", 70., 5., 31., 34., 15., &device);
    ui.icon(70., 0., 31., 44., "\u{e7f6}", 17.3, LIGHT);
    energy(ui, d);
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
    fn charge_is_real_or_absent_and_laptop_has_priority() {
        let mut d = State::default();
        assert_eq!(source(&d).0, None);
        d.battery = Some(false);
        d.ac = Some(true);
        assert_eq!(source(&d), (None, "От электросети"));
        d.headset = Some("Studio".into());
        d.headset_charge = Some(27);
        assert_eq!(source(&d), (Some(27), "Заряд наушников"));
        d.battery = Some(true);
        d.charge = Some(100);
        assert_eq!(source(&d).0, Some(100));
        d.charge = Some(255);
        assert_eq!(source(&d).0, None);
        d.charge = Some(0);
        assert_eq!(source(&d).0, Some(0));
    }
    #[test]
    fn no_reflow_or_hit_overlap_when_devices_change() {
        let mut d = State::default();
        for n in [None, Some(0), Some(9), Some(84), Some(100)] {
            d.charge = n;
            let mut ui = Ui::new(WIDTH, 44., 0xff7799ff);
            strip(&mut ui, &Sound::offline(), &Status::default(), &d, true, 3);
            assert_eq!(
                ui.hits.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(),
                ["s:controls", "s:speaker", "s:audio", "s:power"]
            );
            assert!(
                ui.hits
                    .windows(2)
                    .all(|p| p[0].rect.x + p[0].rect.w <= p[1].rect.x)
            );
            assert!(ui.hits.iter().all(|h| h.rect.x + h.rect.w <= WIDTH));
        }
    }
}
