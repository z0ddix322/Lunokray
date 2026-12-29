use super::{Bar, FILTER, Mode, NAME, PAGE, PICK_PAGE, Picker, Space, Spaces, catalog};
use crate::{
    i18n::{pick, tr},
    ui::{CARD, GREY, INK, Image, Ui, WHITE},
    views::header,
};

const X: f32 = 221.;
const WIDTH: f32 = 519.;
const SOFT: u32 = 0xff2b2b34;
const GREEN: u32 = 0xff7ee8b2;
const RED: u32 = 0xffff9294;
const DIM: u32 = 0xff90909e;

fn icon(ui: &mut Ui, id: &str, x: f32, y: f32, glyph: &str, tip: &str, color: u32) {
    ui.button(id, x, y, 32., 32., 10., tip);
    ui.icon(x, y, 32., 32., glyph, 14., color);
}
fn button(ui: &mut Ui, id: &str, x: f32, y: f32, w: f32, title: &str, accent: bool) {
    let fill = if accent { ui.accent } else { SOFT };
    let fg = if accent { INK } else { WHITE };
    ui.rect(x, y, w, 34., 12., fill);
    ui.button(id, x, y, w, 34., 12., title);
    ui.center(x + 4., y, w - 8., 34., title, 12.7, fg, 600);
}
fn switch(ui: &mut Ui, x: f32, y: f32, on: bool) {
    ui.rect(x, y, 35., 20., 10., if on { ui.accent } else { 0xff50505c });
    ui.rect(
        x + if on { 18. } else { 3. },
        y + 3.,
        14.,
        14.,
        7.,
        if on { INK } else { WHITE },
    );
}
fn art(bar: &Bar, item: &super::Target, ui: &mut Ui, x: f32, y: f32, image: Option<&Image>) {
    if let Some(i) = image {
        ui.app_icon(x, y, 23., i);
    } else if !bar.safe || !catalog::preview_icon(&bar.apps, item, ui, x, y) {
        ui.rect(x, y, 23., 23., 7., 0xff3d3d4a);
        ui.icon(x, y, 23., 23., "\u{e71d}", 13., GREY);
    }
}
fn count(a: usize, w: usize) -> String {
    pick(
        format!("Приложения · {a}     Окна · {w}"),
        format!("Apps · {a}     Windows · {w}"),
        format!("应用 · {a}     窗口 · {w}"),
    )
}

pub(crate) fn draw(bar: &Bar, ui: &mut Ui) {
    let spaces = &bar.spaces;
    header(ui, "Рабочие пространства", "s:hub");
    if matches!(spaces.mode, Mode::Detail) {
        ui.button(
            "space:hotkeys",
            491.,
            1.,
            201.,
            34.,
            12.,
            "Запускать настроенные наборы по Win + Alt + 1–9",
        );
        ui.center(
            491.,
            1.,
            150.,
            34.,
            "Win + Alt + 1–9",
            13.,
            if spaces.profile.shortcuts {
                WHITE
            } else {
                GREY
            },
            600,
        );
        switch(ui, 645., 8., spaces.profile.shortcuts);
    }
    sidebar(spaces, ui);
    if spaces.readonly {
        ui.rect(X, 46., WIDTH, 418., 20., CARD);
        ui.center(
            X + 10.,
            180.,
            WIDTH - 20.,
            34.,
            "Ошибка чтения наборов",
            18.,
            WHITE,
            600,
        );
        ui.center(
            X + 10.,
            218.,
            WIDTH - 20.,
            30.,
            "Не удалось прочитать наборы. Сохранение отключено.",
            13.,
            GREY,
            400,
        );
        return;
    }
    ui.hit("space:list", X, 46., WIDTH, 418., "");
    match &spaces.mode {
        Mode::Picker(p) => picker(bar, p, ui),
        Mode::Replace(rows) => confirm(
            ui,
            Some(count(
                rows.len(),
                rows.iter().map(|m| m.windows.len()).sum(),
            )),
        ),
        Mode::Clear => confirm(ui, None),
        Mode::Detail | Mode::Rename(_) => detail(bar, ui),
    }
}

