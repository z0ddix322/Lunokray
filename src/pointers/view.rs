use super::{
    Design, art,
    design::{PALETTES, SCALES},
    scheme::{self, Status},
};
use crate::{bar::Bar, i18n::pick, ui::*, views};
use std::cell::RefCell;

struct Samples {
    style: Design,
    icons: [Image; 4],
    gallery: Image,
}

thread_local! {
    static SAMPLES: RefCell<Option<Samples>> = const { RefCell::new(None) };
}

fn samples(style: Design, accent: u32) -> ([Image; 4], Image) {
    // At most one set of bitmaps per UI thread. Size and motion don't
    // change the silhouettes in the sample grid.
    let key = Design {
        palette: style.palette,
        accent,
        ..Default::default()
    };
    SAMPLES.with(|slot| {
        let mut sample = slot.borrow_mut();
        let data = sample.take_if(|old| old.style != key);
        let s = sample.get_or_insert_with(|| {
            let icons = if let Some(old) = data.filter(|p| p.style.accent == accent) {
                old.icons
            } else {
                PALETTES.map(|palette| {
                    art::render_styled(art::Kind::Arrow, 126, 0, Design { palette, ..key })
                })
            };
            Samples {
                icons,
                gallery: super::styled_gallery(96, key),
                style: key,
            }
        });
        (s.icons.clone(), s.gallery.clone())
    })
}

pub(crate) fn preview(cfg: &crate::config::Config) -> Image {
    samples(cfg.pointer_style, cfg.color()).1
}

