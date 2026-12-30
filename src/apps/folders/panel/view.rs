use super::*;
use crate::{
    apps::{split_label, symbol},
    ui::INK,
};

fn accent(ui: &Ui, alpha: u32) -> u32 {
    (alpha << 24) | (ui.accent & 0x00ffffff)
}

fn header(ui: &mut Ui, label: &str, grid: bool) {
    let right = if grid { WIDTH - 80. } else { WIDTH - 42. };
    ui.raw_text(40., 1., right - 42., 35., label, 15., WHITE, 600);
    symbol(
        ui,
        "a:esc",
        (WIDTH - 33., 2.),
        31.,
        "\u{e711}",
        12.,
        "Закрыть",
    );
}

fn field(ui: &mut Ui, id: &str, y: f32, glyph: &str, text: &str, hint: &str) {
    let focused = ui.focus == id;
    ui.rect(
        3.,
        y,
        WIDTH - 6.,
        36.,
        11.,
        if focused {
            accent(ui, 0x33)
        } else {
            0x13ffffff
        },
    );
    if focused {
        ui.rect(13., y + 34., WIDTH - 26., 2., 1., ui.accent);
    }
    ui.icon(
        5.,
        y,
        34.,
        36.,
        glyph,
        14.,
        if focused { ui.accent } else { GREY },
    );
    let clear = id == FIND && !text.is_empty();
    let w = if clear { WIDTH - 82. } else { WIDTH - 52. };
    ui.field(id, 39., y + 2., w, 32., text, hint, false);
    if clear {
        symbol(
            ui,
            "a:folder:clear",
            (WIDTH - 37., y + 3.),
            30.,
            "\u{e711}",
            11.,
            "Очистить",
        );
    }
}

fn pages(ui: &mut Ui, y: f32, page: usize, total: usize) {
    if total < 2 {
        return;
    }
    let left = WIDTH - 120.;
    let right = WIDTH - 33.;
    if page > 0 {
        symbol(
            ui,
            PREV,
            (left, y),
            30.,
            "\u{e76b}",
            12.,
            pick("Назад", "Previous", "上一页"),
        );
    }
    ui.raw_center(
        left + 30.,
        y,
        right - left - 30.,
        30.,
        &format!("{} / {}", page + 1, total),
        11.5,
        GREY,
        500,
    );
    if page + 1 < total {
        symbol(
            ui,
            NEXT,
            (right, y),
            30.,
            "\u{e76c}",
            12.,
            pick("Далее", "Next", "下一页"),
        );
    }
}

fn mode(ui: &mut Ui, draft: &Draft) {
    ui.rect(3., 83., WIDTH - 6., 35., 11., 0x0effffff);
    for (popup, id, label, icon) in [
        (
            false,
            "a:folder:inline",
            pick("В строке Dock", "Inline in Dock", "在 Dock 内展开"),
            "\u{e8a9}",
        ),
        (
            true,
            "a:folder:popup",
            pick("В окне", "In a pop-up", "弹出视图"),
            "\u{e8a7}",
        ),
    ] {
        let w = (WIDTH - 14.) * 0.5;
        let x = if popup { WIDTH * 0.5 + 1. } else { 6. };
        let selected = draft.popup == popup;
        if selected {
            ui.rect(x, 86., w, 29., 9., accent(ui, 0x48));
        }
        let color = if selected { WHITE } else { GREY };
        ui.raw_button(id, x, 86., w, 29., 9., "");
        ui.icon(x + 7., 86., 22., 29., icon, 13., color);
        ui.raw_center(x + 23., 86., w - 32., 29., label, 12.5, color, 600);
    }
}

