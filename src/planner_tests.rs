use crate::{
    edit::Editor,
    graphics::Renderer,
    layout::Place,
    planner::{Planner, adjust_day, calculate, timed_task, today},
    ui::{Alarm, Cmd, Draw, Event, INK, Kind, Rect, Ui},
};
use chrono::{Local, NaiveDate as Date, NaiveTime, Utc};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        let id = SERIAL.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "Orbita-planner-fixture-{}-{}-{id}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn path(&self) -> &Path {
        &self.0
    }
    fn file(&self) -> PathBuf {
        self.0.join("planner.json")
    }
    fn data(&self) -> Value {
        serde_json::from_slice(&fs::read(self.file()).unwrap()).unwrap()
    }
    fn seed(&self) -> Value {
        // Synthetic legacy .NET records, including its 7-digit timestamp precision.
        let mut data = json!({
            "Todos": [
                {"Day":"2026-12-27","Title":"Тренировка","Time":"10:30:00","Color":0,"Done":true,"Remind":false,"Announced":false},
                {"Day":"2026-12-27","Title":"Купить подарки","Time":null,"Color":2,"Done":false,"Remind":false,"Announced":false},
                {"Day":"2026-12-27","Title":"Заехать в мастерскую","Time":"16:00:00","Color":3,"Done":false,"Remind":true,"Announced":false},
                {"Day":"2026-12-27","Title":"Прогулка","Time":"12:45:00","Color":1,"Done":false,"Remind":true,"Announced":false}
            ],
            "Notes": [
                {"Updated":"2026-12-27T11:09:02.9214341+03:00","Body":"Книжный клуб\nВстреча в понедельник","Folder":"Идеи","Star":true,"Deleted":false},
                {"Updated":"2026-12-27T11:09:02.9526729+03:00","Body":"☐ Заметка о путешествии\nВзять зонтик, присмотреть билеты на поезд.","Folder":"Идеи","Star":false,"Deleted":false}
            ],
            "Folders":["Идеи","Книги"],"Duration":2,"Remaining":0,"UntilUtc":null,"Chime":false
        });
        data["FutureFlags"] = json!({"Alpha":[17,42],"свойство":"данные"});
        data["Todos"][0]["Meta"] = json!({"color":"#233445"});
        data["Notes"][0]["Tags"] = json!(["личное", "A"]);
        fs::write(self.file(), serde_json::to_vec(&data).unwrap()).unwrap();
        data
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.0.parent() != Some(std::env::temp_dir().as_path()) {
            return;
        }
        for item in fs::read_dir(&self.0).unwrap().flatten() {
            if item
                .file_name()
                .to_string_lossy()
                .starts_with("planner.json")
                && item.path().is_file()
            {
                let _ = fs::remove_file(item.path());
            }
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn ev(p: &mut Planner, id: &str, kind: Kind) -> Vec<Cmd> {
    p.event(&Event {
        id: id.to_string(),
        x: 0.,
        y: 0.,
        kind,
    })
}
fn click(p: &mut Planner, id: &str) -> Vec<Cmd> {
    ev(p, id, Kind::Click)
}
fn change(p: &mut Planner, id: &str, s: &str) -> Vec<Cmd> {
    ev(p, id, Kind::Change(s.to_string()))
}
fn draw(p: &mut Planner, id: &str) -> Ui {
    let (w, h) = match id {
        "calendar" => (720., 442.),
        "notes" => (752., 456.),
        "clock" => (382., 482.),
        "calc" => (312., 460.),
        _ => panic!(),
    };
    let mut ui = Ui::new(w, h, 0xffb397f9);
    p.draw(&mut ui, id);
    let valid = |r: &Rect| {
        r.x >= -0.01
            && r.y >= -0.01
            && r.w > 0.
            && r.h > 0.
            && r.x + r.w <= w + 0.01
            && r.y + r.h <= h + 0.01
    };
    for hit in &ui.hits {
        assert!(hit.id.starts_with("p:"), "{}", hit.id);
        assert!(valid(&hit.rect), "{id} {} {:?}", hit.id, hit.rect);
    }
    for op in &ui.ops {
        match op {
            Draw::Box(r, ..)
            | Draw::Text(r, ..)
            | Draw::Art(r, ..)
            | Draw::AppIcon(r, ..)
            | Draw::Gradient(r, ..)
            | Draw::Field(r, ..) => assert!(valid(r), "{id} {r:?}"),
            Draw::Arc(x, y, rad, _, _, stroke, _) => assert!(valid(&Rect::new(
                x - rad - stroke / 2.,
                y - rad - stroke / 2.,
                2. * rad + stroke,
                2. * rad + stroke
            ))),
            _ => {}
        }
    }
    ui
}
fn has(ui: &Ui, text: &str) -> bool {
    ui.ops.iter().any(|op| match op {
        Draw::Text(_, s, ..) | Draw::Field(_, _, s, ..) => s.contains(text),
        _ => false,
    })
}
fn field(ui: &Ui, name: &str) -> String {
    ui.ops
        .iter()
        .find_map(|op| {
            if let Draw::Field(_, id, s, ..) = op {
                (id == name).then(|| s.clone())
            } else {
                None
            }
        })
        .unwrap()
}
fn render(p: &mut Planner, id: &str) {
    let ui = draw(p, id);
    let (w, h) = (ui.width + 32., ui.height + 32.);
    let place = Place {
        x: 0.,
        bottom: h,
        w,
        h,
        r: 26.,
        alpha: 1.,
    };
    let mut renderer = Renderer::new(w as i32, h as i32, 0, 0, 1.).unwrap();
    let layer = renderer.texture(ui, 16., &mut Editor::default()).unwrap();
    renderer.begin();
    renderer.backdrop(place, INK);
    renderer.composite(&layer.bmp, place, 1.).unwrap();
    renderer.finish().unwrap();
    let pixels = renderer.surface.pixels();
    assert!(pixels.iter().filter(|&&c| c > 155).count() > 10000);
}

#[test]
fn arithmetic() {
    for (s, want) in [
        ("15% от 249", "37,35"),
        ("15 % ОТ 250", "37,5"),
        ("15% of 250", "37,5"),
        ("２５０的１５％", "37,5"),
        ("１．５＋２", "3,5"),
        ("100+20%", "120"),
        ("200-5%", "190"),
        ("1,5 × (3,1 + 2,9)", "9"),
        ("1+2*3", "7"),
        ("−8÷(2+2)", "-2"),
        ("1 250,5 + 2,5", "1253"),
        ("2+3×4+5", "19"),
        ("(1+2)×3", "9"),
        ("0,1+0,2", "0,3"),
        ("1/3×3", "1"),
        ("1/3", "0,3333333333333333333333333333"),
        ("2/3", "0,6666666666666666666666666667"),
        ("-.25*4", "-1"),
        ("10/(-2)", "-5"),
        ("100/4%", "2500"),
    ] {
        assert_eq!(calculate(s).as_deref(), Some(want), "{s}");
    }
    for s in [
        "1/0",
        "",
        "----",
        "1+",
        "Фото",
        "1/(-1+1)",
        "1,5,6",
        "12 34",
        "1% от",
        "10 / 0.00000",
        "2^8",
        "данные:123",
    ] {
        assert_eq!(calculate(s), None, "{s}");
    }
    assert!(calculate(&"(".repeat(200)).is_none());
    assert!(calculate(&"9".repeat(90)).is_none());
    let mut seed = 42u64;
    let digits = "0123456789,.+-*/()%".as_bytes();
    for i in 1..9000 {
        let s: String = (0..i % 60)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                digits[((seed >> 32) as usize) % digits.len()] as char
            })
            .collect();
        let _ = calculate(&s);
    }
}
#[test]
fn import_existing_dotnet_schema() {
    let db = Fixture::new();
    let legacy = db.seed();
    let mut p = Planner::new(db.path());
    p.open("notes");
    assert!(has(&draw(&mut p, "notes"), "Книжный клуб"));
    click(&mut p, "p:note:0");
    change(
        &mut p,
        "p:edit",
        "Книжный клуб\nВстреча в понедельник\nНовая строка",
    );
    p.close();
    let next = db.data();
    assert_eq!(legacy["Todos"], next["Todos"]);
    assert_eq!(legacy["Folders"], next["Folders"]);
    assert_eq!(legacy["FutureFlags"], next["FutureFlags"]);
    assert_eq!(legacy["Notes"][0]["Tags"], next["Notes"][0]["Tags"]);
    assert_eq!(legacy["Notes"][1], next["Notes"][1]);
    assert!(
        next["Notes"][0]["Body"]
            .as_str()
            .unwrap()
            .ends_with("Новая строка")
    );
    let backup = fs::read(db.path().join("planner.json.bak")).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&backup).unwrap(), legacy);
    fs::write(db.file(), b"malformed").unwrap();
    let mut recovered = Planner::new(db.path());
    recovered.open("notes");
    assert!(has(&draw(&mut recovered, "notes"), "Книжный клуб"));
    click(&mut recovered, "p:note:0");
    change(&mut recovered, "p:edit", "Проверено");
    recovered.close();
    assert_eq!(db.data()["Notes"][0]["Body"], "Проверено");
    assert_eq!(
        fs::read(db.path().join("planner.json.bak")).unwrap(),
        backup
    );
    assert!(
        fs::read_dir(db.path())
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|s| s == "unreadable"))
    );
}
#[test]
fn malformed_data_kept() {
    let db = Fixture::new();
    fs::write(db.file(), b"{broken data}").unwrap();
    let mut p = Planner::new(db.path());
    p.open("notes");
    change(&mut p, "p:edit", "Проверка");
    p.close();
    assert_eq!(fs::read(db.file()).unwrap(), b"{broken data}");
}
#[test]
fn calendar_edits_navigation_undo() {
    let db = Fixture::new();
    let mut p = Planner::new(db.path());
    p.open("calendar");
    assert!(has(&draw(&mut p, "calendar"), "День свободен"));
    change(&mut p, "p:task", "Встреча 25:89");
    assert!(
        click(&mut p, "p:add")
            .iter()
            .any(|e| matches!(e, Cmd::Toast(_)))
    );
    assert_eq!(p.tasks_today(), 0);
    change(&mut p, "p:task", "Встреча 19:45");
    ev(&mut p, "p:task", Kind::Key(13, false, false));
    assert_eq!(p.tasks_today(), 1);
    assert_eq!(p.next_task(), "Встреча");
    click(&mut p, "p:done:0");
    assert_eq!(p.tasks_today(), 0);
    click(&mut p, "p:done:0");
    click(&mut p, "p:delete-task:0");
    assert_eq!(p.tasks_today(), 0);
    click(&mut p, "p:undo");
    assert_eq!(p.tasks_today(), 1);
    click(&mut p, "p:edit-task:0");
    change(&mut p, "p:task", "6:05 Завтрак");
    click(&mut p, "p:add");
    assert_eq!(p.next_task(), "Завтрак");
    let ui = draw(&mut p, "calendar");
    assert!(has(&ui, "06:05"));
    click(&mut p, "p:next");
    assert!(has(&draw(&mut p, "calendar"), "День свободен"));
    p.today();
    p.open("calendar");
    assert!(has(&draw(&mut p, "calendar"), "Завтрак"));
    for i in 0..15 {
        change(&mut p, "p:task", &format!("Дело {i}"));
        click(&mut p, "p:add");
    }
    ev(&mut p, "p:todos", Kind::Wheel(50));
    assert!(has(&draw(&mut p, "calendar"), "Завтрак"));
    for _ in 0..25 {
        click(&mut p, "p:next");
        draw(&mut p, "calendar");
    }
    p.close();
    let data = db.data();
    assert_eq!(data["Todos"][0]["Time"], "06:05:00");
    let again = Planner::new(db.path());
    assert_eq!(again.tasks_today(), 16);
}
#[test]
fn notes_lists_folders_search_trash() {
    let db = Fixture::new();
    let mut p = Planner::new(db.path());
    p.open("notes");
    click(&mut p, "p:new-folder");
    change(&mut p, "p:add-folder", "Идеи");
    click(&mut p, "p:make-folder");
    change(
        &mut p,
        "p:edit",
        "Первая строка\nВторая строка\nТретья строка",
    );
    p.event(&Event {
        id: "p:edit".into(),
        kind: Kind::Key(0x4c, true, false),
        x: "Первая строка\nВтор".len() as f32,
        y: 0.,
    });
    assert_eq!(
        field(&draw(&mut p, "notes"), "p:edit"),
        "Первая строка\n☐ Вторая строка\nТретья строка"
    );
    click(&mut p, "p:check");
    assert!(has(&draw(&mut p, "notes"), "☑ Вторая"));
    click(&mut p, "p:star");
    click(&mut p, "p:new");
    change(&mut p, "p:edit", "Тема заметки\nКупить книгу 🗺️");
    click(&mut p, "p:starred");
    assert!(has(&draw(&mut p, "notes"), "Первая строка"));
    click(&mut p, "p:all");
    change(&mut p, "p:search", "КНИГУ");
    assert!(has(&draw(&mut p, "notes"), "Тема заметки"));
    click(&mut p, "p:remove");
    click(&mut p, "p:trash");
    assert!(has(&draw(&mut p, "notes"), "Тема заметки"));
    click(&mut p, "p:restore");
    click(&mut p, "p:all");
    click(&mut p, "p:note:1");
    click(&mut p, "p:move");
    draw(&mut p, "notes");
    click(&mut p, "p:to:0");
    p.close();
    let data = db.data();
    assert_eq!(data["Notes"][1]["Folder"], "");
    assert_eq!(data["Notes"][0]["Folder"], "Идеи");
    assert_eq!(data["Notes"][1]["Body"], "Тема заметки\nКупить книгу 🗺️");
    p.open("notes");
    click(&mut p, "p:note:1");
    click(&mut p, "p:remove");
    click(&mut p, "p:trash");
    click(&mut p, "p:remove");
    assert!(has(&draw(&mut p, "notes"), "Удалить навсегда"));
    click(&mut p, "p:remove");
    assert!(has(&draw(&mut p, "notes"), "Корзина пуста"));
}
#[test]
fn localized_reminders_preserve_titles_and_date_boundaries() {
    let base = Date::from_ymd_opt(2026, 12, 31).unwrap();
    let selected = adjust_day(base, 7);
    for (s, title, offset) in [
        ("Dentist tomorrow at 15:00", "Dentist", 1),
        ("Today, AT 15:00 call", "call", 0),
        ("Call the day after tomorrow at 15:00", "Call", 2),
        ("Tomorrowland 15:00", "Tomorrowland", 7),
        ("明天15:00看牙", "看牙", 1),
        ("今天 15:00 开会", "开会", 0),
        ("明天，１５：００整理Ａ４文件", "整理Ａ４文件", 1),
        ("后天看牙15:00", "看牙", 2),
        ("看牙明天15:00", "看牙", 1),
        ("15:00看牙", "看牙", 7),
    ] {
        let expected = (
            title.to_owned(),
            NaiveTime::from_hms_opt(15, 0, 0),
            adjust_day(base, offset),
        );
        assert_eq!(
            timed_task(s, selected, base, false).unwrap(),
            expected,
            "{s}"
        );
    }
    for s in [
        "今天 明天 15:00 开会",
        "tomorrow 今天 15:00 meeting",
        "明天24:00看牙",
        "tomorrow at 15:00",
    ] {
        assert!(timed_task(s, selected, base, false).is_err(), "{s}");
    }
    for title in ["明天", "Tomorrow", "今天看牙", "明天１５：００会议"] {
        let text = format!("{title} 15:00");
        assert_eq!(
            timed_task(&text, selected, base, true).unwrap(),
            (
                title.to_owned(),
                NaiveTime::from_hms_opt(15, 0, 0),
                selected
            )
        );
    }
    for title in ["明天看牙", "Tomorrow", "Ａ４项目：今天", "何时见面"] {
        assert_eq!(
            timed_task(title, selected, base, false).unwrap(),
            (title.to_owned(), None, selected)
        );
    }
}