pub(crate) fn draw(bar: &Bar, ui: &mut Ui) {
    views::header(ui, pick("Курсоры", "Pointers", "鼠标指针"), "s:look");
    let cfg = &bar.cfg;
    let design = cfg.pointer_style;
    let (icons, gallery) = samples(design, cfg.color());
    let accent = ui.accent;
    ui.raw_button(
        "ptr:reset",
        242.,
        1.,
        102.,
        34.,
        12.,
        pick(
            "Вернуть оформление с GitHub",
            "Restore the original design",
            "还原默认样式",
        ),
    );
    ui.icon(246., 1., 24., 34., "\u{e72c}", 13., GREY);
    ui.raw_center(
        270.,
        1.,
        72.,
        34.,
        pick("Сбросить", "Reset", "重置"),
        12.5,
        GREY,
        500,
    );
    ui.rect(0., 44., 384., 114., 20., CARD);
    ui.raw_center(
        8.,
        46.,
        368.,
        27.,
        pick(
            "Наведите на образец, чтобы попробовать",
            "Hover over a shape to try it",
            "悬停在图标上预览指针",
        ),
        12.5,
        GREY,
        500,
    );
    ui.image(21., 73., 342., 76., 0., &gallery);
    for i in 0..17 {
        let x = 21. + 38. * (i % 9) as f32 + if i >= 9 { 19. } else { 0. };
        let y = 73. + (i / 9) as f32 * 38.;
        ui.button(&format!("pointer:{i}"), x, y, 38., 38., 12., "");
    }
    let labels = pick(
        ["Лунокрай", "Тёмный", "Акцент", "Бирюза"],
        ["Lunokray", "Dark", "Accent", "Aqua"],
        ["Lunokray", "深色", "强调色", "青绿"],
    );
    for (i, palette) in PALETTES.iter().enumerate() {
        let x = i as f32 * 97.;
        let on = *palette == design.palette;
        ui.rect(x, 166., 93., 79., 17., if on { accent } else { CARD });
        if on {
            ui.rect(x + 1.6, 167.6, 89.8, 75.8, 15.4, 0xff24242d);
            ui.icon(x + 67., 170., 21., 21., "\u{e73e}", 11., accent);
        }
        let side = (0.25 * f32::from(design.scale)).min(49.);
        ui.image(
            x + (93. - side) / 2.,
            192.5 - side / 2.,
            side,
            side,
            0.,
            &icons[i],
        );
        ui.raw_center(
            x + 2.,
            215.,
            89.,
            26.,
            labels[i],
            12.6,
            if on { accent } else { WHITE },
            600,
        );
        ui.raw_button(
            &format!("ptr:palette:{i}"),
            x,
            166.,
            93.,
            79.,
            17.,
            labels[i],
        );
    }
    ui.rect(0., 253., 384., 80., 17., CARD);
    ui.raw_text(
        16.,
        256.,
        350.,
        30.,
        pick("Размер курсора", "Pointer size", "指针大小"),
        13.6,
        WHITE,
        600,
    );
    for (i, value) in SCALES.into_iter().enumerate() {
        let x = 9. + 61. * i as f32;
        let active = value == design.scale;
        ui.rect(
            x,
            288.,
            59.,
            35.,
            11.,
            if active { accent } else { 0x0dffffff },
        );
        ui.raw_button(&format!("ptr:scale:{value}"), x, 288., 59., 35., 11., "");
        ui.raw_center(
            x,
            288.,
            59.,
            35.,
            &format!("{value}%"),
            12.7,
            if active { INK } else { WHITE },
            if active { 650 } else { 500 },
        );
    }
    ui.rect(0., 341., 384., 46., 16., CARD);
    ui.raw_button(
        "ptr:motion",
        0.,
        341.,
        384.,
        46.,
        16.,
        pick(
            "Учитывает настройку плавных переходов",
            "Follows the motion setting",
            "遵循动画设置",
        ),
    );
    ui.icon(10., 341., 29., 46., "\u{e895}", 16., accent);
    ui.raw_text(
        46.,
        341.,
        280.,
        46.,
        pick(
            "Анимация ожидания в Лунокрае",
            "Busy animation in Lunokray",
            "Lunokray中的等待动画",
        ),
        13.4,
        WHITE,
        500,
    );
    ui.rect(
        330.,
        353.,
        38.,
        21.,
        10.5,
        if design.animated { accent } else { 0xff45454d },
    );
    ui.rect(
        if design.animated { 350. } else { 333. },
        356.,
        15.,
        15.,
        7.5,
        if design.animated { INK } else { WHITE },
    );
    ui.rect(0., 395., 384., 149., 18., CARD);
    ui.raw_text(
        16.,
        398.,
        351.,
        30.,
        pick("Где использовать", "Use pointers in", "使用范围"),
        13.6,
        WHITE,
        600,
    );
    let status = if !cfg.custom_pointers || !cfg.system_pointers || bar.safe {
        Status::Off
    } else {
        scheme::status(bar.primary_hwnd)
    };
    let scope =
        usize::from(cfg.custom_pointers) + usize::from(cfg.custom_pointers && cfg.system_pointers);
    let scopes = pick(
        ["Выкл.", "В Лунокрае", "Вся Windows"],
        ["Off", "Lunokray", "All Windows"],
        ["关闭", "仅Lunokray", "整个 Windows"],
    );
    for (i, name) in scopes.into_iter().enumerate() {
        let x = 8. + 123. * i as f32;
        let active = scope == i;
        ui.rect(
            x,
            431.,
            121.,
            35.,
            12.,
            if active { accent } else { 0x0dffffff },
        );
        ui.raw_button(&format!("ptr:scope:{i}"), x, 431., 121., 35., 12., "");
        ui.raw_center(
            x,
            431.,
            121.,
            35.,
            name,
            12.9,
            if active { INK } else { WHITE },
            600,
        );
    }
    if bar.pointer_confirm {
        ui.raw_center(
            6.,
            469.,
            372.,
            26.,
            pick(
                "При выходе прежние указатели вернутся",
                "Quit to restore your previous pointers",
                "退出后将恢复原指针",
            ),
            12.,
            GREY,
            500,
        );
        ui.rect(9., 498., 366., 37., 13., accent);
        ui.raw_button("ptr:confirm", 9., 498., 366., 37., 13., "");
        ui.raw_center(
            9.,
            498.,
            366.,
            37.,
            pick(
                "Включить во всей Windows",
                "Apply across Windows",
                "在整个 Windows 中应用",
            ),
            13.3,
            INK,
            650,
        );
    } else {
        let retry = status.can_retry(&bar.cfg);
        let (one, two) = if retry {
            (
                pick(
                    "Windows оставила прежнюю схему",
                    "Previous Windows pointers retained",
                    "Windows 已保留原指针",
                ),
                pick("Повторить попытку", "Try again", "重试"),
            )
        } else if scope == 2 {
            (
                if status == Status::Pending {
                    pick("Применяем схему…", "Applying pointers…", "正在应用指针…")
                } else if status == Status::Active || bar.safe {
                    pick(
                        "13 системных указателей и 17 в Лунокрае",
                        "13 system pointers and 17 in Lunokray",
                        "13 个系统指针和 17 个Lunokray指针",
                    )
                } else {
                    pick(
                        "Системные указатели приостановлены",
                        "System pointers paused",
                        "系统指针已暂停",
                    )
                },
                pick(
                    "При выходе вернётся прежняя схема",
                    "Quit to restore the previous scheme",
                    "退出后将恢复原方案",
                ),
            )
        } else if scope == 1 {
            (
                pick(
                    "Панель, меню и проигрыватель",
                    "Bar, menus and player",
                    "任务栏、菜单和播放器",
                ),
                pick(
                    "В других программах работают курсоры Windows",
                    "Other apps use Windows pointers",
                    "其他应用使用 Windows 指针",
                ),
            )
        } else {
            (
                pick(
                    "Системная схема Windows",
                    "Default Windows scheme",
                    "Windows 系统方案",
                ),
                pick(
                    "Выберите область, чтобы включить курсоры",
                    "Choose where to use the new pointers",
                    "选择使用指针的范围",
                ),
            )
        };
        ui.raw_center(6., 472., 372., 29., one, 13., WHITE, 550);
        if retry {
            ui.raw_button("ptr:retry", 12., 500., 360., 34., 12., "");
        }
        ui.raw_center(
            5.,
            500.,
            374.,
            31.,
            two,
            12.2,
            if retry { accent } else { GREY },
            500,
        );
    }
}

