//! Drive the new control surfaces with the real input router. No Shell
//! commands, changes to shared cursors or launches of user applications.
use super::{save, settle};
use crate::{
    bar::Bar,
    i18n::{self, Language},
    layout::*,
    ui::*,
};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::Result;

fn click(bar: &mut Bar, id: &str) -> Result<bool> {
    let hit = bar.click_id(id);
    settle(bar)?;
    if bar.page == "gallery" && bar.gallery.advance(Instant::now() + Duration::from_secs(1)) {
        bar.dirty(CONTROL);
        settle(bar)?;
    }
    Ok(hit)
}
fn verify(log: &mut Vec<Value>, name: &str, ok: bool) {
    log.push(json!({"id":name,"clicked":ok,"ok":ok}));
}
pub(super) fn exercise(bar: &mut Bar, dir: &Path, log: &mut Vec<Value>) -> Result<()> {
    assert!(bar.safe && bar.hwnd.is_invalid() && bar.guard.is_none());
    let saved = bar.cfg.clone();
    let locale = i18n::language();
    bar.close(false);
    bar.cfg.islands = true;
    bar.cfg.themes = Default::default();
    bar.reposition(0, true);
    bar.repaint();
    settle(bar)?;
    for (id, page) in [
        ("s:audio", "outputs"),
        ("s:power", "quick_power"),
        ("s:controls", "controls"),
        ("s:speaker", "outputs"),
    ] {
        let clicked = click(bar, id)?;
        verify(log, &format!("island-{id}"), clicked && bar.page == page);
        bar.close(false);
        settle(bar)?;
    }
    let mut ok = click(bar, "s:controls")? && click(bar, "s:look")? && click(bar, "s:personal")?;
    for next in [
        Language::English,
        Language::Chinese,
        Language::Russian,
        Language::System,
    ] {
        let selection = click(bar, &format!("personal:lang:{}", next.tag()))?;
        let expected = if next == Language::System {
            Language::system()
        } else {
            next
        };
        let label = bar.layers[CONTROL].as_ref().is_some_and(|layer| {
            layer
                .ui
                .ops
                .iter()
                .any(|op| matches!(op,Draw::Text(_,s,..) if s==i18n::tr("Язык и интерфейс")))
        });
        let result = selection && bar.cfg.language == next && i18n::language() == expected && label;
        ok &= result;
        verify(log, &format!("language-{}", next.tag()), result);
    }
    locale.apply();
    bar.cfg.language = saved.language;
    bar.repaint();
    settle(bar)?;
    for id in ["personal:islands", "personal:pointer", "personal:menu"] {
        ok &= click(bar, id)? && click(bar, id)?;
    }
    ok &= click(bar, "personal:system")? && bar.pointer_confirm && !bar.cfg.system_pointers;
    ok &= click(bar, "s:look")? && !bar.pointer_confirm && bar.desktop_menu.is_none();
    verify(log, "personal-reversible-no-os-writes", ok);
    bar.switch("look");
    settle(bar)?;
    let opened = click(bar, "s:gallery")?;
    verify(log, "style-gallery", opened && bar.page == "gallery");
    for i in 0..15 {
        let clicked = click(bar, &format!("gallery:page:{i}"))?;
        let valid = bar.layers[CONTROL].as_ref().is_some_and(|l| {
            l.ui.hits.iter().all(|h| {
                h.rect.x >= 0.
                    && h.rect.y >= 0.
                    && h.rect.x + h.rect.w <= l.ui.width + 0.1
                    && h.rect.y + h.rect.h <= l.ui.height + 0.1
                    && (h.id.starts_with("gallery:") || h.id.starts_with("s:"))
            })
        });
        verify(log, &format!("gallery-page-{i}"), clicked && valid);
    }
    let mut ok = click(bar, "gallery:page:0")? && click(bar, "gallery:next")?;
    ok &= bar.theme_choice(CONTROL, "controls").design == 1
        && bar.theme_choice(DATE, "calendar").design == 0;
    ok &= bar.key_down(39, false, false);
    settle(bar)?;
    ok &= bar.theme_choice(CONTROL, "controls").design == 2;
    bar.gallery.advance(Instant::now() + Duration::from_secs(1));
    bar.dirty(CONTROL);
    settle(bar)?;
    save(bar, dir, "gallery-tiles")?;
    ok &= click(bar, "gallery:open")? && bar.page == "controls";
    save(bar, dir, "controls-tiles")?;
    verify(log, "gallery-real-control-preview", ok);
    for design in 0..7 {
        bar.switch("gallery");
        settle(bar)?;
        let mut ok = click(bar, &format!("gallery:dot:{design}"))? && click(bar, "gallery:open")?;
        ok &= bar.page == "controls" && bar.theme_choice(CONTROL, "controls").design == design;
        if let Some(l) = &bar.layers[CONTROL] {
            for id in [
                "s:net",
                "s:bt",
                "s:audio",
                "s:power",
                "s:dial",
                "s:light",
                "s:mute",
                "s:tray",
                "s:lang",
                "s:hub",
                "s:notices",
                "s:spaces",
                "s:look",
            ] {
                ok &= l.ui.hits.iter().any(|h| h.id == id);
            }
            if let Some(hit) = l.ui.hits.iter().find(|h| h.id == "s:light") {
                let p = bar.shown[CONTROL];
                let r = hit.rect;
                let x = p.x + (l.pad + r.x + r.w / 2.) * p.w / (l.ui.width + 2. * l.pad);
                let y = p.rect().y
                    + (l.pad + r.y + if design == 0 { 23. } else { r.h / 2. }) * p.h
                        / (l.ui.height + 2. * l.pad);
                bar.mouse_down(x, y, 0);
                bar.mouse_up(x, y, 0);
                settle(bar)?;
                ok &= bar.devices.state.brightness == Some(50) && bar.press.is_none();
            }
        } else {
            ok = false;
        }
        verify(log, &format!("controls-input-{design}"), ok);
    }
    bar.switch("gallery");
    settle(bar)?;
    let ok = click(bar, "gallery:all")? && (0..4).all(|s| bar.theme_choice(s, "").design == 6);
    verify(log, "gallery-everywhere", ok);
    bar.cfg = saved;
    bar.close(false);
    // The next scenario begins immediately on a frozen test clock.
    bar.toast = None;
    bar.repaint();
    bar.reposition(0, true);
    settle(bar)?;
    let mut ok = click(bar, "s:controls")? && click(bar, "s:spaces")? && bar.page == "spaces";
    ok &= click(bar, "space:slot:2")? && click(bar, "space:rename")?;
    bar.key_down(0x41, true, false);
    for c in "Studio".encode_utf16() {
        bar.character(c);
    }
    ok &= bar.value("space:name") == "Studio" && bar.key_down(13, false, false);
    settle(bar)?;
    ok &= click(bar, "space:quiet")? && bar.spaces.configured(3);
    ok &= click(bar, "space:hotkeys")? && !bar.spaces.configured(3);
    ok &= click(bar, "space:hotkeys")? && bar.spaces.configured(3);
    ok &= click(bar, "space:add")? && bar.key_down(27, false, false);
    settle(bar)?;
    ok &= bar.page == "spaces" && bar.editor.focus.is_empty();
    verify(log, "workspace-edit-and-shortcuts", ok);
    let mut picked = click(bar, "space:add")?;
    for i in [0, 3, 5] {
        picked &= click(bar, &format!("space:pick:{i}"))?;
    }
    picked &= click(bar, "space:ok")? && bar.editor.focus.is_empty();
    picked &= bar.layers[CONTROL].as_ref().is_some_and(|l| {
        l.ui.hits
            .iter()
            .filter(|h| h.id.starts_with("space:label:"))
            .count()
            == 3
    });
    save(bar, dir, "spaces-ready")?;
    picked &= click(bar, "space:remove:1")? && click(bar, "space:add")?;
    picked &= click(bar, "space:pick:2")? && bar.key_down(27, false, false);
    settle(bar)?;
    picked &= bar.layers[CONTROL].as_ref().is_some_and(|l| {
        l.ui.hits
            .iter()
            .filter(|h| h.id.starts_with("space:label:"))
            .count()
            == 2
    });
    verify(log, "workspace-picker-save-remove-cancel", picked);
    bar.close(false);
    bar.repaint();
    settle(bar)?;
    Ok(())
}
