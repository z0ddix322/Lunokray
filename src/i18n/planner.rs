//! Calendar and clock labels use Monday-first weeks in all three languages.
//! Locale only affects display. Saved calendar dates stay ISO 8601.
use super::{Language, language, pick};
use chrono::{Datelike, NaiveDate as Date};

const DAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const WEEK: [&str; 7] = [
    "Понедельник",
    "Вторник",
    "Среда",
    "Четверг",
    "Пятница",
    "Суббота",
    "Воскресенье",
];
const MONTH: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];
const GEN: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];
const EN_WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const ZH_WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

pub(crate) fn weekdays() -> [&'static str; 7] {
    pick(DAYS, EN_WEEKDAYS, ZH_WEEKDAYS)
}

pub(crate) fn date_pattern() -> &'static str {
    pick("%d.%m", "%m/%d", "%m/%d")
}

#[derive(Clone, Copy)]
pub(crate) enum DateStyle {
    Bar,
    Hub,
    Clock,
    Heading,
    Month,
    Full,
    MonthDay,
}

fn render(d: Date, style: DateStyle, lang: Language) -> String {
    use DateStyle::*;
    let i = d.weekday().num_days_from_monday() as usize;
    let m = d.month0() as usize;
    let (year, month, day) = (d.year(), d.month(), d.day());
    match lang {
        Language::English => match style {
            Bar => format!("{} {day}", EN_WEEKDAYS[i]),
            Hub | Clock => d.format("%a, %b %-d").to_string(),
            Heading => d.format("%A, %B %-d").to_string(),
            Month => d.format("%B %Y").to_string(),
            Full => d.format("%B %-d, %Y").to_string(),
            MonthDay => d.format("%B %-d").to_string(),
        },
        Language::Chinese => match style {
            Bar => format!("{}{day}", ZH_WEEKDAYS[i]),
            Hub | Clock => format!("{month}月{day}日 {}", ZH_WEEKDAYS[i]),
            Heading => format!("{month}月{day}日 星期{}", &ZH_WEEKDAYS[i]["周".len()..]),
            Month => format!("{year}年{month}月"),
            Full => format!("{year}年{month}月{day}日"),
            MonthDay => format!("{month}月{day}日"),
        },
        Language::Russian | Language::System => match style {
            Bar => format!("{} {day}", DAYS[i].to_lowercase()),
            Hub => format!("{} {day} {}", DAYS[i].to_lowercase(), GEN[m]),
            Clock => format!("{}, {day} {}", DAYS[i], GEN[m]),
            Heading => format!("{}, {day} {}", WEEK[i], GEN[m]),
            Month => format!("{} {year}", MONTH[m]),
            Full => format!("{day} {} {year}", GEN[m]),
            MonthDay => format!("{day} {}", GEN[m]),
        },
    }
}

pub(crate) fn date_text(d: Date, style: DateStyle) -> String {
    render(d, style, language())
}
pub(crate) fn bar_day(d: Date) -> String {
    date_text(d, DateStyle::Bar)
}
pub(crate) fn compact_date(d: Date) -> String {
    date_text(d, DateStyle::Hub)
}
pub(crate) fn full_date(d: Date) -> String {
    date_text(d, DateStyle::Full)
}

// The text layout in small cards uses approximate half-width columns.
pub(crate) fn columns(c: char) -> usize {
    match c {
        '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff01}'..='\u{ff60}'
        | '\u{20000}'..='\u{323af}' => 2,
        _ => 1,
    }
}

