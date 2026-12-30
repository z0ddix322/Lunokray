//! Exercise the live controls from both settings entry points without modifying
//! the user's profile. Always run against an isolated review bar.
use super::*;
use serde_json::{Value, json};
fn click(bar: &mut Bar, id: &str) -> Result<bool> {
    let hit = bar.click_id(id);
    settle(bar)?;
    Ok(hit)
}
fn report(log: &mut Vec<Value>, name: &str, dpi: f32, ok: bool) {
    log.push(json!({"id":format!("wave-{name}-{dpi}"),"clicked":ok,"ok":ok}));
}
pub(super) fn exercise(bar: &mut Bar, dir: &Path, log: &mut Vec<Value>) -> Result<()> {
    assert!(bar.safe && bar.hwnd.is_invalid());
    let saved = bar.cfg.clone();
    let original = bar.screen;
    bar.close(false);
    for (dp, w, h) in [(1., 1920, 1080), (1.5, 1536, 864), (3., 3840, 2160)] {
        bar.cfg = saved.clone();
        bar.cfg.dock = Default::default();
        bar.cfg.sizes.panel = 150;
        bar.cfg.sizes.menus = 110;
        bar.cfg.music = true;
        bar.cfg.glass = true;
        bar.sync_sizes();
        bar.reset_screen(Screen {
            width: w,
            height: h,
            dpi: dp,
            ..original
        })?;
        settle(bar)?;
        let idle = bar.shown;
        bar.switch("look");
        settle(bar)?;
        let first = bar.renderer.surface.pixels().to_vec();
        let mut ok = bar.click_id("s:wave") && bar.page == "wave";
        bar.render(Instant::now())?;
        ok &= first == bar.renderer.surface.pixels();
        settle(bar)?;
        let panel = bar.shown[CONTROL];
        // The layout can shift left to make room for an expanded control.
        let expected_music = bar.shown[MUSIC];
        ok &= bar.hit_center("wave:hex").is_some()
            && bar.hit_center("wave:reset").is_some()
            && panel.rect().y >= -0.1;
        report(log, "open", dp, ok);
        let mut ok = click(bar, "dock:strength")? && bar.cfg.dock.strength == 50;
        let (x, y) = bar
            .hit_center("dock:strength")
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        bar.wheel(x, y, 2);
        settle(bar)?;
        ok &= bar.cfg.dock.strength == 60;
        bar.mouse_down(x, y, 0);
        bar.mouse_move(x + 400., y);
        ok &= bar.wave.drag == Some(100) && bar.cfg.dock.strength == 60;
        ok &= bar.key_down(27, false, false) && bar.wave.drag.is_none();
        settle(bar)?;
        ok &= bar.cfg.dock.strength == 60;
        report(log, "strength", dp, ok);
        let mut ok =
            click(bar, "wave:preset:1")? && click(bar, "wave:stop:3")? && click(bar, "wave:solid")?;
        let p = bar.cfg.dock.colors;
        let (x, y) = bar
            .hit_center("wave:track:plane")
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        bar.mouse_down(x, y, 0);
        bar.mouse_move(x + 60., y - 20.);
        ok &= bar.wave_colors() != p && bar.cfg.dock.colors == p;
        ok &= bar.key_down(27, false, false) && bar.wave_colors() == p;
        settle(bar)?;
        ok &= click(bar, "wave:track:hue")? && click(bar, "wave:track:plane")?;
        ok &= bar.cfg.dock.colors != p;
        report(log, "colour-drag-cancel", dp, ok);
        let unchanged = bar.cfg.dock.colors;
        let mut ok = click(bar, "dock:strength")? && bar.cfg.dock.strength == 50;
        ok &= bar.key_down(39, false, false) && bar.cfg.dock.strength == 51;
        ok &= bar.cfg.dock.colors == unchanged;
        report(log, "strength-focus", dp, ok);
        let mut ok = click(bar, "wave:hex")? && bar.editor.focus == "wave:hex";
        for ch in "#FF6254".encode_utf16() {
            bar.character(ch);
        }
        ok &= bar.key_down(13, false, false);
        settle(bar)?;
        ok &= bar.cfg.dock.colors.resolve(0, true) == [0xffff6254; 5];
        let modified = bar.cfg.dock.colors;
        ok &= click(bar, "wave:preset:2")? && bar.cfg.dock.colors != modified;
        ok &= click(bar, "wave:preset:6")? && bar.cfg.dock.colors == modified;
        ok &=
            click(bar, "wave:gradient")? && bar.cfg.dock.colors.resolve(0, false)[3] == 0xffff6254;
        ok &= bar.cfg.panel_colors == saved.panel_colors && bar.cfg.accent == saved.accent;
        ok &= bar.shown[MUSIC] == expected_music && bar.shown[CONTROL] == panel;
        if dp == 1. {
            save(bar, dir, "wave-custom")?;
        }
        report(log, "hex-restore", dp, ok);
        let mut ok = click(bar, "wave:reset")?
            && bar.cfg.dock.strength == 78
            && bar.cfg.dock.colors.resolve(0, false)
                == crate::wave::Colors::default().resolve(0, false);
        ok &= click(bar, "s:look")? && bar.page == "look";
        ok &= click(bar, "s:dock")? && bar.page == "dock";
        ok &= click(bar, "s:wave")? && bar.page == "wave";
        ok &= click(bar, "s:dock")? && bar.page == "dock";
        bar.close(false);
        settle(bar)?;
        ok &= bar.shown == idle;
        report(log, "reset-back", dp, ok);
    }
    bar.cfg = saved;
    bar.sync_sizes();
    bar.reset_screen(original)?;
    bar.repaint();
    settle(bar)?;
    Ok(())
}
