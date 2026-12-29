//! User interface preferences. The layout fits the same small desktop as Look.
use crate::{
    bar::Bar,
    i18n::{Language, tr},
    ui::*,
    views::header,
};
use std::sync::OnceLock;

fn toggle(ui: &mut Ui, y: f32, id: &str, glyph: &str, title: &str, tip: &str, on: bool) {
    ui.button(id, 3., y, 378., 45., 14., tip);
    ui.icon(
        11.,
        y,
        26.,
        45.,
        glyph,
        16.,
        if on { ui.accent } else { GREY },
    );
    ui.text(46., y, 274., 45., title, 13.7, WHITE, 500);
    ui.rect(
        330.,
        y + 12.,
        38.,
        21.,
        10.5,
        if on { ui.accent } else { 0xff45454d },
    );
    ui.rect(
        if on { 350. } else { 333. },
        y + 15.,
        15.,
        15.,
        7.5,
        if on { INK } else { WHITE },
    );
}
pub(crate) fn draw(bar: &Bar, ui: &mut Ui) {
    header(ui, "Язык и интерфейс", "s:look");
    ui.rect(0., 44., 384., 128., 20., CARD);
    ui.text(16., 48., 192., 29., "Язык интерфейса", 13.4, WHITE, 600);
    ui.raw_center(
        274.,
        48.,
        100.,
        29.,
        crate::i18n::language().label(),
        12.,
        ui.accent,
        600,
    );
    for (i, option) in Language::ALL.into_iter().enumerate() {
        let x = 9. + 185. * (i % 2) as f32;
        let y = 80. + 41. * (i / 2) as f32;
        let id = format!("personal:lang:{}", option.tag());
        let chosen = bar.cfg.language == option;
        ui.rect(
            x,
            y,
            181.,
            37.,
            13.,
            if chosen { ui.accent } else { 0x0dffffff },
        );
        ui.raw_button(&id, x, y, 181., 37., 13., option.label());
        ui.raw_center(
            x,
            y,
            181.,
            37.,
            option.label(),
            13.2,
            if chosen { INK } else { WHITE },
            if chosen { 650 } else { 500 },
        );
    }
    ui.rect(0., 180., 384., 90., 19., CARD);
    toggle(
        ui,
        180.,
        "personal:islands",
        "\u{e737}",
        "Компактные островки",
        "Сеть, громкость, наушники и заряд",
        bar.cfg.islands,
    );
    toggle(
        ui,
        225.,
        "personal:menu",
        "\u{e8a4}",
        "Меню рабочего стола",
        "Shift + ПКМ открывает меню Windows",
        bar.cfg.desktop_menu,
    );
    ui.rect(0., 278., 384., 161., 19., CARD);
    toggle(
        ui,
        278.,
        "personal:pointer",
        "\u{e7c9}",
        "Курсоры Лунокрая",
        "Наводите указатель на образцы",
        bar.cfg.custom_pointers,
    );
    static PREVIEW: OnceLock<Image> = OnceLock::new();
    let preview = PREVIEW.get_or_init(|| crate::pointers::gallery(96));
    ui.image(21., 320., 342., 76., 0., preview);
    for i in 0..17 {
        let x = 21. + 38. * (i % 9) as f32 + if i >= 9 { 19. } else { 0. };
        let y = 320. + (i / 9) as f32 * 38.;
        ui.button(&format!("pointer:{i}"), x, y, 38., 38., 12., "");
    }
    let status = if bar.safe || !bar.cfg.system_pointers {
        crate::pointers::scheme::Status::Off
    } else {
        crate::pointers::scheme::status(bar.primary_hwnd)
    };
    let caption = if matches!(
        status,
        crate::pointers::scheme::Status::Failed | crate::pointers::scheme::Status::Suspended
    ) {
        "Курсоры Windows не изменены"
    } else if bar.pointer_confirm {
        "Включить во всей Windows?"
    } else {
        "Курсоры во всей Windows"
    };
    ui.button(
        "personal:system",
        3.,
        397.,
        378.,
        39.,
        13.,
        "При выходе вернутся прежние указатели",
    );
    ui.icon(11., 397., 26., 39., "\u{e737}", 15., GREY);
    ui.text(
        46.,
        397.,
        276.,
        39.,
        caption,
        13.2,
        if bar.pointer_confirm {
            ui.accent
        } else {
            WHITE
        },
        500,
    );
    let system = bar.cfg.custom_pointers && bar.cfg.system_pointers;
    ui.rect(
        330.,
        406.,
        38.,
        21.,
        10.5,
        if system { ui.accent } else { 0xff45454d },
    );
    ui.rect(
        if system { 350. } else { 333. },
        409.,
        15.,
        15.,
        7.5,
        if system { INK } else { WHITE },
    );
    ui.rect(0., 447., 384., 53., 18., CARD);
    ui.button(
        "s:spaces",
        0.,
        447.,
        384.,
        53.,
        18.,
        "Приложения и расположение окон",
    );
    ui.icon(10., 447., 28., 53., "\u{e8a9}", 17., ui.accent);
    ui.text(46., 448., 191., 51., "Рабочие наборы", 14., WHITE, 600);
    ui.raw_center(227., 448., 124., 51., "Win + Alt + 1–9", 12.4, GREY, 500);
    ui.icon(350., 447., 26., 53., "\u{e76c}", 13., WHITE);
}
impl Bar {
    pub(crate) fn apply_personal(&mut self) {
        if self.safe {
            return;
        }
        let active = self.pause_until.is_none();
        crate::pointers::configure(self.cfg.custom_pointers && active);
        let _ = crate::pointers::scheme::request(
            self.primary_hwnd,
            active && self.guard.is_some() && self.cfg.system_pointers && self.cfg.custom_pointers,
        );
        if active && self.cfg.desktop_menu {
            if self.desktop_menu.is_none() {
                self.desktop_menu = crate::desktop_menu::DesktopMenu::start(self.primary_hwnd);
                if self.desktop_menu.is_none() {
                    self.cfg.desktop_menu = false;
                    self.toast(tr("Сейчас доступно меню Windows"));
                }
            }
        } else {
            self.desktop_menu.take();
        }
    }
    pub(crate) fn personal_event(&mut self, e: &Event) -> bool {
        if e.kind != Kind::Click {
            return false;
        }
        let pointer_change = matches!(e.id.as_str(), "personal:pointer" | "personal:system");
        if e.id != "personal:system" {
            self.pointer_confirm = false;
        }
        match e.id.as_str() {
            "personal:system" => {
                if !self.cfg.system_pointers && !self.pointer_confirm {
                    self.pointer_confirm = true;
                    self.dirty(crate::layout::CONTROL);
                    return true;
                }
                self.pointer_confirm = false;
                self.cfg.system_pointers = !self.cfg.system_pointers;
                if self.cfg.system_pointers {
                    self.cfg.custom_pointers = true;
                }
            }
            "personal:islands" => self.cfg.islands = !self.cfg.islands,
            "personal:menu" => {
                self.cfg.desktop_menu = !self.cfg.desktop_menu;
                self.apply_personal();
            }
            "personal:pointer" => {
                self.cfg.custom_pointers = !self.cfg.custom_pointers;
                self.cfg.system_pointers = false;
            }
            id if id.starts_with("personal:lang:") => {
                let Some(next) = Language::ALL
                    .into_iter()
                    .find(|l| id.strip_prefix("personal:lang:") == Some(l.tag()))
                else {
                    return false;
                };
                self.cfg.language = next;
                next.apply();
                self.clear_tip();
                self.toast = None;
                self.hover.clear();
            }
            _ => return false,
        }
        self.settings_changed();
        if pointer_change {
            self.apply_personal();
        }
        true
    }
}
