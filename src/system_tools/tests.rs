use super::*;
use crate::ui::{Draw, Rect};
use std::collections::HashSet;

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn tools_follow_the_digitizer_and_fit_the_page() {
    for (flags, extras) in [
        (0, 0),
        (NID_INTEGRATED_PEN | NID_INTEGRATED_TOUCH, 0),
        (NID_READY | NID_EXTERNAL_PEN, 1),
        (NID_READY | NID_INTEGRATED_TOUCH, 1),
        (NID_READY | NID_EXTERNAL_TOUCH | NID_INTEGRATED_PEN, 2),
    ] {
        let mut ui = Ui::new(384., 486., 0xffb49aff);
        let caps = Devices(flags);
        page(&mut ui, caps);
        assert_eq!(ui.hits.len(), 10 + extras);
        let mut names = HashSet::new();
        for (i, h) in ui.hits.iter().enumerate() {
            assert!(names.insert(&h.id));
            if h.id.starts_with("tool:") {
                assert!(caps.action(&h.id).is_some());
            }
            assert!(
                ui.hits[..i]
                    .iter()
                    .all(|other| !overlaps(h.rect, other.rect))
            );
        }
        let fits = |r: Rect| {
            r.x >= 0. && r.y >= 0. && r.w > 0. && r.h > 0. && r.x + r.w <= 384. && r.y + r.h <= 486.
        };
        assert!(ui.hits.iter().all(|h| fits(h.rect)));
        for op in &ui.ops {
            if let Draw::Text(r, ..) | Draw::Box(r, ..) | Draw::Gradient(r, ..) = op {
                assert!(fits(*r));
            }
        }
        assert!(names.iter().any(|id| id.as_str() == "s:taskbar"));
        assert!(names.iter().any(|id| id.as_str() == "s:close"));
    }
}

#[test]
fn shortcuts_are_typed_and_never_request_privacy_access_or_choose_a_device() {
    let d = Devices(0);
    assert_eq!(d.action("tool:touchpad"), None);
    assert_eq!(d.action("tool:pen"), None);
    assert_eq!(
        d.action("tool:keyboard"),
        Some(Action::System(Choice::SystemFile("osk.exe")))
    );
    assert_eq!(d.action("tool:access"), Some(Action::Accessibility));
    for (id, uri) in [
        ("tool:focus", "ms-settings:quiethours"),
        ("tool:camera", "ms-settings:privacy-webcam"),
        ("tool:mic", "ms-settings:privacy-microphone"),
        ("tool:location", "ms-settings:privacy-location"),
    ] {
        assert_eq!(d.action(id), Some(Action::System(Choice::Settings(uri))));
    }
    assert_eq!(d.action("tool:eject"), Some(Action::Tray(Button::Eject)));
    assert_eq!(Button::Eject.fallback().0, "shell:MyComputerFolder");
    for id in [
        "tool:",
        "tool:camera:open",
        "tool:eject:E",
        "tool:cmd.exe",
        "s:taskbar",
    ] {
        assert_eq!(d.action(id), None);
    }
}

#[test]
fn russian_labels_fit_without_ellipsis_on_desktop_and_touch_layouts() {
    use windows::{Win32::Graphics::DirectWrite::*, core::w};
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        for flags in [0, NID_READY | NID_INTEGRATED_PEN | NID_INTEGRATED_TOUCH] {
            let mut ui = Ui::new(384., 486., 0xffb49aff);
            page(&mut ui, Devices(flags));
            for op in &ui.ops {
                let Draw::Text(r, s, size, _, weight, _, false) = op else {
                    continue;
                };
                let font = factory
                    .CreateTextFormat(
                        w!("Segoe UI Variable Text"),
                        None,
                        DWRITE_FONT_WEIGHT(i32::from(*weight)),
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        *size,
                        w!("ru-ru"),
                    )
                    .unwrap();
                let layout = factory
                    .CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &font, 4096., 80.)
                    .unwrap();
                let mut m = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut m).unwrap();
                assert!(
                    m.width.ceil() <= r.w,
                    "{s} needs {} of {} DIPs",
                    m.width,
                    r.w
                );
            }
        }
    }
}
