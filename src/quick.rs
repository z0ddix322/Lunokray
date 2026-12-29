//! Device shortcuts. Polling, confirmation and layout stay separate from actual changes.
use crate::{
    bar::{Async, Bar},
    devices::State,
    layout::CONTROL,
    system::Status,
    ui::*,
    views::header,
};
use std::time::{Duration, Instant};
use windows::{
    Devices::Radios::*,
    Win32::System::{Shutdown::LockWorkStation, WinRT::*},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Network,
    Bluetooth,
    Lock,
}
pub fn device_page(page: &str) -> bool {
    matches!(page, "controls" | "links" | "quick_power" | "gallery")
}
fn clean(label: &str) -> String {
    label
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(64)
        .collect()
}
pub fn network(d: &State, st: &Status) -> (String, String) {
    if d.wifi.unwrap_or(st.wifi) {
        let name = d
            .ssid
            .as_deref()
            .map(clean)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Wi-Fi".into());
        let mut detail = crate::i18n::tr(if d.ssid.is_some() {
            "Wi-Fi"
        } else if st.connected {
            "Подключено"
        } else {
            "Параметры подключения"
        })
        .to_owned();
        if let Some(band) = d.band {
            detail.push_str("  ·  ");
            detail.push_str(crate::i18n::tr(band))
        }
        (name, detail)
    } else if st.connected {
        ("Ethernet".into(), "Подключено".into())
    } else {
        ("Сеть".into(), "Нет подключения к интернету".into())
    }
}
pub fn bluetooth(d: &State, st: &Status) -> (String, String) {
    if let Some(name) = d.headset.as_deref().map(clean).filter(|n| !n.is_empty()) {
        (
            name,
            d.headset_charge.filter(|v| *v <= 100).map_or_else(
                || "Bluetooth  ·  Подключено".into(),
                |n| format!("Bluetooth  ·  {n} %"),
            ),
        )
    } else {
        (
            "Bluetooth".into(),
            match st.bluetooth {
                Some(true) => "Включён",
                Some(false) => "Выключен",
                None => "Параметры устройств",
            }
            .into(),
        )
    }
}
fn tile(ui: &mut Ui, y: f32, id: &str, g: &str, title: &str, detail: &str) {
    ui.rect(0., y, ui.width, 53., 15., CARD);
    ui.button(id, 0., y, ui.width, 53., 15., title);
    ui.icon(7., y, 38., 53., g, 17., ui.accent);
    ui.text(50., y + 5., ui.width - 84., 23., title, 14., WHITE, 600);
    ui.text(50., y + 27., ui.width - 84., 19., detail, 12., GREY, 400);
    ui.icon(ui.width - 35., y, 30., 53., "\u{e76c}", 12., GREY);
}
pub(crate) fn battery(d: &State) -> (String, &'static str) {
    if d.battery == Some(false) {
        return ("От сети".into(), "Аккумулятора нет");
    }
    let value = d
        .charge
        .filter(|n| *n <= 100)
        .map(|p| format!("{p} %"))
        .unwrap_or_else(|| "Питание".into());
    let label = if d.charging == Some(true) {
        "Идёт зарядка"
    } else if d.ac == Some(true) {
        "От электросети"
    } else if d.ac == Some(false) {
        "От аккумулятора"
    } else {
        "Нет данных о заряде"
    };
    (value, label)
}
fn power(ui: &mut Ui, d: &State) {
    header(ui, "Питание", "s:controls");
    let (value, detail) = battery(d);
    ui.rect(0., 44., 350., 81., 19., CARD);
    ui.text(16., 50., 191., 43., &value, 27., WHITE, 600);
    ui.text(17., 91., 191., 23., detail, 13., GREY, 400);
    if let Some(charge) = d.charge.filter(|n| *n <= 100) {
        ui.rect(216., 65., 111., 39., 10., 0xff485065);
        ui.rect(329., 77., 4., 14., 2., 0xff79839d);
        let width = (101. * f32::from(charge) / 100.).round();
        if width > 0. {
            ui.rect(
                221.,
                70.,
                width,
                29.,
                6.,
                if charge <= 15 { 0xffffa28a } else { ui.accent },
            )
        }
    } else {
        ui.icon(221., 54., 104., 60., "\u{e7e8}", 28., ui.accent)
    }
    if let Some(level) = d.brightness {
        ui.rect(0., 133., 350., 51., 15., CARD);
        ui.icon(5., 133., 38., 51., "\u{e706}", 16., WHITE);
        ui.rect(49., 156., 228., 5., 2.5, 0xff55596d);
        let span = 228. * f32::from(level) / 100.;
        ui.rect(49., 156., span, 5., 2.5, ui.accent);
        ui.rect(42. + span, 151.5, 14., 14., 7., WHITE);
        ui.hit("quick:slider", 42., 133., 242., 51., "Яркость этого экрана");
        ui.center(286., 133., 60., 51., &format!("{level} %"), 13., WHITE, 600);
    } else {
        tile(
            ui,
            133.,
            "s:display",
            "\u{e706}",
            "Экран",
            if d.reading {
                "Запрашиваем яркость…"
            } else {
                "Параметры экрана Windows"
            },
        );
    }
    let saver = if d.battery == Some(true) {
        (
            "quick:save",
            "Экономия заряда",
            "Параметры энергосбережения",
        )
    } else {
        (
            "quick:sleep",
            "Экран и сон",
            "Время отключения экрана и сна",
        )
    };
    tile(ui, 193., saver.0, "\u{e945}", saver.1, saver.2);
    tile(
        ui,
        252.,
        "quick:night",
        "\u{e708}",
        "Ночной свет",
        "Тёплые оттенки и расписание в Windows",
    );
    tile(
        ui,
        311.,
        "quick:lock",
        "\u{e72e}",
        "Заблокировать",
        "Сначала появится подтверждение",
    );
    tile(
        ui,
        370.,
        "quick:power-settings",
        "\u{e713}",
        "Параметры питания",
        "Открыть настройки Windows",
    );
}