#[test]
fn relative_reminder_is_previewed_before_save_and_changes_selected_day() {
    let base = Date::from_ymd_opt(2026, 12, 31).unwrap();
    let selected = adjust_day(base, 7);
    for (s, title, offset) in [
        ("Стоматолог завтра 15:00", "Стоматолог", 1),
        ("ЗАВТРА, в 15:00 к врачу", "к врачу", 1),
        ("Продлить пропуск послезавтра 15:00", "Продлить пропуск", 2),
        ("Сегодня в 15:00 созвон", "созвон", 0),
        ("Завтрак 15:00", "Завтрак", 7),
    ] {
        let got = timed_task(s, selected, base, false).unwrap();
        assert_eq!(
            got,
            (
                title.to_owned(),
                NaiveTime::from_hms_opt(15, 0, 0),
                adjust_day(base, offset)
            )
        );
    }
    assert!(timed_task("Сегодня завтра 09:30 встреча", selected, base, false).is_err());
    assert!(timed_task("завтра в 15:00", selected, base, false).is_err());
    assert!(timed_task("завтра 24:10 встреча", selected, base, false).is_err());
    assert_eq!(
        timed_task("Фильм Завтра 14:30", selected, base, true).unwrap(),
        (
            "Фильм Завтра".into(),
            NaiveTime::from_hms_opt(14, 30, 0),
            selected
        )
    );
    assert_eq!(
        timed_task("Сделать завтра", selected, base, false).unwrap(),
        ("Сделать завтра".into(), None, selected)
    );
    let db = Fixture::new();
    let mut p = Planner::new(db.path());
    p.open("calendar");
    let start = today();
    change(&mut p, "p:task", "Стоматолог завтра 15:00");
    let next = adjust_day(start, 1);
    assert!(has(
        &draw(&mut p, "calendar"),
        &format!("Добавить на {} · 15:00", next.format("%d.%m"))
    ));
    assert_eq!(p.calendar.day, start);
    click(&mut p, "p:add");
    assert_eq!(p.calendar.day, next);
    assert!(has(&draw(&mut p, "calendar"), "Стоматолог"));
    p.close();
    let item = &db.data()["Todos"][0];
    assert_eq!(item["Day"], next.to_string());
    assert_eq!(item["Time"], "15:00:00");
    assert_eq!(item["Title"], "Стоматолог");
    assert_eq!(item["Remind"], true);
}
#[test]
fn missed_reminders_retain_individual_dates_and_fire_once() {
    let db = Fixture::new();
    let mut data = db.seed();
    data["Todos"] = json!([
        {"Day":"2001-02-01","Title":"Музей","Time":"11:20:00","Color":1,"Done":false,"Remind":true,"Announced":false},
        {"Day":"2001-01-30","Title":"Театр","Time":"17:00:00","Color":1,"Done":false,"Remind":true,"Announced":false},
        {"Day":"2001-01-29","Title":"Парк","Time":"17:00:00","Color":1,"Done":true,"Remind":true,"Announced":false}
    ]);
    fs::write(db.file(), serde_json::to_vec(&data).unwrap()).unwrap();
    let mut p = Planner::new(db.path());
    let alarms = p
        .poll()
        .into_iter()
        .filter_map(|v| match v {
            Cmd::Alarm(Alarm::Calendar(day), msg) => Some((day, msg)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(alarms.len(), 2);
    for ((day, msg), (date, text)) in alarms
        .into_iter()
        .zip([("2001-01-30", "Театр"), ("2001-02-01", "Музей")])
    {
        assert_eq!(day.to_string(), date);
        assert!(msg.contains(text));
        p.show_day(day);
        p.open("calendar");
        assert!(has(&draw(&mut p, "calendar"), text));
        p.close();
    }
    assert!(
        !Planner::new(db.path())
            .poll()
            .iter()
            .any(|v| matches!(v, Cmd::Alarm(..)))
    );
}

#[test]
fn timer_and_reminders_only_once() {
    let db = Fixture::new();
    let mut data = db.seed();
    data["Todos"] = json!([{"Day":"2001-01-01","Title":"Прогулка","Time":"12:30:00","Color":1,"Done":false,"Remind":true,"Announced":false}]);
    fs::write(db.file(), serde_json::to_vec(&data).unwrap()).unwrap();
    let mut p = Planner::new(db.path());
    p.open("clock");
    assert_eq!(
        p.poll()
            .iter()
            .filter(|v| matches!(v,Cmd::Alarm(Alarm::Calendar(day),t)if day.to_string()=="2001-01-01" && t.contains("Прогулка")))
            .count(),
        1
    );
    click(&mut p, "p:set:5");
    click(&mut p, "p:start");
    assert_eq!(p.timer_label(), "05:00");
    click(&mut p, "p:start");
    assert!(p.timer_label().is_empty());
    click(&mut p, "p:reset");
    click(&mut p, "p:watch");
    click(&mut p, "p:start");
    click(&mut p, "p:extra");
    assert!(has(&draw(&mut p, "clock"), "Круг 1"));
    click(&mut p, "p:reset");
    click(&mut p, "p:timer");
    click(&mut p, "p:duration");
    change(&mut p, "p:time", "00:01");
    click(&mut p, "p:start");
    assert_eq!(p.timer_label(), "00:01");
    p.close();
    assert!(db.data()["UntilUtc"].is_string());
    let mut expired = db.data();
    expired["UntilUtc"] = json!("2001-01-02T00:00:00.0000000Z");
    fs::write(db.file(), serde_json::to_vec(&expired).unwrap()).unwrap();
    let mut restart = Planner::new(db.path());
    let out = restart.poll();
    assert_eq!(
        out.iter()
            .filter(|v| matches!(v,Cmd::Alarm(Alarm::Timer,t) if t.contains("Таймер")))
            .count(),
        1
    );
    assert!(
        !out.iter()
            .any(|v| matches!(v,Cmd::Alarm(Alarm::Calendar(_),t) if t.contains("Прогулка")))
    );
    assert!(restart.timer_label().is_empty());
    assert!(
        !restart
            .poll()
            .iter()
            .any(|v| matches!(v, Cmd::Toast(_) | Cmd::Alarm(..)))
    );
    restart.close();
}
#[test]
fn keyboard_calc_and_paste() {
    let db = Fixture::new();
    let mut p = Planner::new(db.path());
    p.open("calc");
    for key in [0x31, 0x35] {
        ev(&mut p, "", Kind::Key(key, false, false));
    }
    ev(&mut p, "", Kind::Key(0x35, false, true));
    for key in [0x6a, 0x62, 0x64, 0x69, 13] {
        ev(&mut p, "", Kind::Key(key, false, false));
    }
    assert!(has(&draw(&mut p, "calc"), "37,35"));
    change(&mut p, "p:expr", "0.1+0,2");
    assert!(has(&draw(&mut p, "calc"), "0,3"));
    click(&mut p, "p:key:²");
    assert!(has(&draw(&mut p, "calc"), "0,09"));
    click(&mut p, "p:history");
    assert!(has(&draw(&mut p, "calc"), "37,35"));
    click(&mut p, "p:answer:1");
    assert!(
        click(&mut p, "p:copy-calc")
            .iter()
            .any(|v| matches!(v,Cmd::Copy(t) if t=="37,35"))
    );
}
#[test]
fn render_real_direct2d() {
    let db = Fixture::new();
    let mut data = db.seed();
    let today = Local::now().date_naive().to_string();
    for t in data["Todos"].as_array_mut().unwrap() {
        t["Day"] = json!(today);
    }
    data["Duration"] = json!(1500);
    data["Remaining"] = json!(1500);
    fs::write(db.file(), serde_json::to_vec(&data).unwrap()).unwrap();
    let mut p = Planner::new(db.path());
    for id in ["calendar", "notes", "clock", "calc"] {
        p.open(id);
        if id == "calc" {
            change(&mut p, "p:expr", "15% от 249");
            click(&mut p, "p:key:=");
        }
        render(&mut p, id);
    }
    let fresh = Fixture::new();
    let mut p = Planner::new(fresh.path());
    for id in ["calendar", "notes"] {
        p.open(id);
        render(&mut p, id);
    }
}

// Render a real layer and route changes through the same editor and hit map as
// the panel. No HWND is created; live app, tray and media services stay offline.
struct Headless {
    planner: Planner,
    editor: Editor,
    renderer: Renderer,
    page: &'static str,
}

impl Headless {
    fn new(db: &Fixture, page: &'static str) -> Self {
        let mut h = Self {
            planner: Planner::new(db.path()),
            editor: Editor::default(),
            renderer: Renderer::new(1200, 820, 0, 0, 1.5).unwrap(),
            page,
        };
        let cmds = h.planner.open(page);
        h.apply(cmds);
        h
    }
    fn layer(&mut self) -> crate::graphics::Layer {
        let mut ui = draw(&mut self.planner, self.page);
        ui.focus = self.editor.focus.clone();
        self.renderer.texture(ui, 16., &mut self.editor).unwrap()
    }
    fn apply(&mut self, commands: Vec<Cmd>) {
        for cmd in commands {
            match cmd {
                Cmd::Focus(id) => {
                    self.editor.reset();
                    let layer = self.layer();
                    let value = layer.value(&id).unwrap_or_default();
                    self.editor.focus(&id, value);
                }
                Cmd::Caret(pos) => self.editor.select(pos, false),
                Cmd::Refresh | Cmd::Toast(_) => {}
                _ => panic!("Unexpected command in isolated editor test"),
            }
        }
    }
    fn dispatch(&mut self, event: Event) {
        let cmds = self.planner.event(&event);
        self.apply(cmds);
    }
    fn text(&mut self) -> String {
        let key = self.editor.focus.clone();
        self.layer()
            .value(&key)
            .expect("focused field must exist")
            .to_owned()
    }
    fn changed(&mut self, value: String) {
        self.dispatch(Event {
            id: self.editor.focus.clone(),
            kind: Kind::Change(value),
            x: self.editor.head as f32,
            y: 0.,
        });
    }
    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            let id = self.editor.focus.clone();
            let layer = self.layer();
            let old = layer.value(&id).unwrap();
            let multi = layer.fields[&id].multi;
            let value = self.editor.insert(old, &ch.to_string(), multi);
            self.changed(value);
        }
    }
    fn key(&mut self, k: u32, ctrl: bool) {
        let id = self.editor.focus.clone();
        let layer = self.layer();
        if let Some(f) = layer.fields.get(&id) {
            let text = layer.value(&id).unwrap();
            let (done, changed) = self.editor.key(k, ctrl, false, text, f, Default::default());
            if let Some(value) = changed {
                self.changed(value);
            }
            if done {
                return;
            }
        }
        self.dispatch(Event {
            id,
            kind: Kind::Key(k, ctrl, false),
            x: self.editor.head as f32,
            y: 0.,
        });
    }
    fn click(&mut self, id: &str) {
        let layer = self.layer();
        let hit = layer.ui.hits.iter().find(|h| h.id == id).unwrap();
        let s = 0.85;
        let place = Place {
            x: 12.,
            bottom: 619.,
            w: (layer.ui.width + 2. * layer.pad) * s,
            h: (layer.ui.height + 2. * layer.pad) * s,
            r: 22.,
            alpha: 1.,
        };
        let x = place.x + (hit.rect.x + hit.rect.w / 2. + layer.pad) * s;
        let y = place.rect().y + (hit.rect.y + hit.rect.h / 2. + layer.pad) * s;
        let (target, _, bounds) = layer
            .hit(place, x, y)
            .expect("target at transformed centre");
        assert_eq!(target, id);
        self.dispatch(Event {
            id: target,
            kind: Kind::Click,
            x: (x - bounds.x) / s,
            y: (y - bounds.y) / s,
        });
    }
}
#[test]
fn scaled_calendar_input_and_undo() {
    let scratch = Fixture::new();
    let mut h = Headless::new(&scratch, "calendar");
    assert_eq!(h.editor.focus, "p:task");
    h.type_text("Чтение 🧭 7:05");
    h.key(13, false);
    assert_eq!(h.text(), "");
    assert_eq!(h.planner.next_task(), "Чтение 🧭");
    h.click("p:edit-task:0");
    assert_eq!(h.text(), "Чтение 🧭 07:05");
    h.key(65, true);
    h.type_text("Новая встреча 21:15");
    h.click("p:add");
    assert_eq!(h.planner.next_task(), "Новая встреча");
    h.click("p:delete-task:0");
    assert_eq!(h.planner.tasks_today(), 0);
    h.click("p:undo");
    assert_eq!(h.planner.tasks_today(), 1);
    h.planner.close();
    assert_eq!(scratch.data()["Todos"][0]["Time"], "21:15:00");
    assert_eq!(scratch.data()["Todos"][0]["Title"], "Новая встреча");
}

#[test]
fn scaled_note_editor_keeps_undo_in_one_document() {
    let scratch = Fixture::new();
    let mut h = Headless::new(&scratch, "notes");
    h.type_text("Поездка 🚆");
    h.key(13, false);
    h.type_text("Билеты");
    h.key(0x4c, true);
    assert_eq!(h.text(), "Поездка 🚆\n☐ Билеты");
    h.click("p:star");
    h.key(0x4e, true);
    h.type_text("Вторая заметка");
    h.click("p:starred");
    assert_eq!(h.text(), "Поездка 🚆\n☐ Билеты");
    h.key(0x5a, true);
    assert_eq!(h.text(), "Поездка 🚆\n☐ Билеты");
    h.key(0x46, true);
    h.type_text("БИЛЕТЫ");
    assert_eq!(h.text(), "БИЛЕТЫ");
    h.click("p:note:0");
    h.key(35, true);
    h.key(8, false);
    h.type_text("ы!");
    h.planner.close();
    assert_eq!(scratch.data()["Notes"][0]["Body"], "Поездка 🚆\n☐ Билеты!");
    assert_eq!(scratch.data()["Notes"][1]["Body"], "Вторая заметка");
}

#[test]
fn calendar_new_action_and_delete_reset_the_editor() {
    let db = Fixture::new();
    let mut h = Headless::new(&db, "calendar");
    h.type_text("Встреча");
    h.key(13, false);
    h.click("p:edit-task:0");
    h.click("p:newtask");
    assert_eq!(h.text(), "");
    h.type_text("Обед");
    h.key(13, false);
    h.planner.close();
    let state = db.data();
    assert_eq!(state["Todos"][0]["Title"], "Встреча");
    assert_eq!(state["Todos"][1]["Title"], "Обед");

    let mut h = Headless::new(&db, "calendar");
    h.click("p:edit-task:0");
    h.type_text(" 12:45");
    h.click("p:delete-task:0");
    h.key(90, true);
    assert_eq!(h.text(), "");
    assert_eq!(h.planner.next_task(), "Обед");
}

#[test]
fn calendar_keeps_alarm_and_exact_time_token_when_editing() {
    let db = Fixture::new();
    let mut p = Planner::new(db.path());
    p.open("calendar");
    click(&mut p, "p:next");
    change(&mut p, "p:task", "Встреча 10:00 — 11:00");
    click(&mut p, "p:add");
    click(&mut p, "p:edit-task:0");
    click(&mut p, "p:time-task:0");
    click(&mut p, "p:add");
    change(&mut p, "p:task", "На часах 10:00, встреча 10:00");
    click(&mut p, "p:add");
    p.close();
    let state = db.data();
    assert_eq!(state["Todos"][0]["Time"], "10:00:00");
    assert_eq!(state["Todos"][0]["Title"], "Встреча — 11:00");
    assert_eq!(state["Todos"][0]["Remind"], false);
    assert_eq!(state["Todos"][1]["Title"], "На часах 10:00, встреча");
}

#[test]
fn note_wheel_holds_view_across_blinks_and_leaves_search_focused() {
    let db = Fixture::new();
    let mut h = Headless::new(&db, "notes");
    let text = (1..=45)
        .map(|i| format!("Строка {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let value = h.editor.insert("", &text, true);
    h.changed(value);
    let end = h.layer().fields["p:edit"].dy;
    assert!(end > 100.);
    h.editor.scroll_note(1);
    let y = h.layer().fields["p:edit"].dy;
    assert!(y < end);
    for blink in [false, true] {
        h.editor.caret = blink;
        assert_eq!(h.layer().fields["p:edit"].dy, y);
    }
    h.key(35, true);
    assert_eq!(h.layer().fields["p:edit"].dy, end);
    h.key(0x46, true);
    h.editor.scroll_note(-1);
    assert!(h.layer().fields["p:edit"].dy > 0.);
    assert_eq!(h.editor.focus, "p:search");
}

#[test]
fn note_checklist_undo_redo_and_caret() {
    let db = Fixture::new();
    let mut h = Headless::new(&db, "notes");
    h.type_text("Список 🧭");
    h.key(13, false);
    h.type_text("Билеты");
    let original = h.text();
    h.key(0x4c, true);
    h.key(0x4c, true);
    assert_eq!(h.text(), "Список 🧭\n☑ Билеты");
    h.key(0x5a, true);
    assert_eq!(h.text(), "Список 🧭\n☐ Билеты");
    h.key(0x5a, true);
    assert_eq!(h.text(), original);
    assert_eq!(h.editor.head, original.len());
    h.key(0x59, true);
    assert_eq!(h.text(), "Список 🧭\n☐ Билеты");
}

#[test]
fn timer_unfocuses_closed_duration_field() {
    let db = Fixture::new();
    let mut h = Headless::new(&db, "clock");
    h.click("p:duration");
    assert_eq!(h.editor.focus, "p:time");
    h.key(13, false);
    assert!(!h.layer().fields.contains_key("p:time"));
    assert!(h.editor.focus.is_empty());
    h.click("p:duration");
    h.click("p:watch");
    assert!(h.editor.focus.is_empty());
}

#[test]
fn square_keeps_the_unrounded_fraction_before_and_after_equals() {
    let db = Fixture::new();
    let mut p = Planner::new(db.path());
    for equal in [false, true] {
        p.open("calc");
        for key in ["1", "÷", "3"] {
            click(&mut p, &format!("p:key:{key}"));
        }
        if equal {
            click(&mut p, "p:key:=");
        }
        click(&mut p, "p:key:²");
        assert!(has(&draw(&mut p, "calc"), &calculate("1/9").unwrap()));
        click(&mut p, "p:key:²");
        assert!(has(&draw(&mut p, "calc"), &calculate("1/81").unwrap()));
    }
}

#[test]
fn close_flushes_edits_queued_during_background_save() {
    let scratch = Fixture::new();
    let mut p = Planner::new(scratch.path());
    p.open("notes");
    change(&mut p, "p:edit", "Вариант 1");
    p.storage.pending = Some(Instant::now());
    p.poll();
    change(&mut p, "p:edit", "Вариант 2 · 🚲");
    p.close();
    assert_eq!(scratch.data()["Notes"][0]["Body"], "Вариант 2 · 🚲");
    let prior: Value =
        serde_json::from_slice(&fs::read(scratch.path().join("planner.json.bak")).unwrap())
            .unwrap();
    assert_eq!(prior["Notes"][0]["Body"], "Вариант 1");
}