fn sidebar(spaces: &Spaces, ui: &mut Ui) {
    ui.rect(0., 46., 210., 418., 20., CARD);
    for (i, s) in spaces.profile.spaces.iter().enumerate() {
        let y = 55. + i as f32 * 44.6;
        let selected = i == spaces.selected;
        let active = spaces.active == Some(i);
        let title = s.title(i);
        let id = format!("space:slot:{i}");
        if selected {
            ui.rect(7., y, 196., 40., 13., SOFT);
        }
        let hint = if spaces.profile.shortcuts && s.ready() {
            format!("{title}  ·  Win + Alt + {}", i + 1)
        } else {
            title.clone()
        };
        ui.raw_button(&id, 7., y, 196., 40., 13., &hint);
        ui.rect(
            15.,
            y + 7.,
            26.,
            26.,
            9.,
            if selected { ui.accent } else { 0xff393942 },
        );
        ui.center(
            15.,
            y + 7.,
            26.,
            26.,
            &(i + 1).to_string(),
            13.,
            if selected { INK } else { WHITE },
            600,
        );
        ui.raw_text(
            50.,
            y,
            112.,
            40.,
            &title,
            13.7,
            if selected || s.ready() { WHITE } else { GREY },
            600,
        );
        if active {
            ui.rect(182., y + 16., 8., 8., 4., GREEN);
        } else if s.quiet {
            ui.icon(169., y, 28., 40., "\u{e7ed}", 14., GREY);
        } else if !s.members.is_empty() {
            ui.center(
                163.,
                y,
                34.,
                40.,
                &s.members.len().to_string(),
                12.,
                GREY,
                500,
            );
        }
    }
}

fn pager(spaces: &Spaces, ui: &mut Ui, page: usize, y: f32) {
    let pages = spaces.page_count();
    if pages == 1 {
        return;
    }
    icon(
        ui,
        "space:prev",
        593.,
        y,
        "\u{e76b}",
        "Предыдущая страница",
        if page > 0 { WHITE } else { DIM },
    );
    ui.center(
        626.,
        y,
        63.,
        32.,
        &format!("{} / {}", page + 1, pages),
        12.,
        GREY,
        600,
    );
    icon(
        ui,
        "space:next",
        690.,
        y,
        "\u{e76c}",
        "Следующая страница",
        if page + 1 < pages { WHITE } else { DIM },
    );
}

fn picker(bar: &Bar, p: &Picker, ui: &mut Ui) {
    let spaces = &bar.spaces;
    ui.rect(X, 46., WIDTH, 418., 20., CARD);
    ui.text(238., 56., 251., 34., "Выбор приложений", 16.5, WHITE, 600);
    button(ui, "space:cancel", 497., 56., 105., "Отмена", false);
    button(ui, "space:ok", 610., 56., 114., "Готово", true);
    ui.rect(237., 98., 487., 34., 11., SOFT);
    ui.icon(237., 98., 34., 34., "\u{e721}", 13., GREY);
    ui.field(
        FILTER,
        272.,
        98.,
        441.,
        34.,
        &p.query,
        "Поиск среди закреплённых и открытых",
        false,
    );
    let list = p.filtered();
    if list.is_empty() {
        ui.center(
            X,
            222.,
            WIDTH,
            32.,
            "Приложения не найдены",
            16.,
            WHITE,
            600,
        );
        ui.center(
            X,
            256.,
            WIDTH,
            26.,
            "Откройте приложение или измените поиск",
            13.,
            GREY,
            400,
        );
    }
    for (j, &i) in list
        .iter()
        .skip(p.page * PICK_PAGE)
        .take(PICK_PAGE)
        .enumerate()
    {
        let c = &p.options[i];
        let checked = p.checked(&c.target).is_some();
        let y = 141. + j as f32 * 38.;
        if checked {
            ui.rect(236., y, 488., 36., 11., SOFT);
        }
        ui.raw_button(
            &format!("space:pick:{i}"),
            236.,
            y,
            488.,
            36.,
            11.,
            &c.label,
        );
        art(bar, &c.target, ui, 245., y + 6.5, c.icon.as_ref());
        ui.raw_text(280., y, 265., 36., &c.label, 13.5, WHITE, 500);
        let source = if c.pinned && c.running {
            "Закреплено · Открыто"
        } else if c.pinned {
            "Закреплено"
        } else {
            "Открыто"
        };
        ui.center(548., y, 137., 36., source, 11.3, GREY, 400);
        ui.rect(
            695.,
            y + 9.,
            18.,
            18.,
            6.,
            if checked { ui.accent } else { 0xff545460 },
        );
        if checked {
            ui.icon(695., y + 9., 18., 18., "\u{e73e}", 11., INK);
        } else {
            ui.rect(696.5, y + 10.5, 15., 15., 5., CARD);
        }
    }
    ui.text(
        239.,
        415.,
        310.,
        32.,
        &format!("{} · {}", tr("Выбрано"), p.selected.len()),
        13.,
        ui.accent,
        600,
    );
    pager(spaces, ui, p.page, 415.);
}