#[derive(Default)]
pub struct RadioChoice {
    consent: Option<(Link, bool)>,
    pending: bool,
    lock_gate: Option<Instant>,
}
impl RadioChoice {
    pub fn clear(&mut self) {
        self.consent = None;
        self.lock_gate = None;
    }
    pub fn complete(&mut self) {
        self.pending = false;
        self.consent = None;
    }
}
impl Bar {
    fn radio_status(&self) -> Option<bool> {
        if self.safe {
            return Some(true);
        }
        match self.link_page {
            Link::Network => self.status.wifi_radio,
            Link::Bluetooth => self.status.bluetooth,
            Link::Lock => None,
        }
    }
    pub fn draw_quick(&self, ui: &mut Ui, page: &str) {
        let d = &self.devices.state;
        if page == "quick_power" {
            power(ui, d);
            return;
        }
        let network_page = self.link_page == Link::Network;
        if self.link_page == Link::Lock {
            header(ui, "Блокировка", "s:controls");
            ui.rect(0., 47., 350., 207., 22., CARD);
            ui.icon(0., 66., 350., 66., "\u{e72e}", 37., ui.accent);
            ui.center(
                0.,
                136.,
                350.,
                32.,
                "Заблокировать компьютер?",
                18.,
                WHITE,
                600,
            );
            ui.center(
                8.,
                175.,
                334.,
                23.,
                "Приложения останутся открыты.",
                13.,
                GREY,
                400,
            );
            ui.center(
                8.,
                198.,
                334.,
                23.,
                "Для возврата понадобится вход в Windows.",
                13.,
                GREY,
                400,
            );
            for (id, y, title, color) in [
                ("quick:confirm-lock", 270., "Заблокировать", ui.accent),
                ("s:controls", 328., "Отмена", CARD),
            ] {
                ui.rect(0., y, 350., 48., 15., color);
                ui.button(id, 0., y, 350., 48., 15., title);
                ui.center(
                    0.,
                    y,
                    350.,
                    48.,
                    title,
                    15.,
                    if color == CARD { WHITE } else { INK },
                    600,
                );
            }
            return;
        }
        let (name, details) = if network_page {
            network(d, &self.status)
        } else {
            bluetooth(d, &self.status)
        };
        let title = if network_page {
            "Сеть и интернет"
        } else {
            "Bluetooth"
        };
        let label = if network_page { "Wi-Fi" } else { "Bluetooth" };
        header(ui, title, "s:controls");
        ui.rect(0., 46., 350., 90., 19., CARD);
        ui.rect(15., 66., 50., 50., 25., ui.accent);
        ui.icon(
            15.,
            66.,
            50.,
            50.,
            if network_page {
                if d.wifi.unwrap_or(self.status.wifi) {
                    "\u{e701}"
                } else {
                    "\u{e839}"
                }
            } else {
                "\u{e702}"
            },
            22.,
            INK,
        );
        let real_name = if network_page {
            d.wifi == Some(true) && d.ssid.is_some()
        } else {
            d.headset.is_some()
        };
        ui.raw_text(
            80.,
            59.,
            254.,
            30.,
            if real_name {
                &name
            } else {
                crate::i18n::tr(&name)
            },
            16.,
            WHITE,
            600,
        );
        ui.text(80., 90., 254., 25., &details, 13., GREY, 400);
        let current = self.radio_status();
        let pending = self.radio_choice.pending;
        if let Some(on) = current {
            let confirm = self.radio_choice.consent == Some((self.link_page, !on));
            let action = if on {
                "Отключить"
            } else {
                "Включить"
            };
            let action = crate::i18n::tr(action);
            let label = crate::i18n::tr(label);
            let text = if pending {
                "Проверка…".to_string()
            } else if confirm {
                format!("{} · {action}", crate::i18n::tr("Подтвердить"))
            } else {
                format!("{action} {label}")
            };
            let hint = if !confirm {
                "Потребуется подтверждение"
            } else if !on {
                "Windows может запросить доступ"
            } else if network_page {
                "Соединение с сетью прервётся"
            } else {
                "Устройства Bluetooth отключатся"
            };
            ui.rect(
                0.,
                144.,
                350.,
                54.,
                16.,
                if confirm { 0xff533830 } else { CARD },
            );
            if !pending {
                ui.button("quick:radio", 0., 144., 350., 54., 16., hint);
            }
            ui.icon(
                7.,
                144.,
                38.,
                54.,
                if on { "\u{e7e8}" } else { "\u{e73e}" },
                17.,
                if confirm { 0xffffc08e } else { ui.accent },
            );
            ui.text(50., 150., 293., 22., &text, 14., WHITE, 600);
            ui.text(50., 172., 293., 19., hint, 12., GREY, 400);
        } else {
            tile(
                ui,
                144.,
                if network_page {
                    "quick:wifi"
                } else {
                    "quick:bluetooth"
                },
                "\u{e713}",
                label,
                "Управление через параметры Windows",
            );
        }
        if network_page {
            tile(
                ui,
                207.,
                "quick:wifi",
                "\u{e701}",
                "Сети Wi-Fi",
                "Выбрать сеть в Windows",
            );
            tile(
                ui,
                268.,
                "quick:flight",
                "\u{e709}",
                "Режим в самолёте",
                "Беспроводные соединения Windows",
            );
            tile(
                ui,
                329.,
                "quick:net",
                "\u{e774}",
                "Параметры сети",
                "Настройки подключения Windows",
            );
        } else {
            tile(
                ui,
                207.,
                "s:audio",
                "\u{e7f6}",
                "Вывод звука и микрофон",
                "Выбрать устройство в «Лунокрае»",
            );
            tile(
                ui,
                268.,
                "quick:bluetooth",
                "\u{e702}",
                "Добавить устройство",
                "Сопряжение и управление в Windows",
            );
            tile(
                ui,
                329.,
                "quick:devices",
                "\u{e772}",
                "Все устройства",
                "Подключённые устройства Windows",
            );
        }
    }
    fn change_radio(&mut self) {
        if self.radio_choice.pending || self.page != "links" || self.link_page == Link::Lock {
            return;
        }
        let Some(on) = self.radio_status() else {
            return;
        };
        let link = self.link_page;
        let command = (link, !on);
        if self.radio_choice.consent != Some(command) {
            self.radio_choice.consent = Some(command);
            self.radio_choice.lock_gate = Some(Instant::now());
            self.dirty(CONTROL);
            return;
        }
        // Ignore the second half of a double click. Only a separate, explicit
        // confirmation starts the system permission flow or any hardware I/O.
        if self
            .radio_choice
            .lock_gate
            .is_none_or(|t| t.elapsed() < Duration::from_millis(450))
        {
            return;
        }
        self.radio_choice.clear();
        if self.safe {
            self.dirty(CONTROL);
            return;
        }
        let Ok(access) = Radio::RequestAccessAsync() else {
            self.toast("Откройте настройки беспроводных устройств Windows");
            return;
        };
        self.radio_choice.pending = true;
        self.dirty(CONTROL);
        let tx = self.tx.clone();
        let launch = std::thread::Builder::new()
            .name("radio-action".into())
            .spawn(move || {
                let init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
                let ok = if init {
                    let ok = access.join().ok() == Some(RadioAccessStatus::Allowed)
                        && set_radio(link, !on);
                    unsafe { RoUninitialize() };
                    ok
                } else {
                    false
                };
                let _ = tx.send(Async::Radio(link, !on, ok));
            });
        if launch.is_err() {
            self.radio_choice.complete();
            self.toast("Не удалось открыть управление устройством");
        }
    }
    pub fn quick_event(&mut self, e: &Event) -> bool {
        let id = e.id.as_str();
        if matches!(id, "s:light" | "quick:slider") {
            let Some(current) = self.devices.state.brightness else {
                return true;
            };
            let percent = match e.kind {
                Kind::Wheel(steps) => {
                    Some((i32::from(current) + steps.clamp(-5, 5) * 3).clamp(0, 100))
                }
                Kind::Down | Kind::Drag | Kind::Up if id == "s:light" => self.control_level(e),
                Kind::Down | Kind::Drag | Kind::Up => {
                    Some(((e.x - 7.) * 100. / 228.).round().clamp(0., 100.) as i32)
                }
                _ => None,
            };
            if let Some(level) = percent
                && self.devices.set_brightness(self.screen, level as u8)
            {
                self.dirty(CONTROL)
            }
            return true;
        }
        if e.kind != Kind::Click {
            return false;
        }
        match id {
            "quick:radio" => self.change_radio(),
            "s:net" | "s:bt" | "quick:lock" => {
                let link = match id {
                    "s:bt" => Link::Bluetooth,
                    "quick:lock" => Link::Lock,
                    _ => Link::Network,
                };
                self.switch("links");
                self.link_page = link;
                if link == Link::Lock {
                    self.radio_choice.lock_gate = Some(Instant::now());
                }
                self.dirty(CONTROL);
            }
            "quick:confirm-lock" => {
                if self.safe
                    || self.page != "links"
                    || self.link_page != Link::Lock
                    || self
                        .radio_choice
                        .lock_gate
                        .is_none_or(|t| t.elapsed() < Duration::from_millis(450))
                {
                    return true;
                }
                self.close(false);
                if unsafe { LockWorkStation() }.is_err() {
                    self.toast("Windows не удалось заблокировать экран")
                }
            }
            "s:power" => self.switch("quick_power"),
            _ => return false,
        }
        true
    }
}
/// Work on a single unambiguous radio. Two adapters or a changed device
/// state are left to Windows Settings.
fn set_radio(link: Link, on: bool) -> bool {
    let kind = match link {
        Link::Bluetooth => RadioKind::Bluetooth,
        Link::Network => RadioKind::WiFi,
        Link::Lock => return false,
    };
    let Ok(list) = Radio::GetRadiosAsync().and_then(|op| op.join()) else {
        return false;
    };
    let mut matching = list.into_iter().filter(|x| x.Kind().ok() == Some(kind));
    let Some(radio) = matching.next() else {
        return false;
    };
    if matching.next().is_some() {
        return false;
    }
    let (before, desired) = if on {
        (RadioState::Off, RadioState::On)
    } else {
        (RadioState::On, RadioState::Off)
    };
    if radio.State().ok() != Some(before) {
        return radio.State().ok() == Some(desired);
    }
    if radio.SetStateAsync(desired).and_then(|op| op.join()).ok()
        != Some(RadioAccessStatus::Allowed)
    {
        return false;
    }
    for _ in 0..15 {
        if radio.State().ok() == Some(desired) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_device_values_are_not_fabricated() {
        let mut d = State::default();
        let st = Status::default();
        assert_eq!(bluetooth(&d, &st).1, "Параметры устройств");
        assert_eq!(network(&d, &st).0, "Сеть");
        assert_eq!(battery(&d).0, "Питание");
        d.battery = Some(false);
        assert_eq!(battery(&d).0, "От сети");
        d.ssid = Some("Дом\n\u{202e}".into());
        d.wifi = Some(true);
        d.band = Some("5 ГГц");
        assert_eq!(
            network(&d, &st),
            ("Дом".to_string(), "Wi-Fi  ·  5 ГГц".to_string())
        );
        d.headset = Some("Наушники".into());
        d.headset_charge = Some(255);
        assert!(!bluetooth(&d, &st).1.contains('%'));
        d.headset_charge = Some(0);
        assert!(bluetooth(&d, &st).1.contains("0 %"));
    }
    #[test]
    fn brightness_controls_only_exist_when_supported() {
        let mut d = State::default();
        for level in [None, Some(0), Some(100)] {
            d.brightness = level;
            let mut ui = Ui::new(350., 425., 0xffb397f9);
            power(&mut ui, &d);
            assert_eq!(
                ui.hits.iter().any(|e| e.id == "quick:slider"),
                level.is_some()
            );
            assert!(ui.hits.iter().all(|e| e.rect.y + e.rect.h <= ui.height));
        }
    }
}
