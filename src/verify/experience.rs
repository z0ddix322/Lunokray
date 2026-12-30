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
    let portable = bar.devices.state.portable;
    for (mobile, name) in [(false, "island-desktop"), (true, "island-laptop")] {
        bar.devices.state.portable = mobile;
        bar.reposition(0, true);
        bar.repaint();
        settle(bar)?;
        let mut ok = [
            (CONTROL, "s:controls"),
            (SOUND, "s:speaker"),
            (LANG, "s:lang"),
            (POWER, "s:power"),
        ]
        .into_iter()
        .all(|(i, id)| {
            if i == POWER && !mobile {
                return bar.shown[i].alpha < 0.01 && bar.layers[i].is_none();
            }
            bar.layers[i].as_ref().is_some_and(|l| {
                l.ui.hits.len() == 1
                    && l.ui.hits[0].id == id
                    && (l.ui.width - bar.widths()[i]).abs() < 0.1
            })
        });
        save(bar, dir, name)?;
        ok &= click(bar, "s:speaker")?
            && bar.page == "outputs"
            && bar.layers[CONTROL].as_ref().is_some_and(|l| {
                ["m:volume", "s:mute", "out:playback", "out:input"]
                    .iter()
                    .all(|id| l.ui.hits.iter().any(|h| h.id == *id))
            });
        verify(log, name, ok);
        bar.close(false);
        settle(bar)?;
    }
    for (id, page) in [
        ("s:power", "quick_power"),
        ("s:controls", "controls"),
        ("s:speaker", "outputs"),
    ] {
        let clicked = click(bar, id)?;
        verify(log, &format!("island-{id}"), clicked && bar.page == page);
        bar.close(false);
        settle(bar)?;
    }
    bar.devices.state.portable = portable;
    bar.reposition(0, true);
    bar.repaint();
    settle(bar)?;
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
    let before = bar.cfg.clone();
    bar.cfg.glass = true;
    bar.cfg
        .panel_colors
        .sections
        .fill(Some(crate::panel_color::Paint {
            rgb: 0x0b0b10,
            transparency: 29,
        }));
    bar.repaint();
    settle(bar)?;
    save(bar, dir, "look-glass")?;
    let mut toggle = click(bar, "s:overlay")? && bar.cfg.overlay_windows != before.overlay_windows;
    toggle &= click(bar, "s:overlay")? && bar.cfg.overlay_windows == before.overlay_windows;
    verify(log, "window-overlay-toggle-reversible", toggle);
    let mut pointers = click(bar, "s:pointers")? && bar.page == "pointers";
    save(bar, dir, "pointers")?;
    pointers &= click(bar, "ptr:palette:1")?
        && bar.cfg.pointer_style.palette == crate::pointers::Palette::Dark;
    pointers &= click(bar, "ptr:scale:125")? && bar.cfg.pointer_style.scale == 125;
    pointers &= click(bar, "ptr:motion")?
        && bar.cfg.pointer_style.animated != before.pointer_style.animated;
    pointers &= click(bar, "ptr:scope:2")? && bar.pointer_confirm && !bar.cfg.system_pointers;
    save(bar, dir, "pointers-confirm")?;
    pointers &= click(bar, "s:look")? && !bar.pointer_confirm && !bar.cfg.system_pointers;
    pointers &= click(bar, "s:pointers")?
        && click(bar, "ptr:scope:2")?
        && click(bar, "ptr:confirm")?
        && bar.cfg.system_pointers;
    pointers &= click(bar, "ptr:scope:1")? && !bar.cfg.system_pointers && bar.cfg.custom_pointers;
    pointers &= click(bar, "ptr:reset")? && bar.cfg.pointer_style == Default::default();
    verify(log, "pointer-gallery-dpi-scope-confirm-and-reset", pointers);
    for (page, frame, rows) in [
        ("search", "file-search", 5),
        ("launcher", "file-launcher", 6),
    ] {
        bar.switch(page);
        settle(bar)?;
        for ch in "Luna".encode_utf16() {
            bar.character(ch);
            settle(bar)?;
        }
        let mut files = bar.apps.preview_files();
        bar.dirty(APPS);
        settle(bar)?;
        files &= click(bar, "a:files")?;
        let count = |bar: &Bar, prefix: &str| {
            bar.active_layer().map_or(0, |l| {
                l.ui.hits
                    .iter()
                    .filter(|h| h.id.starts_with(prefix))
                    .count()
            })
        };
        files &=
            count(bar, "a:r:") == rows && count(bar, "a:file:") == 1 && count(bar, "a:loc:") == 1;
        save(bar, dir, frame)?;
        if page == "search" {
            files &= click(bar, "a:next")? && count(bar, "a:r:") == 1;
            files &= click(bar, "a:prev")? && count(bar, "a:r:") == rows;
        }
        files &= click(bar, "a:all")? && click(bar, "a:clear")? && count(bar, "a:loc:") == 0;
        verify(log, frame, files);
    }
    bar.cfg = before;
    bar.repaint();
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
    let ok = click(bar, "gallery:all")? && (0..N).all(|s| bar.theme_choice(s, "").design == 6);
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