pub(super) fn lookup(s: &str) -> Option<(&'static str, &'static str)> {
    Some(match s {
        "Ошибка чтения ежедневника. Сохранение отключено." => {
            (
                "Couldn’t read the planner. Saving is disabled.",
                "无法读取计划数据，已停用保存功能。",
            )
        }
        "Не удалось сохранить данные ежедневника" => {
            ("Couldn’t save planner data", "无法保存计划数据")
        }
        "Планировщик восстановлен из резервной копии" => {
            ("Planner restored from backup", "已从备份恢复计划数据")
        }
        "Ошибка чтения" => ("Read error", "读取失败"),
        "Ошибка записи" => ("Write error", "写入失败"),
        "Сохранение…" => ("Saving…", "正在保存…"),
        "Сохранено" => ("Saved", "已保存"),
        "Таймер завершён" => ("Time’s up", "计时结束"),
        "Укажите время от 00:00 до 23:59" => (
            "Enter a time from 00:00 to 23:59",
            "请输入 00:00 到 23:59 之间的时间",
        ),
        "Введите название дела" => ("Enter a task name", "请输入任务名称"),
        "Укажите один день для напоминания" => (
            "Choose just one day for the reminder",
            "请只指定一个提醒日期",
        ),
        "Сегодня" => ("Today", "今天"),
        "Предыдущий месяц" => ("Previous month", "上个月"),
        "Следующий месяц" => ("Next month", "下个月"),
        "Цвет дела" => ("Task color", "任务颜色"),
        "Стоматолог завтра 15:00" => {
            ("Dentist tomorrow at 15:00", "明天 15:00 看牙")
        }
        "Напоминать в указанное время" => {
            ("Remind me at the set time", "在指定时间提醒我")
        }
        "Включить напоминание" => ("Turn on reminder", "开启提醒"),
        "Сохранить · Enter" => ("Save · Enter", "保存 · Enter"),
        "Редактирование дела" => ("Editing task", "正在编辑任务"),
        "Всё выполнено" => ("All tasks complete", "已全部完成"),
        "Отменить правку" => ("Cancel edit", "取消编辑"),
        "Вернуть удалённое дело" => ("Undo task deletion", "恢复已删除的任务"),
        "Свернуть" => ("Collapse", "收起"),
        "День свободен" => ("Nothing planned", "当天暂无安排"),
        "Добавьте дело и укажите время,\nчтобы получить напоминание." => {
            (
                "Add a task and set a time\nto get a reminder.",
                "添加任务并设置时间，\n即可收到提醒。",
            )
        }
        "Добавить дело" => ("Add task", "添加任务"),
        "Вернуть в работу" => ("Mark as incomplete", "标为未完成"),
        "Завершить дело" => ("Mark as complete", "标为已完成"),
        "Отменить напоминание" => ("Cancel reminder", "取消提醒"),
        "Изменить напоминание" => ("Edit reminder", "编辑提醒"),
        "Удалить дело" => ("Delete task", "删除任务"),
        "Часы и таймер" => ("Clock and timer", "时钟和计时器"),
        "Таймер" => ("Timer", "计时器"),
        "Заметки" => ("Notes", "笔记"),
        "Калькулятор" => ("Calculator", "计算器"),
        "Календарь" => ("Calendar", "日历"),
        "Все заметки" => ("All notes", "全部笔记"),
        "Избранное" => ("Favorites", "收藏夹"),
        "Корзина" => ("Trash", "回收站"),
        "Папки" => ("Folders", "文件夹"),
        "Убрать пустую папку" => ("Remove empty folder", "删除空文件夹"),
        "Папка" => ("Folder", "文件夹"),
        "Создать папку" => ("Create folder", "创建文件夹"),
        "Отмена" => ("Cancel", "取消"),
        "Новая папка" => ("New folder", "新建文件夹"),
        "Поиск · Ctrl+F" => ("Search · Ctrl+F", "搜索 · Ctrl+F"),
        "Найти заметку" => ("Find a note", "查找笔记"),
        "Новая заметка · Ctrl+N" => ("New note · Ctrl+N", "新建笔记 · Ctrl+N"),
        "Ничего не найдено" => ("No results", "未找到结果"),
        "Пока нет заметок" => ("No notes yet", "暂无笔记"),
        "Нет избранных" => ("No favorites", "暂无收藏"),
        "Корзина пуста" => ("Trash is empty", "回收站为空"),
        "Папка пуста" => ("Folder is empty", "文件夹为空"),
        "Без названия" => ("Untitled", "无标题"),
        "Заметка" => ("Note", "笔记"),
        "Без папки" => ("No folder", "未分类"),
        "Переместить в папку" => ("Move to folder", "移动到文件夹"),
        "Убрать из избранного" => ("Remove from favorites", "取消收藏"),
        "В избранное" => ("Add to favorites", "添加到收藏夹"),
        "Скопировать заметку" => ("Copy note", "复制笔记"),
        "Начните писать…" => ("Start typing…", "开始输入…"),
        "Выберите удалённую заметку" => {
            ("Select a deleted note", "请选择已删除的笔记")
        }
        "Ошибка чтения ежедневника" => {
            ("Couldn’t read the planner", "无法读取计划数据")
        }
        "Измените запрос или создайте заметку" => (
            "Try a different search or create a note",
            "请更改搜索条件或新建笔记",
        ),
        "Вставить или отметить пункт · Ctrl+L" => (
            "Insert or check an item · Ctrl+L",
            "插入或勾选一项 · Ctrl+L",
        ),
        "Удалить навсегда?" => ("Delete permanently?", "永久删除？"),
        "Вернуть" => ("Restore", "还原"),
        "Удалить навсегда" => ("Delete permanently", "永久删除"),
        "Переместить в корзину" => ("Move to trash", "移到回收站"),
        "Доброй ночи" => ("Good night", "夜深了"),
        "Доброе утро" => ("Good morning", "早上好"),
        "Добрый день" => ("Good afternoon", "下午好"),
        "Добрый вечер" => ("Good evening", "晚上好"),
        "Секундомер" => ("Stopwatch", "秒表"),
        "Выключить звук таймера и напоминаний" => {
            ("Mute timer and reminders", "将计时器和提醒设为静音")
        }
        "Включить звук таймера и напоминаний" => {
            ("Unmute timer and reminders", "开启计时器和提醒声音")
        }
        "Длительность" => ("Duration", "时长"),
        "Идёт отсчёт" => ("Counting down", "正在倒计时"),
        "Пауза" => ("Pause", "暂停"),
        "Осталось" => ("Remaining", "剩余时间"),
        "Время вышло" => ("Time’s up", "时间到"),
        "мм:сс" => ("mm:ss", "分:秒"),
        "чч:мм:сс или мм:сс" => ("hh:mm:ss or mm:ss", "时:分:秒或分:秒"),
        "мин : сек, сотые" => ("min : sec.xx", "分 : 秒.百分秒"),
        "Задать время" => ("Set time", "设置时间"),
        "Изменить время" => ("Change time", "更改时间"),
        "Продолжить" => ("Resume", "继续"),
        "Старт" => ("Start", "开始"),
        "Сброс" => ("Reset", "重置"),
        "Круг" => ("Lap", "计次"),
        "+1 мин" => ("+1 min", "+1 分钟"),
        "Для отсечки нажмите «Круг»" => {
            ("Select Lap to record a split", "点击“计次”记录分段时间")
        }
        "Завтра" => ("Tomorrow", "明天"),
        "Со звуком" => ("Sound on", "有声"),
        "Без звука" => ("Muted", "静音"),
        "Открыть календарь" => ("Open calendar", "打开日历"),
        "Задайте время от 00:01 до 99:59:59" => (
            "Set a duration from 00:01 to 99:59:59",
            "请设置 00:01 到 99:59:59 之间的时长",
        ),
        "Проверьте выражение" => ("Check the expression", "请检查表达式"),
        "История" => ("History", "历史记录"),
        "Скопировать результат · Ctrl+C" => {
            ("Copy result · Ctrl+C", "复制结果 · Ctrl+C")
        }
        "История пуста" => ("No history yet", "暂无历史记录"),
        "Результаты появятся после нажатия «=»." => (
            "Press “=” to save a result here.",
            "按“=”后，结果会显示在这里。",
        ),
        "Стереть · Backspace" => ("Backspace", "退格 · Backspace"),
        "Очистить · Delete" => ("Clear · Delete", "清除 · Delete"),
        "Вставьте числовое выражение" => {
            ("Paste a numerical expression", "请粘贴算式")
        }
        "Новое уведомление" => ("New notification", "新通知"),
        "Прогулка в парке в 18:30" => {
            ("Walk in the park at 18:30", "18:30 去公园散步")
        }
        "Уведомление" => ("Notification", "通知"),
        "Убрать из «Лунокрая»" => ("Dismiss in Lunokray", "从 Lunokray 中移除"),
        "Уведомления" => ("Notifications", "通知"),
        "Источники и баннеры" => ("Sources and banners", "来源和横幅"),
        "Закрыть" => ("Close", "关闭"),
        "Пример уведомлений" => ("Sample notifications", "通知示例"),
        "Лунокрай и Windows" => ("Lunokray and Windows", "Lunokray 和 Windows"),
        "Проверка доступа Windows…" => {
            ("Checking Windows access…", "正在检查 Windows 权限…")
        }
        "Лунокрай  ·  Подключить Windows" => {
            ("Lunokray  ·  Connect Windows", "Lunokray  ·  连接 Windows")
        }
        "Управление источниками" => ("Manage sources", "管理来源"),
        "Перелистнуть" => ("Change page", "翻页"),
        "Здесь пока пусто" => ("No notifications yet", "暂无通知"),
        "Здесь появятся сигналы таймера" => (
            "Timer alerts and calendar reminders",
            "计时器提醒和日历提醒",
        ),
        "и напоминания календаря." => ("will appear here.", "会显示在这里。"),
        "Показать сообщение" => ("View message", "查看消息"),
        "Открыть в «Лунокрае»" => ("Open in Lunokray", "在 Lunokray 中打开"),
        "Убрать только из «Лунокрая»" => {
            ("Dismiss only in Lunokray", "仅从 Lunokray 中移除")
        }
        "Источники" => ("Sources", "来源"),
        "Убрать из ленты?" => ("Clear this list?", "清空列表？"),
        "Очистить ленту" => ("Clear list", "清空列表"),
        "Показывать всплывающие баннеры «Лунокрая»" => (
            "Show Lunokray notification banners",
            "显示 Lunokray 通知横幅",
        ),
        "Баннеры «Лунокрая»" => ("Lunokray banners", "Lunokray 横幅"),
        "Таймер, напоминания и новые события" => {
            ("Timer, reminders and new events", "计时器、提醒和新事件")
        }
        "Уведомления Windows" => ("Windows notifications", "Windows 通知"),
        "Windows может открыть доступ к тексту" => (
            "Windows can allow access to notification text",
            "Windows 可授权读取所有应用",
        ),
        "уведомлений всех приложений. До 32 записей" => (
            "from all apps. Up to 32 entries stay in memory.",
            "的通知内容。最多保留 32 条通知，",
        ),
        "хранятся в памяти. На диск ничего не пишется." => {
            ("Nothing is written to disk.", "仅存于内存，不写入磁盘。")
        }
        "В баннере будет только название приложения." => (
            "The banner shows only the app name.",
            "横幅只显示应用名称。",
        ),
        "В режиме проверки доступ не запрашивается" => (
            "Preview mode won’t request access",
            "预览模式下不会请求权限",
        ),
        "Сейчас отображаются события «Лунокрая»" => {
            ("Showing Lunokray events only", "当前仅显示 Lunokray 事件")
        }
        "Ожидаем ответ Windows…" => {
            ("Waiting for Windows…", "正在等待 Windows 响应…")
        }
        "Нет разрешения. Проверьте конфиденциальность" => (
            "Access denied. Check privacy settings.",
            "权限被拒绝，请检查隐私设置。",
        ),
        "Windows не предоставила доступ этой установке" => (
            "Windows didn’t grant access to this installation",
            "Windows 未向当前安装授予权限",
        ),
        "Подключено  ·  Отключение удалит местные копии" => {
            (
                "Connected  ·  Disconnecting clears local copies",
                "已连接  ·  断开连接会删除本地副本",
            )
        }
        "Windows временно недоступна. Повторим позже" => (
            "Windows unavailable. We’ll retry later.",
            "Windows 暂时不可用，稍后将重试。",
        ),
        "Отключить и убрать из ленты" => (
            "Disconnect and clear Windows notifications",
            "断开连接并移除列表中的 Windows 通知",
        ),
        "Запросить доступ у Windows" => {
            ("Request access from Windows", "向 Windows 请求权限")
        }
        "Разрешения" => ("Permissions", "权限"),
        "Баннеры Windows" => ("Windows banners", "Windows 横幅"),
        "Системная история и настройки сохраняются" => (
            "Windows history and settings stay unchanged",
            "Windows 的通知历史记录和设置不会更改",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use DateStyle::*;
    use Language::*;

    #[test]
    fn dates_keep_the_same_day_and_weekday() {
        let d = Date::from_ymd_opt(2026, 12, 31).unwrap();
        assert_eq!(render(d, Bar, Russian), "чт 31");
        assert_eq!(render(d, Hub, Russian), "чт 31 декабря");
        assert_eq!(render(d, Clock, Russian), "Чт, 31 декабря");
        assert_eq!(render(d, Bar, English), "Thu 31");
        assert_eq!(render(d, Full, English), "December 31, 2026");
        assert_eq!(render(d, Heading, English), "Thursday, December 31");
        assert_eq!(render(d, Heading, Chinese), "12月31日 星期四");
        assert_eq!(render(d, Month, Chinese), "2026年12月");
        let leap = Date::from_ymd_opt(2024, 2, 29).unwrap();
        assert_eq!(render(leap, Full, Chinese), "2024年2月29日");
        assert_eq!(render(leap, Month, English), "February 2024");
        assert_eq!(render(leap, Heading, Russian), "Четверг, 29 февраля");
    }
}
