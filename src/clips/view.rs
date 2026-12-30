use super::{Clips, Confirm, Filter, PAGE, SEARCH};
use crate::{
    i18n::pick,
    ui::{CARD, GREY, INK, Ui, WHITE},
};

const WARNING: u32 = 0xffffa4ab;
const TINT: u32 = 0x12ffffff;

pub(super) fn draw(clips: &Clips, ui: &mut Ui, enabled: bool) {
    let title = pick("Буфер обмена", "Clipboard", "剪贴板");
    crate::views::header(ui, title, "clips:back");
    if let Some(action) = clips.confirm {
        confirmation(ui, action);
        return;
    }
    let (label, glyph, tip) = if enabled {
        (
            pick("Пауза", "Pause", "暂停"),
            "\u{e769}",
            pick(
                "Остановить сбор новых записей",
                "Pause new entries",
                "暂停记录新内容",
            ),
        )
    } else {
        (
            pick("Продолжить", "Resume", "继续"),
            "\u{e768}",
            pick(
                "Записывать новые копии текста",
                "Resume text history",
                "继续记录新文本",
            ),
        )
    };
    let x = ui.width - 163.;
    ui.rect(
        x,
        2.,
        120.,
        32.,
        16.,
        if enabled { CARD } else { ui.accent },
    );
    ui.button("clips:pause", x, 2., 120., 32., 16., tip);
    let ink = if enabled { WHITE } else { INK };
    ui.icon(x + 6., 2., 27., 32., glyph, 12., ink);
    ui.raw_center(x + 30., 2., 84., 32., label, 12., ink, 600);
    search(clips, ui);
    filters(clips, ui);
    if clips.ids.is_empty() {
        empty(clips, ui, enabled);
    } else {
        for (i, &id) in clips
            .ids
            .iter()
            .enumerate()
            .skip(clips.page() * PAGE)
            .take(PAGE)
        {
            if let Some(row) = clips.history.get(id) {
                item(
                    ui,
                    140. + 62. * (i % PAGE) as f32,
                    id,
                    &row.text,
                    clips.history.pinned(id),
                    clips.cursor == i,
                );
            }
        }
    }
    footer(clips, ui, enabled);
}

fn search(clips: &Clips, ui: &mut Ui) {
    let w = ui.width;
    let active = ui.focus == SEARCH;
    ui.rect(0., 44., w, 40., 14., CARD);
    ui.icon(
        3.,
        44.,
        36.,
        40.,
        "\u{e721}",
        16.,
        if active { ui.accent } else { GREY },
    );
    let has_query = !clips.query.is_empty();
    let end = if has_query { 44. } else { 14. };
    ui.field(
        SEARCH,
        40.,
        46.,
        w - end - 40.,
        36.,
        &clips.query,
        pick("Поиск по тексту", "Search text", "搜索文本"),
        false,
    );
    if has_query {
        ui.button(
            "clips:reset",
            w - 39.,
            47.,
            34.,
            34.,
            14.,
            pick("Очистить поиск", "Clear search", "清空搜索"),
        );
        ui.icon(w - 39., 47., 34., 34., "\u{e8bb}", 11., GREY);
    }
}

fn filters(clips: &Clips, ui: &mut Ui) {
    let tabs = [
        (
            Filter::All,
            "clips:tab:all",
            pick("Все", "All", "全部"),
            94.,
        ),
        (
            Filter::Recent,
            "clips:tab:recent",
            pick("Недавние", "Recent", "最近"),
            147.,
        ),
        (
            Filter::Pins,
            "clips:tab:pins",
            pick("Закреплено", "Pinned", "已固定"),
            167.,
        ),
    ];
    let mut x = 4.;
    ui.rect(0., 92., ui.width, 38., 14., CARD);
    for (filter, id, label, width) in tabs {
        let selected = clips.filter == filter;
        if selected {
            ui.rect(x, 96., width, 30., 11., ui.accent);
        }
        ui.button(id, x, 96., width, 30., 11., label);
        ui.raw_center(
            x,
            96.,
            width,
            30.,
            &format!("{}  {}", label, clips.history.count(filter)),
            13.,
            if selected { INK } else { WHITE },
            600,
        );
        x += width;
    }
}

// Keep formatting intact in memory and on copy. Only a short, single-line
// preview is sent to the text renderer. Never put content in IDs or tooltips.
fn preview(text: &str) -> String {
    let mut words = text.split_whitespace();
    let mut shown = String::new();
    let mut left = 96;
    for word in &mut words {
        if !shown.is_empty() {
            shown.push(' ');
        }
        for c in word.chars() {
            if left == 0 {
                shown.push('…');
                return shown;
            }
            if !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                shown.push(c);
                left -= 1;
            }
        }
    }
    shown
}

fn length(n: usize) -> String {
    let ru = match (n % 100, n % 10) {
        (11..=14, _) => "символов",
        (_, 1) => "символ",
        (_, 2..=4) => "символа",
        _ => "символов",
    };
    let en = if n == 1 { "character" } else { "characters" };
    format!("{n} {}", pick(ru, en, "个字符"))
}

