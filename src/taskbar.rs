//! Windows taskbar affordances that can be configured independently of the theme.
mod keyboard;
use crate::{bar::Bar, layout::*, ui::*, views};
pub use keyboard::Focus;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Buttons {
    #[default]
    Grouped,
    Adaptive,
    Separate,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Options {
    pub left: bool,
    pub search: bool,
    pub system_search: bool,
    pub tasks: bool,
    pub task_view: bool,
    pub widgets: bool,
    pub shelf: bool,
    pub desktop: bool,
    pub badges: bool,
    pub flash: bool,
    pub all_screens: bool,
    pub group_click: bool,
    pub buttons: Buttons,
    pub system_quick: bool,
    pub system_notices: bool,
    pub clock: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            left: false,
            search: true,
            system_search: false,
            tasks: true,
            task_view: true,
            widgets: false,
            shelf: true,
            desktop: true,
            badges: true,
            flash: true,
            all_screens: true,
            group_click: true,
            buttons: Buttons::Grouped,
            system_quick: false,
            system_notices: false,
            clock: true,
        }
    }
}
impl Options {
    pub(crate) fn shelf_x(&self) -> Option<f32> {
        self.shelf.then(|| self.offset() - 46.)
    }
    pub(crate) fn offset(&self) -> f32 {
        52. + 36.
            * [self.search, self.tasks, self.widgets, self.shelf]
                .into_iter()
                .filter(|v| *v)
                .count() as f32
    }
}
pub(crate) fn row(ui: &mut Ui, y: f32, id: &str, label: &str, on: bool) {
    ui.button(id, 3., y, 378., 33., 10., label);
    ui.text(14., y, 307., 33., label, 13.3, WHITE, 400);
    ui.rect(
        334.,
        y + 7.,
        36.,
        19.,
        9.5,
        if on { ui.accent } else { 0xff3f3f48 },
    );
    ui.rect(
        if on { 353. } else { 337. },
        y + 10.,
        13.,
        13.,
        6.5,
        if on { INK } else { 0xffccccd4 },
    );
}
pub(crate) fn link(ui: &mut Ui, y: f32, id: &str, label: &str, value: &str) {
    ui.button(id, 3., y, 378., 33., 10., label);
    ui.text(14., y, 192., 33., label, 13.3, WHITE, 500);
    ui.center(196., y, 148., 33., value, 12.5, ui.accent, 600);
    ui.icon(345., y, 28., 33., "\u{e76c}", 12., GREY);
}
pub fn settings(ui: &mut Ui, o: &Options) {
    views::header(ui, "Панель задач", "s:look");
    ui.rect(0., 46., 384., 139., 17., CARD);
    link(
        ui,
        49.,
        "task:align",
        "Выравнивание",
        if o.left {
            "Слева"
        } else {
            "По центру"
        },
    );
    link(
        ui,
        82.,
        "task:buttons",
        "Группировать окна",
        match o.buttons {
            Buttons::Grouped => "Всегда",
            Buttons::Adaptive => "При заполнении",
            Buttons::Separate => "Никогда",
        },
    );
    row(
        ui,
        115.,
        "task:click",
        "При нажатии на группу — миниатюры",
        o.group_click,
    );
    row(
        ui,
        148.,
        "task:displays",
        "Панель на всех экранах",
        o.all_screens,
    );
    ui.rect(0., 193., 384., 139., 17., CARD);
    link(
        ui,
        196.,
        "task:search",
        "Поиск",
        if !o.search {
            "Скрыт"
        } else if o.system_search {
            "Windows"
        } else {
            "Лунокрай"
        },
    );
    link(
        ui,
        229.,
        "task:tasks",
        "Представление задач",
        if !o.tasks {
            "Скрыто"
        } else if o.task_view {
            "Windows"
        } else {
            "Все окна"
        },
    );
    row(
        ui,
        262.,
        "task:widgets",
        "Кнопка виджетов Windows",
        o.widgets,
    );
    row(
        ui,
        295.,
        "task:edge",
        "Показать рабочий стол в правом углу",
        o.desktop,
    );
    ui.rect(0., 340., 384., 137., 17., CARD);
    row(ui, 342., "task:badges", "Счётчики на значках", o.badges);
    row(
        ui,
        375.,
        "task:flash",
        "Подсветка событий приложений",
        o.flash,
    );
    link(
        ui,
        408.,
        "task:quick",
        "Быстрые настройки",
        if o.system_quick {
            "Windows"
        } else {
            "Лунокрай"
        },
    );
    link(
        ui,
        441.,
        "task:notices",
        "Колокольчик",
        if o.system_notices {
            "Windows"
        } else {
            "Лунокрай"
        },
    );
    ui.rect(0., 486., 384., 58., 16., CARD);
    ui.button(
        "s:system_tools",
        2.,
        488.,
        380.,
        54.,
        15.,
        "Системные инструменты",
    );
    ui.icon(7., 486., 38., 58., "\u{e765}", 20., ui.accent);
    ui.text(
        50.,
        490.,
        290.,
        25.,
        "Системные инструменты",
        14.2,
        WHITE,
        600,
    );
    ui.text(
        50.,
        514.,
        295.,
        21.,
        "Устройства и специальные возможности",
        12.,
        GREY,
        400,
    );
    ui.icon(345., 486., 28., 58., "\u{e76c}", 13., WHITE);
}
impl Bar {
    fn shell_gesture(&mut self, code: u16) {
        if self.safe {
            return;
        }
        self.close(true);
        self.hide_peek();
        if !crate::keys::shell_button(code) {
            self.toast("Не удалось вызвать команду Windows. Отпустите клавиши и повторите.");
        }
    }
    pub(crate) fn taskbar_event(&mut self, e: &Event) -> bool {
        if e.kind != Kind::Click {
            return false;
        }
        let id = e.id.as_str();
        let o = &mut self.cfg.taskbar;
        match id {
            "s:taskbar" => self.switch("taskbar"),
            "s:system_tools" => self.switch("system_tools"),
            "s:widgets" => self.shell_gesture(0x57),
            "s:windows" if o.task_view && !self.safe && self.page.is_empty() => {
                self.shell_gesture(0x09)
            }
            "s:search" if o.system_search && !self.safe && self.page.is_empty() => {
                self.shell_gesture(0x53)
            }
            "s:controls" if o.system_quick && !self.safe && self.page.is_empty() => {
                self.shell_gesture(0x41)
            }
            "s:notices"
                if o.system_notices && !self.safe && matches!(self.page, "" | "controls") =>
            {
                self.shell_gesture(0x4e)
            }
            _ if self.page == "taskbar" => {
                match id {
                    "task:align" => o.left = !o.left,
                    "task:click" => o.group_click = !o.group_click,
                    "task:buttons" => {
                        o.buttons = match o.buttons {
                            Buttons::Grouped => Buttons::Adaptive,
                            Buttons::Adaptive => Buttons::Separate,
                            Buttons::Separate => Buttons::Grouped,
                        }
                    }
                    "task:displays" => o.all_screens = !o.all_screens,
                    "task:search" => {
                        (o.search, o.system_search) = match (o.search, o.system_search) {
                            (false, _) => (true, false),
                            (true, false) => (true, true),
                            (true, true) => (false, false),
                        }
                    }
                    "task:tasks" => {
                        (o.tasks, o.task_view) = match (o.tasks, o.task_view) {
                            (false, _) => (true, true),
                            (true, true) => (true, false),
                            (true, false) => (false, false),
                        }
                    }
                    "task:widgets" => o.widgets = !o.widgets,
                    "task:edge" => o.desktop = !o.desktop,
                    "task:badges" => o.badges = !o.badges,
                    "task:flash" => o.flash = !o.flash,
                    "task:quick" => o.system_quick = !o.system_quick,
                    "task:notices" => o.system_notices = !o.system_notices,
                    _ => return false,
                }
                self.apps.buttons = self.cfg.taskbar.buttons;
                self.settings_changed();
                self.dirty(CONTROL);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn button_offsets_cover_all_tool_combinations() {
        let mut o = Options::default();
        for mask in 0..8 {
            o.widgets = mask & 1 != 0;
            o.search = mask & 2 != 0;
            o.tasks = mask & 4 != 0;
            let mut a = crate::apps::Apps::offline();
            a.demo_catalogue();
            let mut ui = Ui::new(o.offset() + 7. + a.width(), 44., WHITE);
            views::apps(&mut ui, &mut a, None, &o, 26);
            let start = ui.hits.iter().find(|h| h.id.starts_with("a:t:")).unwrap();
            assert_eq!(start.rect.x, o.offset());
            assert!(
                ui.hits
                    .iter()
                    .all(|h| h.rect.x >= 0. && h.rect.x + h.rect.w <= ui.width)
            );
        }
    }
    #[test]
    fn options_fit_and_are_independent() {
        let o: Options = serde_json::from_str("{}").unwrap();
        let mut ui = Ui::new(384., 552., WHITE);
        settings(&mut ui, &o);
        for (i, h) in ui.hits.iter().enumerate() {
            let a = h.rect;
            assert!(
                a.x >= 0. && a.y >= 0. && a.x + a.w <= ui.width && a.y + a.h <= ui.height,
                "{}",
                h.id
            );
            for b in &ui.hits[i + 1..] {
                assert!(
                    !b.rect.contains(a.x + a.w * 0.5, a.y + a.h * 0.5),
                    "{} {}",
                    h.id,
                    b.id
                );
            }
        }
        assert_eq!(o.offset(), 160.);
        assert_eq!(o.shelf_x(), Some(114.));
        let without_shelf = Options {
            shelf: false,
            ..o.clone()
        };
        assert_eq!(without_shelf.offset(), 124.);
        assert_eq!(without_shelf.shelf_x(), None);
        for mask in 0u8..8 {
            let item = Options {
                search: mask & 1 != 0,
                tasks: mask & 2 != 0,
                widgets: mask & 4 != 0,
                ..o.clone()
            };
            let x = 42. + 36. * mask.count_ones() as f32;
            assert_eq!(item.shelf_x(), Some(x));
            assert_eq!(item.offset(), x + 46.);
        }
        assert!(o.desktop && o.flash && o.badges && o.all_screens);
    }
}
