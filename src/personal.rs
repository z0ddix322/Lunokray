//! User interface preferences. The layout fits the same small desktop as Look.
use crate::{
    bar::Bar,
    i18n::{Language, tr},
    ui::*,
    views::header,
};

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
        if bar.devices.state.portable {
            "Сеть, звук и заряд батареи"
        } else {
            "Сеть и звук"
        },
        bar.cfg.islands,
    );
    toggle(
        ui,
        225.,
        "personal:menu",
        "\u{e8a4}",
        "Меню рабочего стола и файлов",
        "Shift + F10 открывает меню Windows",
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
    let preview = crate::pointers::view::preview(&bar.cfg);
    ui.image(21., 320., 342., 76., 0., &preview);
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
    pub(crate) fn context_style(&self) -> crate::panel_color::MenuStyle {
        crate::panel_color::MenuStyle::from_config(&self.cfg, self.screen.reserved)
    }
    pub(crate) fn sync_context_style(&self) {
        self.shelf.set_style(self.context_style());
        if let Some(preview) = &self.file_preview {
            preview.set_style(self.context_style());
        }
        if let Some(menu) = &self.desktop_menu {
            menu.set_style(self.context_style());
        }
    }
    /// Retry the already approved session only. Neither this command nor
    /// the button can enable system pointers or persist new settings.
    pub(crate) fn retry_pointers(&mut self) {
        if self.safe || self.guard.is_none() || self.pause_until.is_some() {
            return;
        }
        if crate::pointers::scheme::status(self.primary_hwnd).can_retry(&self.cfg) {
            self.apply_pointers(true);
            self.dirty(crate::layout::CONTROL);
        }
    }

    pub(crate) fn apply_pointers(&mut self, retry: bool) {
        use crate::pointers::{
            self,
            scheme::{self, Status},
        };
        if self.safe {
            return;
        }
        let enabled = self.pause_until.is_none() && self.cfg.custom_pointers;
        let changed =
            pointers::configure(enabled.then(|| pointers::Design::from_config(&self.cfg)));
        let current = scheme::status(self.primary_hwnd);
        let refresh = retry || (changed && matches!(current, Status::Active | Status::Pending));
        let system = enabled && self.guard.is_some() && self.cfg.system_pointers;
        if !scheme::request(self.primary_hwnd, system, refresh) && system {
            self.toast(tr("Курсоры Windows не изменены"));
        }
    }
    pub(crate) fn apply_personal(&mut self) {
        if self.safe {
            return;
        }
        let active = self.pause_until.is_none();
        self.sync_extras();
        self.apply_pointers(false);
        if active && self.cfg.desktop_menu {
            if self.desktop_menu.is_none() {
                self.desktop_menu = crate::desktop_menu::DesktopMenu::start(
                    self.primary_hwnd,
                    self.context_style(),
                    self.shelf.clone(),
                );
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
        true
    }
}