fn item(ui: &mut Ui, y: f32, id: u64, text: &str, pinned: bool, selected: bool) {
    let w = ui.width;
    let body = w - 87.;
    let copy = format!("clips:copy:{id}");
    let hovered = ui.hover == copy;
    let fill = if hovered || selected {
        (ui.accent & 0x00ff_ffff) | 0x2400_0000
    } else {
        CARD
    };
    ui.rect(0., y, w, 56., 15., fill);
    ui.button(
        &copy,
        0.,
        y,
        body,
        56.,
        15.,
        pick("Скопировать · Enter", "Copy · Enter", "复制 · Enter"),
    );
    if selected {
        ui.rect(4., y + 16., 3., 24., 1.5, ui.accent);
    }
    ui.raw_text(
        16.,
        y + 5.,
        body - 22.,
        24.,
        &preview(text),
        14.,
        WHITE,
        500,
    );
    let info = if hovered {
        pick("Скопировать · Enter", "Copy · Enter", "复制 · Enter").into()
    } else {
        length(text.chars().count())
    };
    ui.raw_text(16., y + 28., body - 22., 21., &info, 11.5, GREY, 400);
    let pin = format!("clips:pin:{id}");
    let delete = format!("clips:delete:{id}");
    let x = w - 84.;
    let tip = if pinned {
        pick("Открепить · Ctrl+P", "Unpin · Ctrl+P", "取消固定 · Ctrl+P")
    } else {
        pick("Закрепить · Ctrl+P", "Pin · Ctrl+P", "固定 · Ctrl+P")
    };
    if pinned {
        ui.rect(x, y + 9., 38., 38., 14., TINT);
    }
    ui.button(&pin, x, y + 9., 38., 38., 14., tip);
    let glyph = if pinned && ui.hover == pin {
        "\u{e77a}"
    } else {
        "\u{e718}"
    };
    ui.icon(
        x,
        y + 9.,
        38.,
        38.,
        glyph,
        15.,
        if pinned { ui.accent } else { GREY },
    );
    let x = w - 43.;
    ui.button(
        &delete,
        x,
        y + 9.,
        38.,
        38.,
        14.,
        pick("Удалить · Ctrl+D", "Delete · Ctrl+D", "删除 · Ctrl+D"),
    );
    ui.icon(
        x,
        y + 9.,
        38.,
        38.,
        "\u{e74d}",
        14.,
        if ui.hover == delete { WARNING } else { GREY },
    );
}

fn empty(clips: &Clips, ui: &mut Ui, enabled: bool) {
    let (glyph, title, hint) = if !clips.query.is_empty() {
        (
            "\u{e721}",
            pick("Совпадений нет", "No matches", "没有匹配项"),
            pick(
                "Измените запрос или выберите «Все»",
                "Try another search or choose All",
                "请更改搜索词或选择“全部”",
            ),
        )
    } else if clips.filter == Filter::Pins {
        (
            "\u{e718}",
            pick(
                "Нет закреплённых записей",
                "Nothing pinned yet",
                "还没有固定内容",
            ),
            pick(
                "Нажмите на булавку рядом с текстом",
                "Use the pin next to a text item",
                "点击文本旁的图钉即可固定",
            ),
        )
    } else if !enabled {
        (
            "\u{e769}",
            pick("История на паузе", "History paused", "历史记录已暂停"),
            pick(
                "Нажмите «Продолжить», чтобы собирать текст",
                "Select Resume to collect new text",
                "点击“继续”以记录新文本",
            ),
        )
    } else {
        (
            "\u{e8c8}",
            pick("Скопируйте текст", "Copy some text", "请复制文本"),
            pick(
                "Новые записи появятся здесь",
                "New entries will appear here",
                "新复制的内容将显示在这里",
            ),
        )
    };
    let w = ui.width;
    ui.rect(0., 140., w, 304., 17., CARD);
    ui.rect(w * 0.5 - 29., 222., 58., 58., 20., TINT);
    ui.icon(0., 222., w, 58., glyph, 25., ui.accent);
    ui.raw_center(5., 290., w - 10., 28., title, 17., WHITE, 600);
    ui.raw_center(5., 320., w - 10., 25., hint, 13., GREY, 400);
}

