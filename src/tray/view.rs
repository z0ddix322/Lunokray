use super::{Item, Tray, hidden};
use crate::{
    i18n::pick,
    ui::{CARD, GREY, INK, Rect, Ui, WHITE},
};

fn count(n: usize) -> String {
    format!("{} {n}", pick("Скрыто", "Hidden", "已隐藏"))
}

pub(super) fn header(tray: &Tray, ui: &mut Ui) {
    let w = ui.width;
    let x = w - 178.;
    ui.text(
        2.,
        0.,
        x - 5.,
        34.,
        if tray.managing {
            pick("Видимость", "Visibility", "图标显示")
        } else {
            "Значки в трее"
        },
        18.,
        WHITE,
        600,
    );
    let hidden = tray.hidden_count();
    let caption = if tray.managing {
        pick("Готово", "Done", "完成").to_owned()
    } else if hidden == 0 {
        pick("Скрыть", "Hide icons", "隐藏图标").to_owned()
    } else {
        count(hidden)
    };
    let (fill, ink, tip) = if tray.managing {
        (
            ui.accent,
            INK,
            pick(
                "Вернуться к значкам · Esc",
                "Back to tray icons · Esc",
                "返回托盘图标 · Esc",
            ),
        )
    } else {
        (
            CARD,
            ui.accent,
            pick(
                "Скрыть или вернуть значки · Ctrl+H",
                "Hide or show icons · Ctrl+H",
                "隐藏或显示图标 · Ctrl+H",
            ),
        )
    };
    ui.rect(x, 2., 100., 30., 15., fill);
    ui.button("tray:manage", x, 2., 100., 30., 15., tip);
    ui.raw_center(x + 3., 2., 94., 30., &caption, 12.5, ink, 600);
    for (x, id, g, desc) in [
        (w - 72., "tray:refresh", "\u{e72c}", "Обновить"),
        (w - 34., "s:close", "\u{e8bb}", "Закрыть"),
    ] {
        ui.button(id, x, 0., 34., 34., 10., desc);
        ui.icon(x, 0., 34., 34., g, 15., GREY);
    }
}

pub(super) fn empty(tray: &Tray, ui: &mut Ui) {
    let w = ui.width;
    let hidden = tray.hidden_count() > 0;
    ui.rect(0., 46., w, 135., 17., CARD);
    let message = if !tray.ready {
        "Проверяем значки…"
    } else if !tray.managing && !tray.snapshot.is_empty() {
        pick(
            "Все значки скрыты",
            "All icons are hidden",
            "所有图标均已隐藏",
        )
    } else {
        "Нет доступных значков"
    };
    if hidden && tray.ready && !tray.managing {
        ui.center(8., 69., w - 16., 28., message, 14., WHITE, 600);
        let x = w * 0.5 - 82.;
        let text = pick("Управлять значками", "Manage icons", "管理图标");
        ui.rect(x, 108., 164., 34., 17., ui.accent);
        ui.button("tray:show", x, 108., 164., 34., 17., text);
        ui.raw_center(x, 108., 164., 34., text, 13., INK, 600);
    } else {
        ui.icon(0., 68., w, 36., "\u{e74c}", 24., ui.accent);
        ui.center(8., 112., w - 16., 28., message, 14., WHITE, 500);
    }
}

pub(super) fn tip(row: &Item, hidden: bool) -> &'static str {
    if row.token.is_none() && !row.live_unique {
        hidden::ambiguous()
    } else if hidden {
        pick("Показать значок", "Show icon", "显示图标")
    } else if row.token.is_none() {
        pick(
            "Скрыть до перезапуска приложения или Лунокрая",
            "Hide until this app or Lunokray restarts",
            "隐藏到此应用或 Lunokray 重新启动",
        )
    } else {
        pick("Скрыть значок", "Hide icon", "隐藏图标")
    }
}

pub(super) fn mark(ui: &mut Ui, tile: Rect, row: &Item, hidden: bool) {
    let x = tile.x + tile.w - 18.;
    let y = tile.y + 4.;
    if row.token.is_none() && row.live_unique {
        ui.icon(tile.x + 4., y, 14., 14., "\u{e823}", 10., GREY);
    }
    if row.token.is_none() && !row.live_unique {
        ui.icon(x, y, 14., 14., "\u{e72e}", 10., GREY);
    } else if hidden {
        ui.rect(x, y, 14., 14., 7., 0xff46464e);
        ui.rect(x + 3.5, y + 6., 7., 2., 1., WHITE);
    } else {
        ui.rect(x, y, 14., 14., 7., ui.accent);
        ui.line(x + 3.6, y + 7., x + 6., y + 9.5, 1.5, INK);
        ui.line(x + 6., y + 9.5, x + 10.6, y + 4.7, 1.5, INK);
    }
}

pub(super) fn management_footer(tray: &Tray, ui: &mut Ui, right: f32, active: Option<&Item>) {
    let count = tray.hidden_count();
    let start = if count > 0 {
        ui.rect(0., 185., 112., 28., 14., CARD);
        ui.button(
            "tray:restore",
            0.,
            185.,
            112.,
            28.,
            14.,
            pick(
                "Показать все, включая закрытые приложения · Ctrl+Shift+H",
                "Show all, including closed apps · Ctrl+Shift+H",
                "显示全部，包括已关闭的应用 · Ctrl+Shift+H",
            ),
        );
        ui.raw_center(
            0.,
            185.,
            112.,
            28.,
            pick("Показать все", "Show all", "全部显示"),
            12.,
            ui.accent,
            600,
        );
        120.
    } else {
        3.
    };
    let text = if active.is_some_and(|row| row.live_unique && row.token.is_none()) {
        pick("До перезапуска", "Until restart", "重启前有效").to_owned()
    } else if let Some(row) = active {
        row.name.clone()
    } else if !tray.temporary.is_empty() {
        format!(
            "{} {}",
            pick("Временно", "Temporary", "临时隐藏"),
            tray.temporary.len()
        )
    } else if count > 0 {
        self::count(count)
    } else {
        pick(
            "Нажмите на значок, чтобы скрыть его",
            "Select an icon to hide it",
            "点击图标将其隐藏",
        )
        .to_owned()
    };
    ui.raw_text(start, 184., right - start, 30., &text, 12., GREY, 400);
}
