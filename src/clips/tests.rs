use super::*;
use crate::ui::Draw;
use std::collections::BTreeSet;

fn demo() -> Clips {
    Clips::new(Path::new("unused"), true)
}

fn draw(clips: &Clips, enabled: bool) -> Ui {
    let (w, h) = crate::layout::body("clips");
    let mut ui = Ui::new(w, h, 0xffaa88ee);
    view::draw(clips, &mut ui, enabled);
    let mut ids = BTreeSet::new();
    for (i, hit) in ui.hits.iter().enumerate() {
        assert!(ids.insert(&hit.id));
        let a = hit.rect;
        assert!(a.x >= 0. && a.y >= 0. && a.x + a.w <= w && a.y + a.h <= h);
        for other in &ui.hits[i + 1..] {
            let b = other.rect;
            assert!(
                a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y,
                "overlap {} {}",
                hit.id,
                other.id
            );
        }
    }
    ui
}

#[test]
fn keyboard_follows_the_same_record_through_refresh_and_page_changes() {
    let mut clips = demo();
    clips.open();
    assert_eq!(clips.selected(), Some(6));
    clips.step(1);
    assert_eq!(clips.selected(), Some(5));
    clips.receive("A fresh copy".into());
    assert_eq!(clips.selected(), Some(5));
    clips.page_by(1);
    assert_eq!(clips.page(), 1);
    clips.step(12);
    assert_eq!(clips.selected(), Some(2));
    clips.step(-20);
    assert_eq!(clips.selected(), Some(7));
    clips.filter(Filter::Pins);
    assert_eq!(clips.selected(), Some(1));
    clips.search("no match");
    assert_eq!(clips.selected(), None);
    clips.close();
    assert!(clips.query.is_empty());
    assert_eq!(clips.selected(), Some(7));
}

#[test]
fn new_text_cancels_stale_confirmation_and_clear_retains_only_pins() {
    let mut clips = demo();
    clips.confirm = clips.clear_choice();
    assert!(clips.confirm == Some(Confirm::Recent));
    assert!(clips.receive("fresh".into()));
    assert!(clips.confirm.is_none());
    clips.clear_session();
    assert_eq!(clips.ids, [1, 2]);
    assert!(clips.clear_choice().is_none());
    clips.filter(Filter::Pins);
    assert!(clips.clear_choice() == Some(Confirm::Pins));
    clips.confirm = Some(Confirm::Delete(2));
    clips.open();
    assert!(clips.confirm.is_none());
    assert_eq!(clips.ids, [1, 2]);
}

#[test]
fn offline_demo_never_needs_an_os_clipboard_or_storage() {
    let mut clips = demo();
    for enabled in [false, true, true, false] {
        assert!(!clips.poll(HWND::default(), enabled));
        assert_eq!(clips.listening, enabled);
        assert_eq!(clips.last, 0);
    }
    clips.change(Action::Toggle(6)).unwrap();
    assert_eq!(clips.history.results(Filter::Pins, ""), [6, 1, 2]);
    clips.storage_ok = false;
    for action in [
        Action::Toggle(6),
        Action::Toggle(5),
        Action::Delete(2),
        Action::ClearPins,
    ] {
        assert_eq!(clips.change(action), Err(Error::Storage));
    }
    clips.change(Action::Delete(5)).unwrap();
    assert_eq!(clips.history.results(Filter::Pins, ""), [6, 1, 2]);
    assert_eq!(clips.history.count(Filter::Recent), 2);
}

#[test]
fn interactive_targets_do_not_overlap_or_contain_preview_text() {
    let mut clips = demo();
    let text = "  Moonrise   \t   Sparrow\n Aurora";
    clips.receive(text.into());
    let ui = draw(&clips, true);
    assert!(ui.hits.iter().any(|hit| hit.id == "clips:next"));
    assert!(
        ui.hits
            .iter()
            .all(|hit| !hit.id.contains("Sparrow") && !hit.tip.contains("Sparrow"))
    );
    assert!(
        ui.ops
            .iter()
            .any(|op| matches!(op, Draw::Text(_, text, ..) if text == "Moonrise Sparrow Aurora"))
    );
    assert_eq!(clips.history.get(7).unwrap().text, text);
    clips.page_by(1);
    assert!(
        draw(&clips, false)
            .hits
            .iter()
            .any(|hit| hit.id == "clips:prev")
    );
    clips.search("new query");
    assert!(
        draw(&clips, true)
            .hits
            .iter()
            .any(|hit| hit.id == "clips:reset")
    );
    for action in [Confirm::Recent, Confirm::Pins, Confirm::Delete(1)] {
        clips.confirm = Some(action);
        let ui = draw(&clips, true);
        assert!(ui.hits.iter().any(|hit| hit.id == "clips:confirm"));
        assert!(ui.hits.iter().any(|hit| hit.id == "clips:cancel"));
        assert!(ui.hits.iter().all(|hit| !hit.id.starts_with("clips:copy:")));
    }
}

#[test]
fn restarting_restores_only_explicitly_pinned_text_and_unpin_removes_it() {
    // Use an isolated profile and inject test strings into the model. There is
    // no polling or exchange with the Windows clipboard in this round trip.
    let dir = std::env::temp_dir().join(format!(
        "lunokray-restart-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut first = Clips::new(&dir, false);
    assert!(first.receive("First session only".into()));
    assert!(first.receive("Закреплено • 🌙".into()));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    first
        .change(Action::Toggle(first.selected().unwrap()))
        .unwrap();
    let ciphertext = std::fs::read(dir.join("clipboard-pins.dat")).unwrap();
    assert!(first.receive("Another unpinned test".into()));
    first.close();
    first.open();
    assert_eq!(first.history.count(Filter::Recent), 2);
    drop(first);
    assert_eq!(
        std::fs::read(dir.join("clipboard-pins.dat")).unwrap(),
        ciphertext
    );
    let mut second = Clips::new(&dir, false);
    assert_eq!(second.history.count(Filter::Recent), 0);
    assert_eq!(second.history.count(Filter::Pins), 1);
    let selected = second.selected().unwrap();
    assert_eq!(
        second.history.get(selected).unwrap().text,
        "Закреплено • 🌙"
    );
    second.change(Action::Toggle(selected)).unwrap();
    assert_eq!(second.history.count(Filter::Recent), 1);
    drop(second);
    assert!(Clips::new(&dir, false).ids.is_empty());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    std::fs::remove_dir(&dir).unwrap();
}