fn footer(ui: &mut Ui, draft: &Draft) {
    let n = draft.chosen.len();
    let text = if draft.confirm {
        pick(
            "Расформировать группу?",
            "Dissolve this group?",
            "要解散此分组吗？",
        )
        .to_owned()
    } else if n < 2 {
        pick(
            "Выберите от двух приложений",
            "Select at least two apps",
            "请至少选择两个应用",
        )
        .to_owned()
    } else {
        pick(
            format!("Выбрано  {n}"),
            format!("{n} selected"),
            format!("已选择 {n} 个应用"),
        )
    };
    ui.raw_text(
        9.,
        379.,
        218.,
        30.,
        &text,
        12.5,
        if draft.confirm { WHITE } else { GREY },
        500,
    );
    if !draft.confirm {
        pages(ui, 379., draft.page, draft.filtered.len().div_ceil(PAGE));
    }
    let left = if draft.confirm || draft.id.is_none() {
        ("a:folder:cancel", pick("Отмена", "Cancel", "取消"), WHITE)
    } else {
        (
            "a:folder:dissolve",
            pick("Расформировать", "Dissolve", "解散分组"),
            0xffffb1ac,
        )
    };
    let right = if draft.confirm {
        (
            "a:folder:confirm",
            pick("Расформировать", "Dissolve", "确认解散"),
            0xffffaca8,
        )
    } else if draft.id.is_some() {
        (
            "a:folder:save",
            pick("Сохранить", "Save", "保存"),
            ui.accent,
        )
    } else {
        (
            "a:folder:save",
            pick("Создать", "Create", "创建"),
            ui.accent,
        )
    };
    let w = (WIDTH - 16.) * 0.5;
    let x = WIDTH - w - 4.;
    ui.rect(4., 415., w, 38., 12., 0x15ffffff);
    ui.raw_button(left.0, 4., 415., w, 38., 12., "");
    ui.raw_center(4., 415., w, 38., left.1, 13., left.2, 600);
    let enabled = draft.confirm || draft.can_save();
    ui.rect(
        x,
        415.,
        w,
        38.,
        12.,
        if enabled { right.2 } else { 0x18ffffff },
    );
    if enabled {
        ui.raw_button(right.0, x, 415., w, 38., 12., "");
    }
    ui.raw_center(
        x,
        415.,
        w,
        38.,
        right.1,
        13.,
        if enabled { INK } else { GREY },
        650,
    );
}

impl Apps {
    pub(super) fn paint_grid(&self, ui: &mut Ui, grid: &Grid) {
        header(ui, &self.folders.title(grid.id), true);
        self.folder_tile(ui, grid.id, 19., 18., 25.);
        symbol(
            ui,
            "a:folder:edit",
            (WIDTH - 68., 2.),
            31.,
            "\u{e70f}",
            14.,
            pick("Изменить группу", "Edit group", "编辑分组"),
        );
        ui.line(5., 40., WIDTH - 5., 40., 1., 0x1affffff);
        let width = WIDTH / COLS as f32;
        for (i, app) in grid.visible().enumerate() {
            let x = (i % COLS) as f32 * width;
            let y = 44. + (i / COLS) as f32 * ROW;
            let name = self.label(app);
            if grid.cursor == Some(i + grid.page * GRID_PAGE) {
                ui.rect(x + 2., y, width - 4., ROW - 3., 13., accent(ui, 0x3c));
            }
            ui.raw_button(
                &format!("a:folder:open:{}", app_token(app)),
                x + 2.,
                y,
                width - 4.,
                ROW - 3.,
                13.,
                &name,
            );
            self.photo(ui, app, x + width * 0.5 - 16., y + 6., 32.);
            if let Some(g) = self.group(app)
                && !g.windows.is_empty()
            {
                let active = g.windows.iter().any(|w| w.handle == self.front);
                ui.rect(
                    x + width * 0.5 + 14.,
                    y + 32.,
                    6.,
                    6.,
                    3.,
                    if active { ui.accent } else { GREY },
                );
            }
            let (first, last) = split_label(&name);
            let one = last.is_empty();
            ui.raw_center(
                x + 3.,
                y + if one { 43. } else { 40. },
                width - 6.,
                if one { 21. } else { 15. },
                first,
                11.,
                WHITE,
                500,
            );
            if !one {
                ui.raw_center(x + 3., y + 54., width - 6., 15., last, 11., WHITE, 500);
            }
        }
        if grid.apps.len() > GRID_PAGE {
            let y = ui.height - 33.;
            let n = grid.apps.len();
            ui.raw_text(
                8.,
                y,
                180.,
                30.,
                &pick(
                    format!("Приложения  {n}"),
                    format!("Apps  {n}"),
                    format!("应用  {n}"),
                ),
                12.,
                GREY,
                500,
            );
            pages(ui, y, grid.page, n.div_ceil(GRID_PAGE));
        }
    }

