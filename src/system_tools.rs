//! Explicit Windows controls only. Privacy tiles lead to permission settings;
//! they never probe sensors, permissions, activity records or application names.
mod buttons;
use crate::{
    bar::Bar,
    contextual::Choice,
    ui::{CARD, Cmd, Event, GREY, Kind, Ui, WHITE},
    views,
};
use buttons::Button;
use windows::Win32::UI::{
    HiDpi::GetSystemMetricsForDpi,
    WindowsAndMessaging::{
        NID_EXTERNAL_PEN, NID_EXTERNAL_TOUCH, NID_INTEGRATED_PEN, NID_INTEGRATED_TOUCH, NID_READY,
        SM_DIGITIZER,
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    System(Choice),
    Tray(Button),
    Accessibility,
}

#[derive(Clone, Copy)]
struct Tool {
    id: &'static str,
    title: &'static str,
    glyph: &'static str,
    hint: &'static str,
    action: Action,
}

const KEYS: [Tool; 2] = [
    Tool {
        id: "tool:keyboard",
        title: "Экранная клавиатура",
        glyph: "\u{e765}",
        hint: "Открыть  ·  Win + Ctrl + O",
        action: Action::System(Choice::SystemFile("osk.exe")),
    },
    Tool {
        id: "tool:touch",
        title: "Сенсорная клавиатура",
        glyph: "\u{e815}",
        hint: "Показать или настроить",
        action: Action::Tray(Button::Keyboard),
    },
];
const INPUT: [Tool; 2] = [
    Tool {
        id: "tool:touchpad",
        title: "Виртуальный тачпад",
        glyph: "\u{efa5}",
        hint: "Открыть сенсорную панель или включить её значок в Windows",
        action: Action::Tray(Button::Pad),
    },
    Tool {
        id: "tool:pen",
        title: "Меню пера",
        glyph: "\u{edc6}",
        hint: "Открыть меню пера или включить его значок в Windows",
        action: Action::Tray(Button::Pen),
    },
];
const ACTIONS: [Tool; 3] = [
    Tool {
        id: "tool:access",
        title: "Специальные возможности",
        glyph: "\u{e776}",
        hint: "Размер текста, контраст и диктор",
        action: Action::Accessibility,
    },
    Tool {
        id: "tool:focus",
        title: "Фокусировка",
        glyph: "\u{e708}",
        hint: "Настроить сеансы и уведомления",
        action: Action::System(Choice::Settings("ms-settings:quiethours")),
    },
    Tool {
        id: "tool:eject",
        title: "Безопасное извлечение",
        glyph: "\u{f847}",
        hint: "Выбрать устройство в Windows",
        action: Action::Tray(Button::Eject),
    },
];
const PRIVACY: [Tool; 3] = [
    Tool {
        id: "tool:camera",
        title: "Камера",
        glyph: "\u{e722}",
        hint: "Доступ приложений к камере",
        action: Action::System(Choice::Settings("ms-settings:privacy-webcam")),
    },
    Tool {
        id: "tool:mic",
        title: "Микрофон",
        glyph: "\u{e720}",
        hint: "Доступ приложений к микрофону",
        action: Action::System(Choice::Settings("ms-settings:privacy-microphone")),
    },
    Tool {
        id: "tool:location",
        title: "Геоданные",
        glyph: "\u{e7b7}",
        hint: "Доступ приложений к местоположению",
        action: Action::System(Choice::Settings("ms-settings:privacy-location")),
    },
];

#[derive(Clone, Copy)]
struct Devices(u32);
impl Devices {
    fn current() -> Self {
        // SM_DIGITIZER is a capabilities bit mask, independent of screen DPI.
        Self(unsafe { GetSystemMetricsForDpi(SM_DIGITIZER, 96) } as u32)
    }
    fn available(self, tool: &Tool) -> bool {
        let mask = match tool.action {
            Action::Tray(Button::Pad) => NID_INTEGRATED_TOUCH | NID_EXTERNAL_TOUCH,
            Action::Tray(Button::Pen) => NID_INTEGRATED_PEN | NID_EXTERNAL_PEN,
            _ => return true,
        };
        self.0 & NID_READY != 0 && self.0 & mask != 0
    }

    fn action(self, id: &str) -> Option<Action> {
        KEYS.iter()
            .chain(&INPUT)
            .chain(&ACTIONS)
            .chain(&PRIVACY)
            .find(|t| t.id == id && self.available(t))
            .map(|t| t.action)
    }
}

pub fn draw(ui: &mut Ui) {
    page(ui, Devices::current());
}

fn page(ui: &mut Ui, devices: Devices) {
    views::header(ui, "Системные инструменты", "s:taskbar");
    let extra = INPUT.iter().filter(|t| devices.available(t)).count();
    let top = 47.;
    let h = if extra == 0 { 90. } else { 77. };
    for (i, t) in KEYS.iter().enumerate() {
        let x = i as f32 * 196.;
        ui.gradient(
            x,
            top,
            188.,
            h,
            17.,
            (ui.accent & 0x00ffffff) | 0x37000000,
            CARD,
        );
        ui.button(t.id, x, top, 188., h, 17., t.hint);
        ui.icon(x + 11., top + 4., 25., h - 49., t.glyph, 21., ui.accent);
        ui.icon(x + 156., top + 4., 24., 28., "\u{e8a7}", 11.5, GREY);
        ui.text(x + 12., top + h - 47., 166., 21., t.title, 13.3, WHITE, 600);
        ui.text(x + 12., top + h - 26., 166., 18., t.hint, 11.8, GREY, 400);
    }
    for (i, t) in INPUT.iter().filter(|t| devices.available(t)).enumerate() {
        let x = i as f32 * 196.;
        let w = if extra == 1 { ui.width } else { 188. };
        let y = top + h + 7.;
        ui.rect(x, y, w, 42., 13., CARD);
        ui.button(t.id, x, y, w, 42., 13., t.hint);
        ui.icon(x + 5., y, 30., 42., t.glyph, 16., ui.accent);
        ui.text(x + 39., y, w - 45., 42., t.title, 12.7, WHITE, 500);
        if extra == 1 {
            ui.icon(w - 31., y, 22., 42., "\u{e8a7}", 11.5, GREY);
        }
    }

    let y = if extra == 0 { 146. } else { 182. };
    let h = if extra == 0 { 66. } else { 54. };
    let width = ui.width;
    for (i, t) in ACTIONS.iter().enumerate() {
        let y = y + i as f32 * (h + 7.);
        let mid = y + h / 2.;
        ui.rect(0., y, width, h, 16., CARD);
        ui.button(t.id, 0., y, width, h, 16., t.hint);
        ui.rect(
            12.,
            mid - 17.,
            34.,
            34.,
            11.,
            (ui.accent & 0x00ffffff) | 0x1d000000,
        );
        ui.icon(12., mid - 17., 34., 34., t.glyph, 18., ui.accent);
        ui.text(58., mid - 21., 241., 22., t.title, 14., WHITE, 600);
        ui.text(58., mid + 1., 265., 19., t.hint, 12.2, GREY, 400);
        if t.action == Action::Accessibility {
            ui.rect(width - 73., mid - 12., 60., 24., 8., 0x10ffffff);
            ui.center(width - 73., mid - 12., 60., 24., "Win + U", 11.7, GREY, 600);
        } else {
            ui.icon(width - 35., y, 24., h, "\u{e8a7}", 12.5, GREY);
        }
    }
    ui.text(
        4.,
        367.,
        width - 8.,
        26.,
        "Разрешения приложений",
        13.5,
        WHITE,
        600,
    );
    for (i, t) in PRIVACY.iter().enumerate() {
        let x = i as f32 * 131.;
        let y = 400.;
        ui.rect(x, y, 122., 82., 16., CARD);
        ui.button(t.id, x, y, 122., 82., 16., t.hint);
        ui.icon(x + 96., y + 5., 20., 20., "\u{e8a7}", 10., GREY);
        ui.icon(x, y + 9., 122., 36., t.glyph, 21., ui.accent);
        ui.center(x + 3., y + 46., 116., 23., t.title, 13., WHITE, 500);
    }
}

pub fn event(bar: &mut Bar, e: &Event) -> bool {
    if bar.page != "system_tools" || !e.id.starts_with("tool:") {
        return false;
    }
    if bar.safe || e.kind != Kind::Click {
        return true;
    }
    match Devices::current().action(&e.id) {
        Some(Action::System(choice)) => bar.execute(vec![Cmd::Context(choice)]),
        Some(Action::Accessibility) => {
            bar.close(true);
            bar.hide_peek();
            if !crate::keys::shell_button(0x55) {
                bar.toast("Нажмите Win + U для открытия специальных возможностей");
            }
        }
        Some(Action::Tray(button)) => buttons::open(bar, button),
        None => return false,
    }
    true
}

#[cfg(test)]
mod tests;