fn confirm(ui: &mut Ui, snapshot: Option<String>) {
    let capture = snapshot.is_some();
    ui.rect(X, 46., WIDTH, 418., 20., CARD);
    ui.icon(
        X,
        109.,
        WIDTH,
        52.,
        if capture { "\u{e8b9}" } else { "\u{e74d}" },
        32.,
        if capture { ui.accent } else { RED },
    );
    let title = if capture {
        "Сохранить текущие окна?"
    } else {
        "Очистить набор?"
    };
    ui.center(X + 10., 168., WIDTH - 20., 35., title, 18., WHITE, 600);
    ui.center(
        X + 10.,
        209.,
        WIDTH - 20.,
        25.,
        if capture {
            "Снимок заменит приложения и позиции в этом наборе."
        } else {
            "Название, приложения и позиции будут удалены."
        },
        13.,
        GREY,
        400,
    );
    ui.center(
        X + 10.,
        234.,
        WIDTH - 20.,
        25.,
        if capture {
            "Документы, вкладки и заголовки окон не сохраняются."
        } else {
            "Открытые окна останутся на месте."
        },
        13.,
        GREY,
        400,
    );
    if let Some(summary) = snapshot {
        ui.center(X, 269., WIDTH, 26., &summary, 13., ui.accent, 600);
    }
    button(ui, "space:cancel", 302., 320., 171., "Отмена", false);
    button(
        ui,
        "space:ok",
        483.,
        320.,
        175.,
        if capture {
            "Сохранить снимок"
        } else {
            "Очистить набор"
        },
        true,
    );
}

