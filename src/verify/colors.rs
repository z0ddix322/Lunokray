//! Use the same input paths as a regular taskbar, but only on the synthetic host.
use super::{sizing::point, *};
use crate::panel_color::{Paint, Palette};
use serde_json::{Value, json};

fn click(bar: &mut Bar, id: &str) -> Result<bool> {
    let hit = bar.click_id(id);
    settle(bar)?;
    Ok(hit)
}
fn check(log: &mut Vec<Value>, name: &str, dpi: f32, ok: bool) {
    log.push(json!({"id":format!("colors-{name}-{dpi}"),"clicked":ok,"ok":ok}));
}
fn all(bar: &Bar, f: impl Fn(Paint) -> bool) -> bool {
    bar.cfg
        .panel_colors
        .sections
        .into_iter()
        .all(|p| p.is_some_and(&f))
}

pub(super) fn exercise(bar: &mut Bar, dir: &Path, log: &mut Vec<Value>) -> Result<()> {
    assert!(bar.safe && bar.hwnd.is_invalid());
    let saved = bar.cfg.clone();
    let original = bar.screen;
    let portable = bar.devices.state.portable;
    bar.close(false);
    for (dp, w, h, glass, size) in [
        (1., 1920., 1080., true, 100),
        (1.25, 1536., 864., false, 150),
        (1.5, 1024., 576., true, 150),
        (2., 800., 500., false, 80),
        (3., 1280., 720., true, 110),
    ] {
        bar.cfg = saved.clone();
        bar.cfg.panel_colors = Palette::default();
        bar.cfg.music = true;
        bar.cfg.glass = glass;
        bar.cfg.islands = true;
        bar.devices.state.portable = dp != 1.;
        bar.cfg.sizes.panel = size;
        if size == 150 {
            bar.cfg.bottom = 1.;
            bar.cfg.sizes.icon = 32;
            bar.cfg.sizes.spacing = 6;
            bar.cfg.sizes.gap = 3;
            bar.cfg.sizes.menus = 95;
        }
        let styles = bar.cfg.themes.clone();
        let accent = bar.cfg.accent;
        let sizes = bar.cfg.sizes;
        bar.sync_sizes();
        let screen = Screen {
            width: (w * dp) as i32,
            height: (h * dp) as i32,
            dpi: dp,
            ..original
        };
        bar.reset_screen(screen)?;
        settle(bar)?;
        let idle = bar.shown;
        bar.switch("look");
        settle(bar)?;
        let before = bar.renderer.surface.pixels().to_vec();
        let mut ok = bar.click_id("s:colors") && bar.page == "colors";
        bar.render(Instant::now())?;
        ok &= before == bar.renderer.surface.pixels();
        drop(before);
        settle(bar)?;
        let panel = bar
            .menu
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?
            .1;
        let fixed = |b: &Bar| b.menu.as_ref().is_some_and(|(_, p)| *p == panel) && b.shown == idle;
        ok &= fixed(bar)
            && idle
                .iter()
                .filter(|p| p.alpha > 0.5)
                .all(|p| p.rect().y > panel.bottom);
        check(log, "entry", dp, ok);

        let mut ok = click(bar, "color:swatch:3")? && all(bar, |p| p.rgb == 0xf5f6fb);
        let id = "color:track:2";
        let (x, y) = point(bar, id, 0.5)?;
        let (left, _) = point(bar, id, 0.01)?;
        let (right, _) = point(bar, id, 0.99)?;
        bar.mouse_down(x, y, 0);
        bar.mouse_move(left - 8., y);
        bar.mouse_up(left - 8., y, 0);
        settle(bar)?;
        ok &= fixed(bar) && all(bar, |p| p.transparency == 0);
        if dp == 1. {
            save(bar, dir, "colors-light")?;
        }
        let white = bar.cfg.panel_colors;
        bar.mouse_down(x, y, 0);
        bar.mouse_move(right + 9., y);
        settle(bar)?;
        ok &= fixed(bar) && all(bar, |p| p.transparency == 100);
        if dp == 1. {
            save(bar, dir, "colors-clear")?;
        }
        ok &= bar.key_down(27, false, false);
        settle(bar)?;
        ok &= bar.cfg.panel_colors == white && fixed(bar);
        bar.mouse_down(x, y, 0);
        bar.mouse_up(x, y, 0);
        settle(bar)?;
        ok &= all(bar, |p| p.transparency == 50);
        bar.wheel(x, y, 3);
        ok &= bar.key_down(37, false, false);
        settle(bar)?;
        ok &= all(bar, |p| p.transparency == 52);
        check(log, "opacity-capture-escape", dp, ok);

        let mut ok = click(bar, "color:track:1")? && click(bar, "color:track:0")?;
        ok &= all(bar, |p| p.rgb != 0xf5f6fb && p.transparency == 52);
        ok &= click(bar, "color:hex")? && bar.editor.focus == "color:hex";
        for ch in "#32206E".encode_utf16() {
            bar.character(ch);
        }
        ok &= bar.key_down(13, false, false);
        settle(bar)?;
        ok &= all(bar, |p| p.rgb == 0x32206e && p.transparency == 52) && fixed(bar);
        if dp == 1. {
            save(bar, dir, "colors-custom")?;
        }
        check(log, "picker-hex", dp, ok);

        let mut ok = click(bar, "color:scope:3")? && click(bar, "color:swatch:9")?;
        ok &= bar.cfg.panel_colors.sections[CONTROL].is_some_and(|p| p.rgb == 0x42c7a6)
            && bar.cfg.panel_colors.sections[MUSIC].is_some_and(|p| p.rgb == 0x32206e);
        ok &= click(bar, "color:track:2")? && bar.key_down(36, false, false);
        settle(bar)?;
        if dp == 1. {
            save(bar, dir, "colors-scoped")?;
        }
        ok &= bar.cfg.panel_colors.sections[CONTROL].is_some_and(|p| p.transparency == 0);
        ok &= click(bar, "color:scope:0")? && click(bar, "color:swatch:1")?;
        ok &= all(bar, |p| p.rgb == 0x100d16)
            && bar.cfg.panel_colors.sections[CONTROL].is_some_and(|p| p.transparency == 0)
            && bar.cfg.panel_colors.sections[DATE].is_some_and(|p| p.transparency == 52);
        ok &= click(bar, "color:scope:3")? && click(bar, "color:theme")?;
        ok &= bar.cfg.panel_colors.sections[CONTROL].is_none()
            && bar.cfg.panel_colors.sections[APPS].is_some();
        ok &= click(bar, "color:undo")? && bar.cfg.panel_colors == Palette::default();
        ok &= bar.cfg.sizes == sizes
            && bar.cfg.accent == accent
            && bar.cfg.glass == glass
            && serde_json::to_value(&bar.cfg.themes).ok() == serde_json::to_value(&styles).ok();
        check(log, "scope-and-restore", dp, ok);

        let mut ok = click(bar, "color:scope:0")?
            && click(bar, "color:swatch:7")?
            && click(bar, "color:track:2")?
            && bar.key_down(35, false, false);
        settle(bar)?;
        ok &=
            click(bar, "color:done")? && bar.page.is_empty() && all(bar, |p| p.transparency == 100);
        ok &= click(bar, "s:controls")? && bar.page == "controls";
        bar.close(false);
        settle(bar)?;
        bar.switch("colors");
        settle(bar)?;
        ok &= all(bar, |p| p.transparency == 100)
            && click(bar, "color:theme")?
            && bar.cfg.panel_colors == Palette::default()
            && click(bar, "s:look")?
            && bar.page == "look";
        bar.close(false);
        settle(bar)?;
        check(
            log,
            "transparent-hit-and-reopen",
            dp,
            ok && bar.shown == idle,
        );
    }
    bar.devices.state.portable = portable;
    bar.cfg = saved;
    bar.sync_sizes();
    bar.reset_screen(original)?;
    settle(bar)
}