fn footer(clips: &Clips, ui: &mut Ui, enabled: bool) {
    let w = ui.width;
    if let Some(action) = clips.clear_choice() {
        let label = if action == Confirm::Pins {
            pick(
                "Удалить закреплённые",
                "Clear pinned items",
                "清空已固定内容",
            )
        } else {
            pick("Очистить недавние", "Clear recent items", "清空最近记录")
        };
        ui.rect(0., 454., 196., 34., 13., CARD);
        ui.button("clips:clear", 0., 454., 196., 34., 13., label);
        ui.icon(4., 454., 32., 34., "\u{e74d}", 13., GREY);
        ui.raw_text(37., 454., 156., 34., label, 12.5, WHITE, 500);
    } else {
        ui.raw_text(4., 454., 194., 34., "Ctrl + Alt + V", 12.5, GREY, 500);
    }
    let pages = clips.ids.len().div_ceil(PAGE);
    if pages > 1 {
        let page = clips.page();
        for (id, x, glyph, tip, on) in [
            (
                "clips:prev",
                w - 134.,
                "\u{e76b}",
                pick("Назад", "Previous", "上一页"),
                page > 0,
            ),
            (
                "clips:next",
                w - 34.,
                "\u{e76c}",
                pick("Далее", "Next", "下一页"),
                page + 1 < pages,
            ),
        ] {
            if on {
                ui.button(id, x, 454., 34., 34., 12., tip);
            }
            ui.icon(
                x,
                454.,
                34.,
                34.,
                glyph,
                13.,
                if on { WHITE } else { 0x66ffffff },
            );
        }
        ui.raw_center(
            w - 100.,
            454.,
            66.,
            34.,
            &format!("{} / {pages}", page + 1),
            13.,
            WHITE,
            500,
        );
    }
    let (message, ink) = if !clips.storage_ok {
        (
            pick(
                "Не удалось открыть закреплённые записи",
                "Couldn’t open pinned items",
                "无法读取已固定内容",
            ),
            WARNING,
        )
    } else if !enabled {
        (
            pick(
                "На паузе. Новые копии не добавляются",
                "Paused. New copies won’t be collected",
                "已暂停，不会记录新复制的内容",
            ),
            ui.accent,
        )
    } else {
        (
            pick(
                "После выхода останутся только закреплённые записи",
                "Only pinned items stay after you quit",
                "退出后仅保留已固定内容",
            ),
            GREY,
        )
    };
    ui.raw_text(4., 494., w - 8., 20., message, 12., ink, 500);
    let hint = if clips.storage_ok {
        pick(
            "До 16 КБ на запись · Ctrl+F для поиска",
            "Up to 16 KB per item · Ctrl+F to search",
            "每项最多 16 KB · Ctrl+F 搜索",
        )
    } else {
        pick(
            "Откройте меню снова. Файл останется без изменений",
            "Reopen this menu to retry. The file is unchanged",
            "请重新打开菜单重试，文件未更改",
        )
    };
    ui.raw_text(4., 514., w - 8., 20., hint, 12., GREY, 400);
}

fn confirmation(ui: &mut Ui, action: Confirm) {
    let (title, hint) = match action {
        Confirm::Recent => (
            pick(
                "Очистить недавние записи?",
                "Clear recent items?",
                "清空最近记录？",
            ),
            pick(
                "Закреплённые записи останутся",
                "Your pinned items will stay",
                "已固定的内容将保留",
            ),
        ),
        Confirm::Pins => (
            pick(
                "Удалить все закреплённые записи?",
                "Delete all pinned items?",
                "删除所有已固定内容？",
            ),
            pick(
                "Недавние записи останутся",
                "Your recent items will stay",
                "最近记录将保留",
            ),
        ),
        Confirm::Delete(_) => (
            pick(
                "Удалить закреплённую запись?",
                "Delete this pinned item?",
                "删除这条已固定的内容？",
            ),
            pick(
                "Восстановить её не получится",
                "This can’t be undone",
                "此操作无法撤销",
            ),
        ),
    };
    let w = ui.width;
    ui.rect(0., 138., w, 260., 20., CARD);
    ui.icon(0., 157., w, 48., "\u{e74d}", 27., WARNING);
    ui.raw_center(8., 208., w - 16., 32., title, 18., WHITE, 600);
    ui.raw_center(8., 246., w - 16., 24., hint, 13., GREY, 500);
    ui.raw_center(
        8.,
        270.,
        w - 16.,
        24.,
        pick(
            "Буфер Windows не изменится",
            "The Windows clipboard won’t change",
            "不会更改 Windows 剪贴板",
        ),
        13.,
        GREY,
        400,
    );
    let width = (w - 44.) * 0.5;
    for (id, x, label, fill, ink) in [
        (
            "clips:cancel",
            16.,
            pick("Отмена", "Cancel", "取消"),
            TINT,
            WHITE,
        ),
        (
            "clips:confirm",
            w - 16. - width,
            pick("Удалить", "Delete", "删除"),
            WARNING,
            INK,
        ),
    ] {
        ui.rect(x, 314., width, 43., 15., fill);
        ui.button(id, x, 314., width, 43., 15., label);
        ui.raw_center(x, 314., width, 43., label, 14., ink, 600);
    }
    ui.raw_center(
        4.,
        362.,
        w - 8.,
        22.,
        pick(
            "Esc отменяет · Ctrl+Enter удаляет",
            "Esc to cancel · Ctrl+Enter to delete",
            "Esc 取消 · Ctrl+Enter 删除",
        ),
        11.5,
        GREY,
        400,
    );
}
