//! Exercise the live overlay with a synthetic catalog and no user's data.
use super::*;
use serde_json::{Value, json};
fn click(bar: &mut Bar, id: &str) -> Result<bool> {
    let hit = bar.click_id(id);
    settle(bar)?;
    Ok(hit)
}
pub(super) fn point(bar: &Bar, id: &str, t: f32) -> Result<(f32, f32)> {
    let (l, p) = bar
        .menu
        .as_ref()
        .ok_or_else(|| Error::from_hresult(E_FAIL))?;
    let r =
        l.ui.hits
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| Error::from_hresult(E_FAIL))?
            .rect;
    Ok((
        p.x + (l.pad + r.x + r.w * t) * p.w / (l.ui.width + 2. * l.pad),
        p.rect().y + (l.pad + r.y + r.h * 0.5) * p.h / (l.ui.height + 2. * l.pad),
    ))
}
fn checks(log: &mut Vec<Value>, name: &str, ok: bool) {
    log.push(json!({"id":name,"clicked":ok,"ok":ok}));
}
pub(super) fn exercise(bar: &mut Bar, dir: &Path, log: &mut Vec<Value>) -> Result<()> {
    assert!(bar.safe && bar.hwnd.is_invalid());
    let saved = bar.cfg.clone();
    let original = bar.screen;
    bar.close(false);
    for (dp, w, h) in [
        (1., 1920., 1080.),
        (1.25, 1366., 768.),
        (1.5, 1024., 576.),
        (2., 800., 500.),
        (3., 1280., 720.),
    ] {
        bar.cfg = saved.clone();
        bar.cfg.islands = true;
        bar.cfg.sizes = Default::default();
        bar.cfg.bottom = 4.;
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
        // Press the actual narrow divider, including at fractional scales.
        // Follow each shortcut through the popup's own hit test.
        for (command, page) in [
            ("a:m:3", "sizes"),
            ("a:m:4", "gallery"),
            ("a:m:5", "colors"),
            ("a:m:6", "arrange"),
        ] {
            let p = bar.shown[APPS];
            let l = bar.layers[APPS].as_ref().unwrap();
            let x =
                p.x + (l.pad + bar.cfg.taskbar.offset() - 5.5) * p.w / (l.ui.width + 2. * l.pad);
            let y = p.bottom - p.h / 2.;
            bar.mouse_move(x, y);
            bar.mouse_down(x, y, 1);
            bar.mouse_up(x, y, 1);
            settle(bar)?;
            let ok = bar.page == "appmenu" && click(bar, command)? && bar.page == page;
            bar.close(false);
            bar.leave();
            settle(bar)?;
            checks(
                log,
                &format!("divider-to-{page}-{dp}"),
                ok && bar.shown == idle,
            );
        }
        bar.switch("look");
        settle(bar)?;
        let look = bar.renderer.surface.pixels().to_vec();
        let mut ok = bar.click_id("s:sizes") && bar.page == "sizes";
        bar.render(Instant::now())?;
        checks(
            log,
            &format!("size-entry-first-frame-{dp}"),
            ok && bar.renderer.surface.pixels() == look,
        );
        drop(look);
        settle(bar)?;
        let fixed = bar
            .menu
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_FAIL))?
            .1;
        let overlay = |b: &Bar| {
            b.menu.as_ref().is_some_and(|(_, p)| *p == fixed)
                && b.shown
                    .iter()
                    .filter(|p| p.alpha > 0.5)
                    .all(|p| p.rect().y > fixed.bottom)
        };
        ok &= overlay(bar) && bar.shown == idle;
        if dp == 1. {
            save(bar, dir, "sizes")?;
        }
        for (index, id) in ["size:preset:2", "size:preset:0", "size:preset:1"]
            .iter()
            .enumerate()
        {
            ok &= click(bar, id)? && overlay(bar);
            let name = ["sizes-large", "sizes-compact", "sizes-default"][index];
            if dp == 1. && index < 2 {
                save(bar, dir, name)?;
            }
            ok &= [125, 90, 100][index] == bar.cfg.sizes.panel;
        }
        let (x, y) = point(bar, "size:track:0", 0.9)?;
        bar.mouse_down(x, y, 0);
        bar.mouse_move(x + 400., y);
        settle(bar)?;
        ok &= overlay(bar) && bar.cfg.sizes.panel == 150 && bar.key_down(27, false, false);
        settle(bar)?;
        ok &= bar.cfg.sizes.panel == 100 && bar.page == "sizes" && bar.shown == idle;
        checks(log, &format!("size-undo-and-presets-{dp}"), ok);
        for i in 0..6 {
            let id = format!("size:track:{i}");
            let (x, y) = point(bar, &id, 0.)?;
            let (end, _) = point(bar, &id, 0.98)?;
            let mut ok = bar.target(x + 2., y).is_some_and(|t| t.id == id);
            bar.mouse_down(x + 2., y, 0);
            for j in 1..=4 {
                bar.mouse_move(x + (end - x) * j as f32 / 4., y);
                settle(bar)?;
                ok &= overlay(bar) && bar.press.is_some();
            }
            bar.mouse_up(end + 40., y, 0);
            settle(bar)?;
            let read = |b: &Bar| {
                [
                    b.cfg.sizes.panel,
                    b.cfg.sizes.icon,
                    b.cfg.sizes.spacing,
                    b.cfg.sizes.gap,
                    b.cfg.bottom as u8,
                    b.cfg.sizes.menus,
                ][i]
            };
            let max = [150, 32, 20, 22, 24, 125][i];
            ok &= bar.press.is_none() && read(bar) == max && overlay(bar);
            bar.wheel(x + 15., y, -1);
            settle(bar)?;
            ok &= read(bar) < max && click(bar, &format!("size:more:{i}"))? && read(bar) == max;
            ok &= click(bar, &format!("size:less:{i}"))? && read(bar) < max;
            ok &= bar.key_down(39, false, false) && read(bar) == max;
            settle(bar)?;
            checks(log, &format!("size-slider-{i}-{dp}"), ok);
        }
        if dp == 1. || dp == 2. {
            save(bar, dir, &format!("sizes-max-{dp}"))?;
        }
        let large = bar.shown;
        let mut ok = click(bar, "size:done")? && bar.page.is_empty() && large == bar.shown;
        let centers = icon_points(bar, "a:t:");
        ok &= centers.len() >= 4
            && centers
                .iter()
                .all(|(id, x, y)| bar.target(*x, *y).is_some_and(|t| t.id == *id));
        if let [(_, x, y), (_, dx, dy), ..] = &centers[..] {
            bar.mouse_down(*x, *y, 0);
            bar.mouse_move(*dx, *dy);
            ok &= bar.apps.drag_active() && bar.key_down(27, false, false);
            settle(bar)?;
            ok &= icon_points(bar, "a:t:") == centers;
            bar.mouse_down(*x, *y, 1);
            bar.mouse_up(*x, *y, 1);
            settle(bar)?;
            ok &= bar.page == "appmenu"
                && bar
                    .menu
                    .as_ref()
                    .is_some_and(|(_, p)| p.bottom < large[APPS].rect().y && p.rect().y >= 1.);
            bar.close(false);
            settle(bar)?;
        }
        bar.switch("look");
        settle(bar)?;
        ok &= click(bar, "s:sizes")? && click(bar, "size:preset:1")? && bar.shown == idle;
        ok &= click(bar, "size:undo")? && bar.shown == large && bar.cfg.sizes.menus == 125;
        ok &= click(bar, "s:look")? && bar.page == "look";
        bar.close(false);
        settle(bar)?;
        checks(log, &format!("size-hit-drag-and-context-{dp}"), ok);
    }
    bar.cfg = saved;
    bar.sync_sizes();
    bar.reset_screen(original)?;
    settle(bar)
}