pub(crate) fn event(bar: &mut Bar, e: &Event) -> bool {
    let Some(action) = e.id.strip_prefix("ptr:") else {
        return false;
    };
    if e.kind != Kind::Click {
        return true;
    }
    let confirming = std::mem::take(&mut bar.pointer_confirm);
    match action {
        "confirm" if confirming => {
            bar.cfg.custom_pointers = true;
            bar.cfg.system_pointers = true;
        }
        "scope:0" | "scope:1" => {
            bar.cfg.custom_pointers = action == "scope:1";
            bar.cfg.system_pointers = false;
        }
        "scope:2" => {
            bar.pointer_confirm = !(bar.cfg.custom_pointers && bar.cfg.system_pointers);
            bar.dirty(crate::layout::CONTROL);
            return true;
        }
        "retry" => {
            bar.retry_pointers();
            return true;
        }
        "reset" => bar.cfg.pointer_style = Design::default(),
        "motion" => bar.cfg.pointer_style.animated ^= true,
        s if s.starts_with("palette:") => {
            let Some(&v) = s[8..].parse::<usize>().ok().and_then(|i| PALETTES.get(i)) else {
                return true;
            };
            bar.cfg.pointer_style.palette = v;
        }
        s if s.starts_with("scale:") => {
            let Some(v) = s[6..].parse::<u16>().ok().filter(|v| SCALES.contains(v)) else {
                return true;
            };
            bar.cfg.pointer_style.scale = v;
        }
        _ => return true,
    }
    bar.settings_changed();
    true
}