    pub(super) fn paint_draft(&self, ui: &mut Ui, draft: &Draft) {
        let caption = if draft.id.is_some() {
            pick("Изменить группу", "Edit group", "编辑分组")
        } else {
            pick("Создать группу", "Create group", "创建分组")
        };
        header(ui, caption, false);
        if let Some(id) = draft.id {
            self.folder_tile(ui, id, 19., 18., 25.);
        } else {
            ui.icon(3., 0., 32., 36., "\u{e8f4}", 19., ui.accent);
        }
        field(
            ui,
            NAME,
            40.,
            "\u{e70f}",
            &draft.name,
            pick("Название группы", "Group name", "分组名称"),
        );
        mode(ui, draft);
        field(
            ui,
            FIND,
            125.,
            "\u{e721}",
            &draft.query,
            pick("Найти приложение", "Find an app", "搜索应用"),
        );
        for (row, index) in draft.visible().enumerate() {
            let choice = &draft.rows[index];
            let checked = draft.chosen.contains(&index);
            let y = 166. + row as f32 * 35.;
            if checked {
                ui.rect(3., y, WIDTH - 6., 33., 10., accent(ui, 0x21));
            }
            ui.raw_button(
                &format!("a:folder:check:{index}"),
                3.,
                y,
                WIDTH - 6.,
                33.,
                10.,
                &choice.label,
            );
            if let Some(app) = &choice.app {
                self.photo(ui, app, 11., y + 5.5, 22.);
            } else {
                ui.icon(11., y + 5.5, 22., 22., "\u{e783}", 16., GREY);
            }
            ui.raw_text(
                44.,
                y,
                WIDTH - 89.,
                33.,
                &choice.label,
                13.,
                if choice.app.is_some() { WHITE } else { GREY },
                500,
            );
            let x = WIDTH - 31.;
            ui.rect(
                x,
                y + 7.5,
                18.,
                18.,
                5.,
                if checked { ui.accent } else { 0x38ffffff },
            );
            if checked {
                ui.icon(x, y + 7.5, 18., 18., "\u{e73e}", 11.5, INK);
            } else {
                ui.rect(x + 1.4, y + 8.9, 15.2, 15.2, 4., 0xb3202129);
            }
        }
        if draft.filtered.is_empty() {
            ui.raw_center(
                5.,
                243.,
                WIDTH - 10.,
                38.,
                pick("Ничего не найдено", "No apps found", "未找到应用"),
                13.,
                GREY,
                500,
            );
        }
        if draft.confirm {
            ui.rect(0., 37., WIDTH, 340., 12., 0xf21a1b22);
            ui.hit("a:folder:lock", 0., 37., WIDTH, 340., "");
            ui.icon(0., 126., WIDTH, 62., "\u{e8b7}", 36., ui.accent);
            ui.raw_center(8., 198., WIDTH - 16., 40., &draft.name, 16., WHITE, 600);
            ui.raw_center(
                8.,
                239.,
                WIDTH - 16.,
                32.,
                pick(
                    "Закрепления и окна сохранятся",
                    "Pins and open windows will be kept",
                    "将保留固定的应用和已打开的窗口",
                ),
                13.,
                GREY,
                500,
            );
        }
        footer(ui, draft);
    }
}