fn detail(bar: &Bar, ui: &mut Ui) {
    let spaces = &bar.spaces;
    let slot = spaces.current();
    let active = spaces.active == Some(spaces.selected);
    let title = slot.title(spaces.selected);
    ui.gradient(X, 46., WIDTH, 96., 19., 0xff38344b, 0xff23232d);
    if let Mode::Rename(name) = &spaces.mode {
        ui.rect(237., 58., 397., 36., 12., CARD);
        ui.field(NAME, 248., 58., 376., 36., name, "Название набора", false);
        icon(
            ui,
            "space:ok",
            646.,
            60.,
            "\u{e73e}",
            "Сохранить название",
            GREEN,
        );
        icon(ui, "space:cancel", 690., 60., "\u{e711}", "Отмена", WHITE);
        ui.text(
            238.,
            99.,
            474.,
            30.,
            "Пустое поле вернёт исходное название",
            12.5,
            GREY,
            400,
        );
        ui.center(
            X,
            239.,
            WIDTH,
            32.,
            "Введите название и нажмите Enter",
            15.,
            WHITE,
            600,
        );
        return;
    }
    ui.button(
        "space:rename",
        235.,
        57.,
        296.,
        38.,
        11.,
        "Переименовать набор",
    );
    ui.raw_text(239., 57., 249., 38., &title, 18.5, WHITE, 600);
    ui.icon(496., 57., 32., 38., "\u{e70f}", 14., GREY);
    let label = if slot.ready() {
        "Запустить"
    } else {
        "Настроить"
    };
    button(
        ui,
        if slot.ready() {
            "space:run"
        } else {
            "space:setup"
        },
        552.,
        59.,
        172.,
        label,
        true,
    );
    ui.text(
        239.,
        98.,
        297.,
        31.,
        &count(slot.members.len(), slot.count()),
        12.8,
        GREY,
        500,
    );
    if active {
        ui.button(
            "space:stop",
            551.,
            98.,
            174.,
            31.,
            11.,
            "Отключить набор, не закрывая окна",
        );
        ui.center(551., 98., 174., 31., "Отключить набор", 12.6, GREEN, 600);
    } else if spaces.profile.shortcuts && slot.ready() {
        ui.center(
            551.,
            98.,
            174.,
            31.,
            &format!("Win + Alt + {}", spaces.selected + 1),
            12.5,
            GREY,
            500,
        );
    }
    button(ui, "space:add", 221., 152., 143., "Приложения", false);
    button(
        ui,
        "space:snapshot",
        371.,
        152.,
        169.,
        "Снимок всех окон",
        false,
    );
    button(
        ui,
        "space:layout",
        547.,
        152.,
        193.,
        "Запомнить позиции",
        false,
    );
    ui.rect(X, 196., WIDTH, 199., 18., CARD);
    if slot.members.is_empty() {
        ui.icon(X, 223., WIDTH, 43., "\u{e71d}", 24., ui.accent);
        ui.center(
            X + 8.,
            272.,
            WIDTH - 16.,
            30.,
            "Выберите приложения для набора",
            16.,
            WHITE,
            600,
        );
        ui.center(
            X + 8.,
            305.,
            WIDTH - 16.,
            24.,
            "Можно сохранить и текущую раскладку окон.",
            13.,
            GREY,
            400,
        );
        ui.center(
            X + 8.,
            329.,
            WIDTH - 16.,
            24.,
            "При запуске открытые приложения используются повторно.",
            12.5,
            GREY,
            400,
        );
    } else {
        for (row, (i, member)) in slot
            .members
            .iter()
            .enumerate()
            .skip(spaces.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let (label, image) = catalog::label_icon(&bar.apps, &member.target);
            let y = 201. + row as f32 * 38.;
            art(bar, &member.target, ui, 239., y + 7.5, image.as_ref());
            ui.raw_hit(&format!("space:label:{i}"), 234., y, 278., 38., &label);
            ui.raw_text(275., y, 251., 38., &label, 13.5, WHITE, 500);
            if member.windows.is_empty() {
                ui.center(530., y, 149., 38., "Без позиции", 12., DIM, 400);
            } else {
                ui.button(
                    &format!("space:forget:{i}"),
                    530.,
                    y + 3.,
                    149.,
                    32.,
                    9.,
                    "Забыть позиции этого приложения",
                );
                ui.center(
                    530.,
                    y,
                    149.,
                    38.,
                    &format!("{} · {}", tr("Окна"), member.windows.len()),
                    12.,
                    ui.accent,
                    600,
                );
            }
            icon(
                ui,
                &format!("space:remove:{i}"),
                692.,
                y + 3.,
                "\u{e711}",
                "Убрать из набора",
                GREY,
            );
        }
        let status = if spaces.pending.is_some() && active {
            "Запускаем приложения…"
        } else {
            "Позиции сохраняются только для выбранных окон"
        };
        ui.text(239., 355., 345., 32., status, 11.8, GREY, 400);
        pager(spaces, ui, spaces.page, 355.);
    }
    footer(slot, ui);
}

fn footer(slot: &Space, ui: &mut Ui) {
    ui.rect(X, 405., WIDTH, 59., 17., CARD);
    ui.button(
        "space:quiet",
        X,
        405.,
        445.,
        59.,
        17.,
        "Не показывать баннеры и не проигрывать звук в этом наборе",
    );
    switch(ui, 238., 424., slot.quiet);
    ui.text(
        286.,
        410.,
        379.,
        23.,
        "Заглушить уведомления Лунокрая",
        13.2,
        WHITE,
        600,
    );
    ui.text(
        286.,
        433.,
        379.,
        22.,
        "История сохранится. Настройки Windows не изменятся.",
        11.8,
        GREY,
        400,
    );
    icon(
        ui,
        "space:clear",
        692.,
        418.,
        "\u{e74d}",
        "Очистить набор",
        RED,
    );
}
