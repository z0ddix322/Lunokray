//! Render test frames from the application's own display list only. No desktop capture.
#[cfg(test)]
mod color_guide;
mod colors;
#[cfg(test)]
mod edition;
mod experience;
#[cfg(test)]
mod reel;
mod sizing;
mod taskbar;
mod wave;
use crate::{bar::Bar, layout::*, shell::Screen};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::Foundation::*,
    core::{Error, Result},
};
fn write(path: &Path, name: &str, buf: &[u8]) -> Result<()> {
    fs::write(path.join(name), buf).map_err(|_| Error::from_hresult(E_FAIL))
}
fn save(bar: &Bar, dir: &Path, name: &str) -> Result<()> {
    if crate::i18n::language() != crate::i18n::Language::Russian
        && bar.safe
        && bar.hwnd.is_invalid()
    {
        let mut lines = std::collections::BTreeSet::new();
        for l in bar
            .layers
            .iter()
            .flatten()
            .chain(bar.menu.iter().map(|(l, _)| l))
        {
            for op in &l.ui.ops {
                use crate::ui::Draw;
                if let Draw::Text(_, s, ..) | Draw::Field(_, _, _, s, ..) = op
                    && s.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё'))
                {
                    lines.insert(s.clone());
                }
            }
            for h in &l.ui.hits {
                if h.tip.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')) {
                    lines.insert(h.tip.clone());
                }
            }
        }
        // Language choices always use their native names, including the tooltip.
        // Keep checking every other string in this view and all other views.
        if name == "personal" {
            lines.remove(crate::i18n::Language::Russian.label());
        }
        if !lines.is_empty() {
            use std::io::Write;
            if let Ok(mut report) = fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(dir.join("localization.txt"))
            {
                for text in lines {
                    let _ = writeln!(report, "{name}\t{text}");
                }
            }
        }
    }
    if std::env::var_os("LUNOKRAY_REVIEW_COMPACT").is_some()
        && !matches!(
            name,
            "dock"
                | "arrange"
                | "clips"
                | "launcher"
                | "search"
                | "tray"
                | "notices_access"
                | "hotkeys"
                | "look"
                | "wave"
                | "wave-custom"
                | "browser-pill"
                | "browser-hover"
                | "music-file-hover"
        )
    {
        return Ok(());
    }
    let pixels = bar.renderer.surface.pixels();
    if matches!(
        name,
        "style"
            | "gallery"
            | "gallery-tiles"
            | "controls-tiles"
            | "personal"
            | "pointers"
            | "pointers-confirm"
            | "look-glass"
            | "file-search"
            | "file-launcher"
            | "notices_access"
            | "colors"
            | "colors-light"
            | "colors-clear"
            | "colors-custom"
            | "island-desktop"
            | "island-laptop"
            | "music-file-hover"
            | "music-file-pressed"
            | "colors-scoped"
            | "sizes"
            | "sizes-large"
            | "sizes-compact"
            | "spaces"
            | "spaces-ready"
            | "idle"
            | "arrange"
            | "clips"
            | "search"
            | "tray"
            | "hotkeys"
            | "launcher"
            | "look"
            | "controls"
            | "pin-launcher"
            | "taskbar"
            | "dock"
            | "wave"
            | "system_tools"
            | "music-playing"
            | "context-app"
            | "context-taskbar"
            | "peek-three"
            | "peek-one"
            | "browser-pill"
            | "wave-custom"
            | "browser-hover"
            | "playing-strip"
            | "snow"
            | "calendar"
            | "outputs"
            | "context-start"
            | "dock-moving"
    ) {
        write(dir, &format!("{name}.bgra"), pixels)?;
    }
    let (width, height, _, _) = bar.screen.canvas();
    let mut result = Vec::with_capacity(54 + pixels.len());
    result.extend(b"BM");
    result.extend((54 + pixels.len() as u32).to_le_bytes());
    result.extend([0; 4]);
    result.extend(54u32.to_le_bytes());
    result.extend(40u32.to_le_bytes());
    result.extend(width.to_le_bytes());
    result.extend((-height).to_le_bytes());
    result.extend([1, 0, 32, 0]);
    result.extend([0; 24]);
    let bg = [88u8, 68, 61];
    for pix in pixels.as_chunks::<4>().0 {
        for i in 0..3 {
            result
                .push((pix[i] as u32 + (255 - pix[3] as u32) * bg[i] as u32 / 255).min(255) as u8);
        }
        result.push(255);
    }
    write(dir, &format!("{name}.bmp"), &result)
}
fn settle(bar: &mut Bar) -> Result<()> {
    bar.render(Instant::now())?;
    // The test renderer can advance to an animation's end immediately. Input
    // uses Instant::now(), so its clock must also see the completed transition.
    let now = Instant::now();
    let span = bar.motion.length.max(Duration::from_millis(310));
    bar.render(now.max(bar.motion.since + span))?;
    bar.motion.since = bar.motion.since.min(now - span);
    Ok(())
}
impl Bar {
    fn hit_center(&self, which: &str) -> Option<(f32, f32)> {
        let layers = self.menu.iter().map(|(layer, p)| (layer, *p)).chain(
            self.layers
                .iter()
                .zip(self.shown)
                .filter_map(|(l, p)| l.as_ref().map(|l| (l, p))),
        );
        for (l, p) in layers {
            let Some(hit) = l.ui.hits.iter().find(|h| h.id == which) else {
                continue;
            };
            let r = hit.rect;
            let x = p.x + (l.pad + r.x + r.w / 2.) * p.w / (l.ui.width + l.pad * 2.);
            let y = p.rect().y + (l.pad + r.y + r.h / 2.) * p.h / (l.ui.height + l.pad * 2.);
            return (self.target(x, y)?.id == which).then_some((x, y));
        }
        None
    }
    pub(crate) fn click_id(&mut self, which: &str) -> bool {
        let Some((x, y)) = self.hit_center(which) else {
            return false;
        };
        self.motion.since = Instant::now() - Duration::from_secs(2);
        self.mouse_move(x, y);
        self.mouse_down(x, y, 0);
        self.mouse_up(x, y, 0);
        true
    }
}
/// Drive the same hit-testing and event path as a real mouse using only
/// disposable preferences and synthetic sources. No desktop or network I/O.
fn exercise_panels(bar: &mut Bar, dir: &Path, actions: &mut Vec<serde_json::Value>) -> Result<()> {
    let base = bar.cfg.clone();
    fn click(bar: &mut Bar, id: &str) -> Result<bool> {
        let hit = bar.click_id(id);
        settle(bar)?;
        Ok(hit)
    }
    fn check(list: &mut Vec<serde_json::Value>, id: &str, ok: bool) {
        list.push(serde_json::json!({"id":id,"clicked":ok,"ok":ok}));
    }
    let has = |bar: &Bar, slot: usize, prefix: &str| {
        bar.layers[slot]
            .as_ref()
            .is_some_and(|l| l.ui.hits.iter().any(|h| h.id.starts_with(prefix)))
    };
    let point = |bar: &Bar, id: &str, rx: f32, ry: f32| -> Option<(f32, f32)> {
        let l = bar.layers[CONTROL].as_ref()?;
        let pos = bar.shown[CONTROL];
        let r = l.ui.hits.iter().find(|h| h.id == id)?.rect;
        Some((
            pos.x + (r.x + l.pad + r.w * rx) * pos.w / (l.ui.width + l.pad * 2.),
            pos.rect().y + (r.y + l.pad + r.h * ry) * pos.h / (l.ui.height + l.pad * 2.),
        ))
    };
    bar.switch("controls");
    settle(bar)?;
    let start = bar.devices.state.brightness;
    let mut ok =
        click(bar, "s:light")? && bar.devices.state.brightness == start && bar.press.is_none();
    if let Some((x, y)) = point(bar, "s:light", 0.5, 23. / 170.) {
        bar.mouse_down(x, y, 0);
        bar.mouse_up(x, y, 0);
        settle(bar)?;
        ok &= bar.devices.state.brightness == Some(50);
        bar.wheel(x, y, 1);
        settle(bar)?;
        ok &= bar.devices.state.brightness == Some(53);
    } else {
        ok = false
    }
    check(actions, "brightness-neutral-drag-wheel", ok);
    for (id, shot, expected) in [
        ("s:net", "wifi-details", crate::quick::Link::Network),
        ("s:bt", "bluetooth-details", crate::quick::Link::Bluetooth),
        ("quick:lock", "lock-gate", crate::quick::Link::Lock),
    ] {
        let mut ok = click(bar, id)? && bar.page == "links" && bar.link_page == expected;
        if expected != crate::quick::Link::Lock {
            ok &= click(bar, "quick:radio")?;
        } else {
            ok &= has(bar, CONTROL, "quick:confirm-lock");
        }
        save(bar, dir, shot)?;
        ok &= click(bar, "s:controls")? && bar.page == "controls";
        check(actions, shot, ok);
    }
    let mut ok = click(bar, "s:power")? && bar.page == "quick_power";
    if let (Some((x, y)), Some((end, _))) = (
        point(bar, "quick:slider", 0.2, 0.5),
        point(bar, "quick:slider", 0.5, 0.5),
    ) {
        bar.mouse_down(x, y, 0);
        bar.mouse_move(end, y);
        bar.mouse_up(end, y, 0);
        settle(bar)?;
        ok &= bar.devices.state.brightness == Some(50) && bar.press.is_none();
    } else {
        ok = false
    }
    ok &= click(bar, "s:controls")? && bar.page == "controls";
    check(actions, "power-slider", ok);
    let mut ok = click(bar, "s:audio")? && bar.page == "outputs";
    ok &= click(bar, "out:input")?
        && bar.routing.flow == crate::outputs::Flow::Input
        && !bar.routing.busy();
    save(bar, dir, "microphones")?;
    ok &= click(bar, "out:playback")? && bar.routing.flow == crate::outputs::Flow::Playback;
    ok &= click(bar, "out:back")? && bar.page == "controls";
    check(actions, "switch-device-lists", ok);
    let mut ok = click(bar, "s:look")? && bar.page == "look";
    ok &= click(bar, "s:calm")? && bar.cfg.motion && bar.cfg.calm;
    ok &= click(bar, "s:motion")? && !bar.cfg.motion;
    ok &= click(bar, "s:calm")? && bar.cfg.spring_enabled();
    ok &= click(bar, "s:calm")? && bar.cfg.motion && !bar.cfg.calm && !bar.cfg.spring;
    check(actions, "three-motion-settings", ok);
    let mut ok = click(bar, "s:themes")? && bar.page == "themes";
    ok &= click(bar, "theme:catalogue")?;
    save(bar, dir, "theme-catalogue")?;
    ok &= click(bar, "theme:jump:22")? && click(bar, "theme:dot:4")?;
    ok &= bar.theme_choice(CONTROL, "themes").design == 4;
    ok &= click(bar, "theme:catalogue")?;
    bar.key_down(39, false, false);
    bar.key_down(13, false, false);
    settle(bar)?;
    ok &= bar.theme_choice(CONTROL, "themes").design == 0 && bar.cfg.themes == base.themes;
    check(actions, "theme-catalogue-and-jump", ok);
    let mut ok = true;
    for id in [
        "theme:g:4",
        "theme:target:next",
        "theme:target:next",
        "theme:design:next",
        "theme:design:next",
        "theme:c:2",
        "theme:wall",
    ] {
        ok &= click(bar, id)?;
    }
    ok &= bar.cfg.themes == base.themes;
    save(bar, dir, "theme-editor")?;
    ok &= click(bar, "theme:apply")? && bar.page == "look";
    ok &= bar.theme_choice(DATE, "calendar").design == 2
        && bar.theme_choice(DATE, "clock").design == 0
        && bar.theme_choice(CONTROL, "look").design == 0;
    bar.switch("calendar");
    settle(bar)?;
    save(bar, dir, "theme-calendar")?;
    check(actions, "theme-only-calendar", ok);
    bar.switch("themes");
    settle(bar)?;
    let mut ok =
        click(bar, "theme:g:0")? && click(bar, "theme:design:prev")? && click(bar, "theme:apply")?;
    ok &= bar.page == "themes" && bar.cfg.themes.overrides() == 1;
    ok &= click(bar, "theme:apply")? && bar.page == "look" && bar.cfg.themes.overrides() == 0;
    ok &= (0..N).all(|slot| bar.theme_choice(slot, "").design == 6);
    check(actions, "theme-overwrite-confirmation", ok);
    for step in 0..7 {
        bar.switch("themes");
        settle(bar)?;
        let mut ok = click(bar, "theme:design:next")? && click(bar, "theme:apply")?;
        ok &= bar.theme_choice(CONTROL, "controls").design == step;
        bar.switch("controls");
        settle(bar)?;
        save(bar, dir, &format!("theme-{step}"))?;
        check(actions, &format!("style-{step}"), ok);
    }
    bar.cfg = base.clone();
    bar.repaint();
    bar.close(false);
    settle(bar)?;
    let mut ok = (!bar.cfg.islands || click(bar, "s:controls")?)
        && click(bar, "s:notices")?
        && bar.page == "notices";
    ok &= click(bar, "notice:access")? && bar.page == "notices_access";
    save(bar, dir, "notice-options")?;
    ok &= click(bar, "notice:banners")? && !bar.cfg.notice_banners;
    ok &= click(bar, "notice:banners")? && bar.cfg.notice_banners;
    ok &= click(bar, "s:notices")? && bar.page == "notices";
    bar.planner_notice(
        crate::ui::Alarm::Timer,
        crate::i18n::tr("Таймер завершён  ·  15:00").into(),
    );
    settle(bar)?;
    ok &= click(bar, "notice:view:3")? && bar.page == "clock";
    bar.switch("notices");
    settle(bar)?;
    ok &= click(bar, "notice:hide:3")? && !has(bar, CONTROL, "notice:hide:3");
    ok &= click(bar, "notice:clear")? && has(bar, CONTROL, "notice:hide:");
    ok &= click(bar, "notice:clear")? && !has(bar, CONTROL, "notice:hide:");
    ok &= !bar.cfg.windows_notices;
    save(bar, dir, "notices-empty")?;
    check(actions, "notification-feed", ok);
    bar.close(false);
    settle(bar)?;
    // Banner transition must leave all four capsules stationary and use
    // the same rect for pixels and clicks. Its close button keeps the item.
    let mut banner_ok = true;
    for close in [true, false] {
        let idle = bar.shown;
        bar.planner_notice(
            crate::ui::Alarm::Calendar(chrono::Local::now().date_naive()),
            crate::i18n::tr("17:30  ·  Прогулка у реки").into(),
        );
        if let Some(birth) = bar
            .toast
            .as_ref()
            .and_then(|n| n.banner.as_ref().map(|b| b.born))
        {
            for frame in 0..=16 {
                bar.render(birth + Duration::from_millis(frame * 16))?;
                banner_ok &= bar.shown == idle;
            }
            if !close {
                save(bar, dir, "notice-banner")?;
            }
            let p = bar.toast.as_ref().unwrap().place;
            let x = p.x + if close { p.w - 24. } else { p.w * 0.5 };
            let y = p.bottom - p.h * 0.5;
            bar.mouse_down(x, y, 0);
            bar.mouse_up(x, y, 0);
            settle(bar)?;
            banner_ok &= bar.toast.is_none()
                && if close {
                    bar.page.is_empty() && bar.notices.unread() == 1
                } else {
                    bar.page == "calendar" && bar.notices.unread() == 1
                };
        } else {
            banner_ok = false
        }
    }
    check(actions, "banner-motion-open-and-dismiss", banner_ok);
    bar.close(false);
    settle(bar)?;
    bar.sound.preview_music(false);
    bar.dirty(MUSIC);
    settle(bar)?;
    save(bar, dir, "playing-strip")?;
    bar.switch("music");
    settle(bar)?;
    save(bar, dir, "music-playing")?;
    let mut cover_ok = true;
    for id in ["m:file", "m:pip", "m:close"] {
        let Some((x, y)) = bar.hit_center(id) else {
            cover_ok = false;
            continue;
        };
        bar.mouse_move(x, y);
        settle(bar)?;
        cover_ok &= bar.hover == id;
        if id == "m:file" {
            save(bar, dir, "music-file-hover")?;
        }
        bar.mouse_down(x, y, 0);
        settle(bar)?;
        cover_ok &= bar.press.as_ref().is_some_and(|p| p.target.id == id);
        if id == "m:file" {
            save(bar, dir, "music-file-pressed")?;
        }
        bar.cancel_press();
        settle(bar)?;
        cover_ok &= bar.press.is_none() && bar.page == "music";
    }
    check(actions, "music-cover-hover-press-cancel", cover_ok);
    let mut ok = click(bar, "m:lyrics")? && bar.page == "music";
    save(bar, dir, "lyrics")?;
    ok &= click(bar, "m:lyrics")? && bar.page == "music";
    check(actions, "lyrics-toggle", ok);
    bar.close(false);
    settle(bar)?;
    bar.cfg = base;
    bar.repaint();
    Ok(())
}

fn icon_points(bar: &Bar, prefix: &str) -> Vec<(String, f32, f32)> {
    let Some((layer, pos)) = (if bar.centered_apps() && !prefix.starts_with("a:t:") {
        bar.menu.as_ref().map(|(layer, p)| (layer, *p))
    } else {
        bar.layers[APPS].as_ref().map(|l| (l, bar.shown[APPS]))
    }) else {
        return vec![];
    };
    let sx = pos.w / (layer.ui.width + 2. * layer.pad);
    let sy = pos.h / (layer.ui.height + 2. * layer.pad);
    layer
        .ui
        .hits
        .iter()
        .filter(|h| h.id.starts_with(prefix))
        .map(|h| {
            let r = h.rect;
            (
                h.id.clone(),
                pos.x + (layer.pad + r.x + r.w / 2.) * sx,
                pos.rect().y + (layer.pad + r.y + r.h / 2.) * sy,
            )
        })
        .collect()
}
fn photo_examples(n: usize) -> crate::apps::PeekGroup {
    use crate::apps::{PeekGroup, PeekWindow};
    PeekGroup {
        name: crate::i18n::tr("Фото").into(),
        icon: None,
        windows: (0..n)
            .map(|i| PeekWindow {
                title: crate::i18n::tr(["Фото", "Закат — Фото", "Фото"][i]).into(),
                handle: i as isize + 1,
                pid: 201,
                active: i == 0,
                minimized: i == 2,
                maximized: i == 0,
                can_maximize: true,
                can_minimize: true,
            })
            .collect(),
    }
}

// Right and left clicks use the same presentation-space rectangles. Only
// internal destinations are chosen by this safe fixture. No Windows command.
fn exercise_context(bar: &mut Bar, dir: &Path, actions: &mut Vec<serde_json::Value>) -> Result<()> {
    use crate::{
        peek::Popup,
        ui::{Draw, Rect},
    };
    let mut crops = serde_json::Map::new();
    let mut snap = |bar: &Bar, name: &str, p: Place| -> Result<()> {
        crops.insert(name.into(), serde_json::json!([p.x, p.rect().y, p.w, p.h]));
        save(bar, dir, name)
    };
    let before = bar.cfg.clone();
    bar.toast = None;
    bar.cfg.order = default_order();
    bar.cfg.glass = true;
    bar.cfg.glass_level = 2;
    bar.cfg.islands = false;
    bar.cfg.accent = 7;
    bar.leave();
    bar.reposition(0, true);
    bar.repaint();
    settle(bar)?;
    let icon = icon_points(bar, "a:t:")[0].0.clone();
    for (id, name, title, min) in [
        ("s:launcher", "context-start", "Пуск", 15),
        ("s:search", "context-search", "Поиск", 4),
        ("s:windows", "context-tasks", "Представление задач", 5),
        ("s:speaker", "context-sound", "Звук", 4),
        ("s:controls", "context-network", "Сеть", 3),
        ("s:clock", "context-clock", "Дата и время", 3),
        ("s:tray", "context-tray", "Системный трей", 3),
        ("s:lang", "context-language", "Язык и раскладка", 4),
        ("s:hub", "context-hub", "Быстрый доступ", 4),
        ("s:notices", "context-notices", "Уведомления", 3),
        ("m:pill", "context-media", "Музыка и видео", 4),
        ("s:bt", "context-bluetooth", "Bluetooth", 3),
        ("s:power", "context-power", "Питание", 3),
        ("s:light", "context-display", "Экран", 3),
        (icon.as_str(), "context-app", "", 2),
        ("", "context-taskbar", "Панель задач", 3),
    ] {
        if matches!(id, "s:bt" | "s:power" | "s:light") {
            bar.switch("controls");
            settle(bar)?;
        }
        let at = if id.is_empty() {
            let p = bar.shown[APPS];
            (1..(p.w as usize))
                .map(|dx| (p.x + dx as f32, p.bottom - p.h / 2.))
                .find(|&(x, y)| {
                    bar.target(x, y)
                        .is_some_and(|t| t.index == APPS && t.id.is_empty())
                })
        } else {
            bar.layers.iter().enumerate().find_map(|(i, l)| {
                let layer = l.as_ref()?;
                let hit = layer.ui.hits.iter().find(|h| h.id == id)?;
                let p = bar.shown[i];
                let r = hit.rect;
                Some((
                    p.x + (layer.pad + r.x + r.w / 2.) * p.w / (layer.ui.width + layer.pad * 2.),
                    p.rect().y
                        + (layer.pad + r.y + r.h / 2.) * p.h / (layer.ui.height + layer.pad * 2.),
                ))
            })
        };
        let mut ok = false;
        if let Some((x, y)) = at {
            bar.mouse_move(x, y);
            bar.mouse_down(x, y, 1);
            bar.mouse_up(x, y, 1);
            settle(bar)?;
            if let Some((l, p)) = &bar.menu {
                let buttons: Vec<_> =
                    l.ui.hits
                        .iter()
                        .filter(|h| h.id.starts_with("a:m:"))
                        .collect();
                ok = bar.page == "appmenu"
                    && buttons.len() >= min
                    && p.rect().y >= 0.
                    && (title.is_empty()
                        || l.ui
                            .ops
                            .iter()
                            .any(|op| matches!(op, Draw::Text(_, text, ..) if text == crate::i18n::tr(title))));
                let mut hit = None;
                for (i, b) in buttons.iter().enumerate() {
                    let r = b.rect;
                    let bx = p.x + (l.pad + r.x + r.w * 0.5) * p.w / (l.ui.width + 2. * l.pad);
                    let by =
                        p.rect().y + (l.pad + r.y + r.h * 0.5) * p.h / (l.ui.height + 2. * l.pad);
                    ok &= bar.target(bx, by).is_some_and(|t| t.id == b.id);
                    if (matches!(id, "s:speaker" | "s:lang") && i == 3) || (id.is_empty() && i == 2)
                    {
                        hit = Some((bx, by))
                    }
                }
                snap(bar, name, *p)?;
                if let Some((bx, by)) = hit {
                    bar.motion.since = Instant::now() - Duration::from_secs(2);
                    bar.mouse_move(bx, by);
                    bar.mouse_down(bx, by, 0);
                    bar.mouse_up(bx, by, 0);
                    settle(bar)?;
                    ok &= if id == "s:lang" {
                        bar.page == "arrange"
                    } else if id == "s:speaker" {
                        bar.page == "outputs"
                    } else {
                        bar.page == "look"
                    };
                } else {
                    ok &= bar.key_down(27, false, false) && bar.page.is_empty();
                }
            }
        }
        actions.push(serde_json::json!({"id":name,"clicked":at.is_some(),"ok":ok}));
        bar.close(false);
        bar.leave();
        settle(bar)?;
    }
    for (n, name) in [(1, "peek-one"), (3, "peek-three")] {
        let group = photo_examples(n);
        let (_, x, y) = icon_points(bar, "a:t:")[0];
        let pop = Popup::new(
            icon.clone(),
            group,
            bar.screen.logical(),
            Rect::new(x - 18., y - 22., 36., 44.),
            Instant::now(),
            false,
        );
        bar.peek = Some(pop);
        bar.repaint();
        settle(bar)?;
        let p = bar.peek.as_ref().unwrap();
        let ui = &p.layer.as_ref().unwrap().ui;
        let count = ui
            .ops
            .iter()
            .filter(|op| matches!(op,Draw::Text(_,s,..) if s==crate::i18n::tr("Фото")))
            .count();
        let has_count = ui
            .ops
            .iter()
            .any(|op| matches!(op,Draw::Text(_,s,..) if s=="1 окно"||s=="3 окна"));
        let ok = count == usize::from(n == 1)
            && !has_count
            && ui
                .ops
                .iter()
                .filter(|op| matches!(op, Draw::Art(..)))
                .count()
                == n
            && p.shown() == n
            && ui
                .hits
                .iter()
                .filter(|h| h.id.starts_with("win:close:"))
                .count()
                == n;
        snap(bar, name, p.place)?;
        actions.push(serde_json::json!({"id":name,"clicked":true,"ok":ok}));
        bar.hide_peek();
    }
    write(
        dir,
        "contexts.json",
        serde_json::Value::Object(crops).to_string().as_bytes(),
    )?;
    bar.cfg = before;
    bar.repaint();
    bar.reposition(0, true);
    settle(bar)
}
fn exercise_icons(bar: &mut Bar, dir: &Path, actions: &mut Vec<serde_json::Value>) -> Result<()> {
    let original = bar.screen;
    let config = bar.cfg.clone();
    bar.cfg.order = default_order();
    bar.cfg.glass = true;
    bar.cfg.glass_level = 2;
    bar.cfg.islands = false;
    bar.cfg.accent = 7;
    let baseline = bar.cfg.order.clone();
    for dpi in [1., 1.25, 1.5, 2., 3.] {
        let width = (if dpi == 1. { 1920. } else { 1280. } * dpi) as i32;
        let mut screen = Screen {
            width,
            height: (720. * dpi) as i32,
            dpi,
            ..original
        };
        if dpi == 1.25 || dpi == 2. {
            screen.left = -width
        }
        bar.cfg.sizes.panel = if dpi == 1.25 { 87 } else { 100 };
        bar.cfg.sizes.gap = if dpi == 1.25 { 5 } else { 7 };
        bar.cfg.motion = dpi != 1.5;
        bar.reset_screen(screen)?;
        settle(bar)?;
        let idle = bar.shown;
        let src = icon_points(bar, "a:t:");
        if src.len() != 6 {
            return Err(Error::from_hresult(E_FAIL));
        }
        let ((_, x, y), (_, dx, dy)) = (&src[0], &src[3]);
        let mut ok = true;
        if dpi == 1. {
            save(bar, dir, "dock-before")?
        }
        bar.mouse_down(*x, *y, 0);
        bar.mouse_move(*x + 2., *y);
        ok &= !bar.apps.drag_active();
        for j in 1..=12 {
            bar.mouse_move(x + (dx - x) * j as f32 / 12., *dy);
            bar.render(Instant::now() + Duration::from_millis(j * 16))?;
            ok &= bar.shown == idle
                && bar.page.is_empty()
                && bar.cfg.order == baseline
                && bar.peek.is_none();
        }
        ok &= bar.apps.drag_active();
        if dpi == 1. {
            save(bar, dir, "dock-moving")?
        }
        bar.mouse_up(*dx, *dy, 0);
        bar.dirty(APPS);
        bar.render(Instant::now() + Duration::from_millis(220))?;
        if dpi == 1. {
            save(bar, dir, "dock-after")?
        }
        let mut expected = src.clone();
        for (i, p) in expected.iter_mut().enumerate().take(4) {
            p.0 = src[(i + 1) % 4].0.clone()
        }
        ok &=
            bar.press.is_none() && !bar.apps.drag_active() && icon_points(bar, "a:t:") == expected;
        ok &= !bar.apps.window_fx.running() && bar.cfg.order == baseline && bar.shown == idle;
        // Final move coalesced with button-up.
        bar.mouse_down(*dx, *dy, 0);
        bar.mouse_up(*x, *y, 0);
        settle(bar)?;
        ok &= icon_points(bar, "a:t:") == src;
        // Cancel by Esc, by leaving the strip, or by losing mouse capture.
        for mode in 0..3 {
            bar.mouse_down(*x, *y, 0);
            bar.mouse_move(*dx, *dy);
            ok &= bar.apps.drag_active();
            match mode {
                0 => {
                    ok &= bar.key_down(27, false, false);
                }
                1 => bar.mouse_up(*dx, *dy - 120., 0),
                _ => bar.cancel_press(),
            }
            bar.mouse_up(*dx, *dy, 0);
            settle(bar)?;
            ok &= bar.press.is_none()
                && !bar.apps.drag_active()
                && bar.shown == idle
                && bar.cfg.order == baseline
                && icon_points(bar, "a:t:") == src;
        }
        actions
            .push(serde_json::json!({"id":format!("reorder-dock-{dpi}"),"clicked":true,"ok":ok}));
    }
    bar.cfg = config;
    bar.reset_screen(original)?;
    settle(bar)?;
    let dock = icon_points(bar, "a:t:");
    bar.switch("launcher");
    settle(bar)?;
    bar.motion.since = Instant::now() - Duration::from_secs(2);
    let first = icon_points(bar, "a:g:");
    if first.len() != 28 {
        return Err(Error::from_hresult(E_FAIL));
    }
    let mut ok = true;
    for (from, to, direction) in [(0, 2, -1), (2, 0, 1)] {
        let (_, x, y) = first[from];
        let (_, dx, dy) = first[to];
        bar.mouse_down(x, y, 0);
        bar.mouse_move(dx, dy);
        ok &= bar.apps.drag_active();
        bar.wheel(dx, dy, direction);
        bar.render(Instant::now())?;
        bar.mouse_up(dx, dy, 0);
        settle(bar)?;
        let current = icon_points(bar, "a:g:");
        ok &= bar.page == "launcher" && !bar.apps.drag_active() && bar.press.is_none();
        if direction < 0 {
            ok &= current.len() == 7 && current.get(2).is_some_and(|p| p.0 == first[0].0);
        } else {
            ok &= current == first
        }
    }
    bar.close(false);
    settle(bar)?;
    ok &= dock == icon_points(bar, "a:t:");
    actions.push(serde_json::json!({"id":"reorder-launcher-cross-page","clicked":true,"ok":ok}));
    Ok(())
}

/// Simulate a full Dock and the non-default apps / date / controls / music
/// arrangement. Interrupt transitions both early and late. Use the actual
/// retained DIB, never the desktop or a user's list of running applications.
fn exercise_interruptions(bar: &mut Bar) -> Result<Vec<serde_json::Value>> {
    let saved = (bar.cfg.clone(), bar.screen);
    let mut reports = vec![];
    bar.cfg.order = default_order();
    bar.cfg.accent = 7;
    bar.cfg.glass_level = 2;
    bar.cfg.motion = true;
    bar.cfg.calm = false;
    bar.apps.preview_pins(13);
    bar.hover.clear();
    bar.toast = None;
    for (width, height, dpi, left, glass) in [
        (1920, 1080, 1.0, 0, false),
        (1920, 1080, 1.25, -1920, true),
        (2560, 1440, 1.50, 0, true),
        (2560, 1440, 2.0, -2560, true),
        (3840, 2160, 3.0, 0, true),
    ] {
        bar.cfg.glass = glass;
        bar.reset_screen(Screen {
            width,
            height,
            left,
            dpi,
            ..saved.1
        })?;
        settle(bar)?;
        let idle = bar.shown;
        let mut frames = 0u32;
        let mut starts = 0u32;
        let mut moved = 0u32;
        let mut flashes = 0u32;
        let mut drift = 0f32;
        let mut overflow = 0f32;
        let mut reversals = 0u32;
        let (sw, sh) = bar.screen.logical();
        for (page, ms) in [
            ("launcher", 24),
            ("controls", 56),
            ("links", 104),
            ("music", 80),
            ("calendar", 128),
            ("notices", 32),
            ("themes", 72),
            ("launcher", 112),
            ("", 40),
            ("launcher", 280),
            ("", 280),
        ] {
            let from = bar.shown;
            let pixels = bar.renderer.surface.pixels().to_vec();
            // The desktop may be busy past the timer's nominal deadline when
            // the next command arrives, but only the last rendered row exists.
            if page == "calendar" {
                bar.motion.since = Instant::now() - Duration::from_secs(1);
            }
            bar.switch(page);
            bar.render(Instant::now())?;
            starts += 1;
            moved += u32::from(from != bar.shown);
            flashes += u32::from(pixels != bar.renderer.surface.pixels());
            let start = bar.motion.since;
            let mut last = bar.shown;
            for t in (8..=ms).step_by(8) {
                bar.render(start + Duration::from_millis(t))?;
                frames += 1;
                for i in 0..N {
                    let p = bar.shown[i];
                    let goal = bar.motion.to[i];
                    drift = drift.max((p.bottom - idle[i].bottom).abs() * dpi);
                    if p.alpha > 0.7 {
                        overflow = overflow.max(
                            (-p.x)
                                .max(-p.rect().y)
                                .max(p.x + p.w - sw)
                                .max(p.bottom - sh)
                                * dpi,
                        );
                    }
                    for (prev, pos, end) in [
                        (last[i].x, p.x, goal.x),
                        (last[i].w, p.w, goal.w),
                        (last[i].h, p.h, goal.h),
                        (last[i].alpha, p.alpha, goal.alpha),
                    ] {
                        if pos < prev.min(end) - 0.0005 || pos > prev.max(end) + 0.0005 {
                            reversals += 1;
                        }
                    }
                }
                last = bar.shown;
            }
        }
        let returned = bar.shown == idle;
        let ok = bar.apps.width() > 0.
            && returned
            && moved == 0
            && flashes == 0
            && drift < 0.01
            && overflow < 0.01
            && reversals == 0;
        reports.push(serde_json::json!({"dpi":dpi,"glass":glass,"starts":starts,
            "samples":frames,"shifted":moved,"changed_first":flashes,"drift_px":drift,
            "overflow_px":overflow,"reversals":reversals,"returned":returned,"ok":ok}));
    }
    bar.apps.preview_pins(6);
    bar.cfg = saved.0;
    bar.reset_screen(saved.1)?;
    settle(bar)?;
    Ok(reports)
}

/// Record only synthetic off-screen frames through the production renderer.
/// A separate encoder can repeat the last frame for each hold time. No screen
/// capture, media discovery, network, real profile, or change to the desktop.
#[cfg(test)]
#[test]
#[ignore = "writes an optional guide into a new LUNOKRAY_GUIDE_DIR"]
fn record_offline_walkthrough() {
    crate::i18n::preview_language();
    use std::io::Write;
    let dir = PathBuf::from(std::env::var_os("LUNOKRAY_GUIDE_DIR").expect("new output folder"));
    fs::create_dir(&dir).unwrap();
    let data = dir.join("scratch");
    fs::create_dir(&data).unwrap();
    let screen = Screen {
        width: 1408,
        height: 792,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let (width, height, _, _) = screen.canvas();
    let mut bar = Bar::new(HWND::default(), screen, data, true, false).unwrap();
    bar.apps.demo_catalogue();
    bar.cfg.wallpaper_palette = 3;
    bar.cfg.live_desktop = true;
    bar.cfg.order = default_order();
    bar.lang = crate::i18n::pick("RU", "EN", "中").into();
    bar.sound.preview_music(false);
    bar.reset_screen(screen).unwrap();
    settle(&mut bar).unwrap();
    assert!(bar.safe && !bar.review && bar.hwnd.is_invalid() && bar.guard.is_none());
    let mut file = fs::File::create_new(dir.join("walkthrough.bgra")).unwrap();
    crate::desktop_menu::record_samples(&dir).unwrap();
    let mut repeats = vec![];
    let mut cues = vec![];
    let mut index = 0;
    for (command, pause) in [
        ("idle", 16),
        ("icons", 21),
        ("thumbnails", 42),
        ("s:launcher", 27),
        ("pin", 32),
        ("context", 43),
        ("dismiss", 7),
        ("s:controls", 37),
        ("s:bt", 25),
        ("s:controls", 6),
        ("s:audio", 20),
        ("out:input", 23),
        ("out:back", 7),
        ("s:look", 23),
        ("s:taskbar", 32),
        ("task:align", 28),
        ("task:align", 12),
        ("s:look", 12),
        ("s:style", 32),
        ("s:look", 9),
        ("s:personal", 31),
        ("s:spaces", 20),
        ("space:slot:2", 12),
        ("space:add", 18),
        ("space:pick:0", 11),
        ("space:pick:3", 11),
        ("space:pick:4", 14),
        ("space:ok", 19),
        ("space:quiet", 23),
        ("s:hub", 17),
        ("s:look", 13),
        ("s:gallery", 29),
        ("gallery:next", 16),
        ("gallery:next", 24),
        ("gallery:open", 44),
        ("dismiss", 6),
        ("s:calendar", 32),
        ("dismiss", 8),
        ("m:pill", 26),
        ("m:lyrics", 39),
        ("m:lyrics", 8),
        ("m:close", 6),
        ("alarm", 24),
        ("feed", 32),
        ("s:close", 14),
    ] {
        cues.push(serde_json::json!({"action":command,"start":index}));
        if command == "pin" {
            let (id, x, y) = icon_points(&bar, "a:g:")[10].clone();
            let (l, p) = if bar.centered_apps() {
                bar.menu.as_ref().map(|(layer, p)| (layer, *p)).unwrap()
            } else {
                (bar.layers[APPS].as_ref().unwrap(), bar.shown[APPS])
            };
            let dx = p.x
                + (l.pad + crate::apps::GRID_PIN_X + 2. * crate::apps::STEP) * p.w
                    / (l.ui.width + 2. * l.pad);
            let dy = p.rect().y + (l.pad + l.ui.height - 23.) * p.h / (l.ui.height + 2. * l.pad);
            bar.mouse_down(x, y, 0);
            for n in 0..=23 {
                let t = n as f32 / 23.;
                let u = t * t * (3. - 2. * t);
                bar.mouse_move(x + (dx - x) * u, y + (dy - y) * u);
                bar.render(Instant::now() + Duration::from_millis(34))
                    .unwrap();
                file.write_all(bar.renderer.surface.pixels()).unwrap();
                let count = if n == 23 { 26 } else { 1 };
                repeats.push(count);
                index += count;
            }
            assert_eq!(bar.apps.pin_cursor, Some(2));
            bar.mouse_up(dx, dy, 0);
            bar.render(Instant::now()).unwrap();
            let birth = bar.motion.since;
            for n in 0..=9 {
                bar.render(birth + Duration::from_secs_f64(n as f64 / 30.))
                    .unwrap();
                file.write_all(bar.renderer.surface.pixels()).unwrap();
                let count = if n == 9 { pause } else { 1 };
                repeats.push(count);
                index += count;
            }
            assert_eq!(icon_points(&bar, "a:t:")[2].0, id.replace("a:g:", "a:t:"));
            bar.toast = None;
            bar.repaint();
            settle(&mut bar).unwrap();
            continue;
        }
        if command == "icons" {
            let at = icon_points(&bar, "a:t:");
            let (_, x, y) = at[0];
            let (_, dx, dy) = at[4];
            let original = bar.shown;
            bar.mouse_down(x, y, 0);
            for n in 0..=26 {
                let t = n as f32 / 26.;
                let u = t * t * (3. - 2. * t);
                bar.mouse_move(x + (dx - x) * u, y - 2. * 4. * u * (1. - u));
                bar.dirty(APPS);
                bar.render(Instant::now() + Duration::from_millis(34))
                    .unwrap();
                assert_eq!(bar.shown, original);
                file.write_all(bar.renderer.surface.pixels()).unwrap();
                repeats.push(1);
                index += 1;
            }
            bar.mouse_up(dx, dy, 0);
            for n in 1..=4 {
                bar.dirty(APPS);
                bar.render(Instant::now() + Duration::from_millis(34 * n))
                    .unwrap();
                let count = if n == 4 { pause } else { 1 };
                file.write_all(bar.renderer.surface.pixels()).unwrap();
                repeats.push(count);
                index += count;
            }
            assert_eq!(bar.shown, original);
            assert_eq!(icon_points(&bar, "a:t:")[4].0, at[0].0);
            continue;
        }
        if command == "thumbnails" {
            // Fixed group and pictures instead of DWM or a user's desktop.
            // Use the ordinary entrance, hover and dismissal paths.
            let (id, x, y) = icon_points(&bar, "a:t:")[4].clone();
            bar.mouse_move(x, y);
            let anchor = bar.target(x, y).unwrap().bounds;
            let birth = Instant::now();
            bar.peek = Some(crate::peek::Popup::new(
                id,
                photo_examples(3),
                bar.screen.logical(),
                anchor,
                birth,
                true,
            ));
            for n in 0..=5 {
                let t = birth + Duration::from_secs_f64(n as f64 / 30.);
                bar.tick_peek(t);
                bar.render(t).unwrap();
                let count = if n == 5 { pause } else { 1 };
                file.write_all(bar.renderer.surface.pixels()).unwrap();
                repeats.push(count);
                index += count;
            }
            assert_eq!(bar.peek.as_ref().unwrap().shown(), 3);
            bar.leave();
            bar.hide_peek();
            settle(&mut bar).unwrap();
            continue;
        }
        let t = match command {
            "idle" => Instant::now(),
            "context" => {
                let (_, x, y) = icon_points(&bar, "s:launcher")[0].clone();
                bar.mouse_move(x, y);
                bar.mouse_down(x, y, 1);
                bar.mouse_up(x, y, 1);
                assert_eq!(bar.page, "appmenu");
                Instant::now()
            }
            "dismiss" => {
                bar.close(false);
                Instant::now()
            }
            "alarm" => {
                bar.planner_notice(
                    crate::ui::Alarm::Calendar(chrono::Local::now().date_naive()),
                    crate::i18n::tr("17:30  ·  Прогулка у реки").into(),
                );
                bar.toast
                    .as_ref()
                    .and_then(|n| n.banner.as_ref())
                    .expect("banner")
                    .born
            }
            "feed" => {
                let place = bar.toast.as_ref().unwrap().place;
                let (x, y) = (place.x + place.w / 2., place.bottom - place.h / 2.);
                assert!(
                    bar.target(x, y)
                        .is_some_and(|t| t.id.starts_with("banner:open:"))
                );
                bar.mouse_down(x, y, 0);
                bar.mouse_up(x, y, 0);
                assert_eq!(bar.page, "calendar");
                Instant::now()
            }
            id => {
                assert!(bar.click_id(id), "missing {id} on {}", bar.page);
                Instant::now()
            }
        };
        let slide = command == "gallery:next";
        let animate = bar.first_frame.is_some() || command == "alarm" || slide;
        bar.render(t).unwrap();
        let start = if command == "alarm" || slide {
            t
        } else {
            bar.motion.since
        };
        let last = if animate { 8 } else { 0 };
        for n in 0..=last {
            if n > 0 {
                let at = start + Duration::from_secs_f64(n as f64 / 30.);
                if slide && bar.gallery.advance(at) {
                    bar.dirty(CONTROL);
                }
                bar.render(at).unwrap()
            }
            let count = if n == last { pause } else { 1 };
            file.write_all(bar.renderer.surface.pixels()).unwrap();
            repeats.push(count);
            index += count;
        }
        // Render time can advance faster than wall time. The next physical
        // hit test should see the completed motion already shown in the film.
        bar.motion.since = bar.motion.since.min(Instant::now() - bar.motion.length);
    }
    file.flush().unwrap();
    let timeline = serde_json::json!({"width":width,"height":height,"fps":30,"repeats":repeats,"cues":cues,"frames":index});
    fs::write(
        dir.join("timeline.json"),
        serde_json::to_vec_pretty(&timeline).unwrap(),
    )
    .unwrap();
    assert_eq!(
        file.metadata().unwrap().len(),
        width as u64 * height as u64 * 4 * repeats.len() as u64
    );
}

fn example_clip(i: usize) -> PathBuf {
    let base = crate::i18n::pick(
        r"D:\Пример\Горное озеро",
        r"D:\Examples\Mountain lake",
        r"D:\示例\高山湖泊",
    );
    PathBuf::from(format!("{base} {i}.mp4"))
}

/// Run the UI regression suite directly under the Rust test runner. Each
/// language gets a new directory and its own isolated, empty profile.
#[cfg(test)]
#[test]
#[ignore = "renders offscreen frames into a new LUNOKRAY_PREVIEW_DIR"]
fn render_ui_regression() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    crate::i18n::preview_language();
    let dir = PathBuf::from(std::env::var_os("LUNOKRAY_PREVIEW_DIR").expect("preview directory"));
    fs::create_dir(&dir).unwrap();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let rendered = preview(dir.clone());
    unsafe {
        CoUninitialize();
    }
    rendered.unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("render.json")).unwrap()).unwrap();
    for (group, min) in [
        ("clicks", 220),
        ("frames", 29),
        ("partial", 16),
        ("slides", 5),
        ("interruptions", 5),
    ] {
        let rows = report[group].as_array().unwrap();
        assert!(rows.len() >= min, "{group} has only {} results", rows.len());
        for r in rows {
            let valid = match group {
                "clicks" => r["clicked"] == true && r["ok"] == true,
                "frames" => r["same"] == true && r["diff_alpha"] == 0,
                "partial" => r["partial"] == true && r["pixel_diff"] == 0,
                "slides" => ["blank", "monotone", "pixel_match", "returned"]
                    .iter()
                    .all(|key| r[*key] == true),
                "interruptions" => r["ok"] == true && r["samples"].as_u64().unwrap() > 100,
                _ => unreachable!(),
            };
            assert!(valid, "{group} {r}");
        }
    }
    assert!(
        !dir.join("localization.txt").exists(),
        "untranslated controls in preview"
    );
}

pub fn preview(dir: PathBuf) -> Result<()> {
    let data = dir.join("scratch");
    fs::create_dir_all(&data).map_err(|_| Error::from_hresult(E_FAIL))?;
    for (name, items) in [("desktop", false), ("file", true)] {
        let (w, h, bgra) = crate::desktop_menu::preview(items)?;
        write(&dir, &format!("menu-{name}-{w}x{h}.bgra"), &bgra)?;
    }
    let (w, h, bgra) = crate::desktop_menu::preview_folder()?;
    write(&dir, &format!("menu-explorer-{w}x{h}.bgra"), &bgra)?;
    #[cfg(feature = "review")]
    {
        let (w, h, bgra) = crate::file_preview::preview()?;
        write(&dir, &format!("file-peek-{w}x{h}.bgra"), &bgra)?;
        let (w, h, bgra) = crate::shelf::preview()?;
        write(&dir, &format!("shelf-{w}x{h}.bgra"), &bgra)?;
    }
    let gallery = crate::pointers::gallery(128);
    write(&dir, "pointers.bgra", &gallery.bgra)?;
    let screen = Screen {
        width: 1920,
        height: 1080,
        dpi: 1.,
        reserved: 48.,
        ..Default::default()
    };
    let mut bar = Bar::new(HWND::default(), screen, data, true, false)?;
    #[cfg(feature = "review")]
    crate::wave::review::frames(&mut bar, &dir)?;
    bar.apps.demo_catalogue();
    bar.lang = crate::i18n::pick("RU", "EN", "中").into();
    bar.reset_screen(screen)?;
    bar.cfg.live_desktop = true;
    bar.cfg.wallpaper_choice = None;
    bar.cfg.wallpaper_files.clear();
    // Freeze the safe placeholders before applying any asynchronous system events.
    bar.render(Instant::now())?;
    save(&bar, &dir, "idle")?;
    let mut checks = Vec::new();
    let mut partial = Vec::new();
    let mut slides = Vec::new();
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        let mut hi = screen;
        hi.dpi = dpi;
        hi.width = (1920. * dpi) as i32;
        hi.height = (1080. * dpi) as i32;
        bar.reset_screen(hi)?;
        settle(&mut bar)?;
        for (i, key) in [
            (0, "s:launcher"),
            (1, "m:pill"),
            (2, "s:controls"),
            (3, "s:clock"),
        ] {
            bar.hover = key.into();
            bar.dirty(i);
            let t = Instant::now();
            let start = bar.small_frames;
            bar.render(t)?;
            let took = t.elapsed().as_micros();
            if dpi == 1.0 && i == 0 {
                save(&bar, &dir, "piece")?;
            }
            let region = bar.renderer.surface.pixels().to_vec();
            bar.render(t)?;
            if dpi == 1.0 && i == 0 {
                save(&bar, &dir, "entire")?;
            }
            let whole = bar.renderer.surface.pixels();
            let changed = region
                .iter()
                .zip(whole)
                .filter(|(a, b)| a.abs_diff(**b) > 1)
                .count();
            let mut max_delta = 0u8;
            let mut max_alpha = 0u8;
            let mut first = None;
            if changed > 0 {
                for (k, (a, b)) in region.iter().zip(whole).enumerate() {
                    let diff = a.abs_diff(*b);
                    max_delta = max_delta.max(diff);
                    if k % 4 == 3 {
                        max_alpha = max_alpha.max(diff);
                    }
                    if diff > 1 && first.is_none() {
                        first = Some([
                            k / 4 % bar.screen.canvas().0 as usize,
                            k / 4 / bar.screen.canvas().0 as usize,
                        ]);
                    }
                }
            }
            partial.push(serde_json::json!({"dpi":dpi,"slot":i,"us":took,"partial":bar.small_frames>start,"pixel_diff":changed,"max":max_delta,"alpha":max_alpha,"first":first}));
            bar.hover.clear();
            bar.dirty(i);
            settle(&mut bar)?;
        }
    }
    // Compare the retained surface with a fresh full redraw on the way
    // down and up, including a completely transparent end frame.
    for dpi in [1.0, 1.25, 1.5, 2.0, 3.0] {
        let hi = Screen {
            dpi,
            width: (1280. * dpi) as i32,
            height: (720. * dpi) as i32,
            ..screen
        };
        bar.reset_screen(hi)?;
        settle(&mut bar)?;
        let base = bar.renderer.surface.pixels().to_vec();
        let mut same = true;
        let mut travel = true;
        let mut last = 0.;
        let mut blank = false;
        for show in [false, true] {
            let at = Instant::now();
            bar.visibility.set(at, show, true);
            for t in [0, 32, 64, 96, 128, 160, 192] {
                let frame = at + Duration::from_millis(t);
                bar.visibility.sample(frame);
                bar.visible = bar.visibility.visible();
                bar.render(frame)?;
                let offset = bar.visibility.presented;
                travel &= if show { offset <= last } else { offset >= last };
                last = offset;
                let cached = bar.renderer.surface.pixels().to_vec();
                bar.can_reuse = false;
                bar.render(frame)?;
                let fresh = bar.renderer.surface.pixels();
                same &= cached == fresh;
                if !show && t == 192 {
                    blank = !bar.visible && fresh.iter().all(|v| *v == 0);
                }
            }
        }
        let returned = bar.visible && base == bar.renderer.surface.pixels() && last == 0.;
        slides.push(serde_json::json!({"dpi":dpi,"pixel_match":same,"monotone":travel,"blank":blank,"returned":returned}));
    }
    bar.reset_screen(screen)?;
    settle(&mut bar)?;
    for page in [
        "launcher",
        "arrange",
        "clips",
        "music",
        "controls",
        "clock",
        "hub",
        "look",
        "colors",
        "sizes",
        "personal",
        "gallery",
        "spaces",
        "taskbar",
        "dock",
        "wave",
        "system_tools",
        "calendar",
        "calc",
        "search",
        "notes",
        "windows",
        "hotkeys",
        "pip",
        "tray",
        "outputs",
        "themes",
        "quick_power",
        "links",
        "notices",
        "notices_access",
        "style",
        "wallfiles",
    ] {
        let before = bar.renderer.surface.pixels().to_vec();
        bar.switch(page);
        bar.render(Instant::now())?;
        let first = bar.renderer.surface.pixels();
        let same = first == before;
        let edge = before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(first.as_chunks::<4>().0)
            .filter(|(a, b)| a[3] != b[3])
            .count();
        let start = bar.motion.since;
        let at = Instant::now();
        for n in 1..=14 {
            bar.render(start + Duration::from_millis(n * 16))?;
            if page == "launcher" && [1, 3, 6, 9, 12].contains(&n) {
                save(&bar, &dir, &format!("phase-{n:02}"))?;
            }
        }
        let cost = at.elapsed().as_secs_f64() * 1000. / 14.;
        save(&bar, &dir, page)?;
        let p = bar.menu.as_ref().map_or(bar.shown[slot(page)], |(_, p)| *p);
        checks.push(serde_json::json!({"page":page,"same":same,"diff_alpha":edge,"cost_ms":cost,"rect":[p.x,p.rect().y,p.w,p.h]}));
        bar.close(false);
        settle(&mut bar)?;
    }
    let mut actions = vec![];
    bar.switch("look");
    settle(&mut bar)?;
    for (id, auto) in [("s:autohide", true), ("s:games", false)] {
        let initial = (bar.cfg.auto_hide, bar.cfg.hide_in_games);
        let expected = if auto {
            (!initial.0, initial.1)
        } else {
            (initial.0, !initial.1)
        };
        let clicked = bar.click_id(id);
        settle(&mut bar)?;
        let changed = (bar.cfg.auto_hide, bar.cfg.hide_in_games) == expected;
        let restored = bar.click_id(id);
        settle(&mut bar)?;
        let ok =
            clicked && changed && restored && (bar.cfg.auto_hide, bar.cfg.hide_in_games) == initial;
        actions.push(serde_json::json!({"id":id,"clicked":clicked,"ok":ok}));
    }
    // Real hit testing for every appearance action, with disposable local
    // names only. Safe mode never launches a renderer or a file dialog.
    let config = bar.cfg.clone();
    for id in [
        "s:style",
        "w:glass",
        "w:level:0",
        "w:level:1",
        "w:level:2",
        "w:live",
        "w:scene:1",
        "w:scene:2",
        "w:scene:3",
        "w:snow",
        "w:snow",
        "w:scene:0",
        "w:snow",
        "w:snow",
        "w:pause",
        "w:speed:0",
        "w:speed:2",
        "w:speed:1",
        "w:files",
        "w:next",
        "w:prev",
        "w:use:1",
        "w:snow",
        "w:snow-rate",
        "w:snow-rate",
        "w:snow-rate",
        "w:snow",
        "w:files",
        "w:forget:1",
        "s:style",
        "s:look",
    ] {
        if id == "w:files" && bar.cfg.wallpaper_files.is_empty() {
            bar.cfg.wallpaper_files = (0..7).map(example_clip).collect();
        }
        let was_snow = bar.cfg.snowfall();
        let old_speed = bar.cfg.wallpaper_speed;
        let clicked = bar.click_id(id);
        settle(&mut bar)?;
        let ok = clicked
            && match id {
                "s:style" => bar.page == "style",
                "s:look" => bar.page == "look",
                "w:glass" => bar.cfg.glass != config.glass,
                "w:files" => bar.page == "wallfiles",
                "w:live" => !bar.cfg.live_desktop,
                "w:next" => bar.wall.page == 1,
                "w:prev" => bar.wall.page == 0,
                "w:pause" => bar.cfg.wallpaper_paused,
                "w:snow-rate" => {
                    bar.cfg.wallpaper_speed == (old_speed + 1) % 3 && bar.cfg.snowfall()
                }
                "w:scene:3" => bar.cfg.wallpaper_palette == 3 && bar.cfg.snowfall(),
                "w:scene:0" => bar.cfg.wallpaper_palette == 0 && !bar.cfg.snowfall(),
                "w:snow" => bar.cfg.live_desktop && bar.cfg.snowfall() != was_snow,
                "w:use:1" => bar.cfg.wallpaper_choice == Some(1) && bar.page == "style",
                "w:forget:1" => {
                    bar.cfg.wallpaper_choice.is_none() && bar.cfg.wallpaper_files.len() == 6
                }
                x if x.starts_with("w:level:") => {
                    bar.cfg.glass && bar.cfg.glass_level == 1 + x.as_bytes()[8] - b'0'
                }
                x if x.starts_with("w:scene:") => {
                    bar.cfg.live_desktop && bar.cfg.wallpaper_palette == x.as_bytes()[8] - b'0'
                }
                x if x.starts_with("w:speed:") => {
                    !bar.cfg.wallpaper_paused && bar.cfg.wallpaper_speed == x.as_bytes()[8] - b'0'
                }
                _ => false,
            };
        if id == "w:scene:3" {
            save(&bar, &dir, "snow")?;
        }
        if id == "w:use:1" {
            save(&bar, &dir, "own-video")?;
        }
        if id == "w:prev" {
            save(&bar, &dir, "collection")?;
        }
        actions.push(serde_json::json!({"id":id,"clicked":clicked,"ok":ok}));
    }
    bar.close(false);
    settle(&mut bar)?;
    bar.wall.from_library = true;
    bar.wall.choosing = true;
    bar.accept_wallpaper(vec![]);
    settle(&mut bar)?;
    let cancel = bar.page == "wallfiles" && !bar.wall.choosing;
    actions.push(serde_json::json!({"id":"cancel-library","clicked":true,"ok":cancel}));
    let picker = bar.click_id("w:add");
    let photo = PathBuf::from(crate::i18n::pick(
        r"D:\Пример\Горное озеро в лунном свете, серия 0123456789.jpg",
        r"D:\Examples\Mountain lake in the moonlight, scene 0123456789.jpg",
        r"D:\示例\月光下的山中湖泊，场景 0123456789.jpg",
    ));
    let clip = example_clip(3);
    bar.accept_wallpaper(vec![photo.clone(), clip.clone(), photo.clone()]);
    settle(&mut bar)?;
    let opened = bar.page == "style"
        && bar.cfg.wallpaper_file() == Some(photo.as_path())
        && bar.cfg.wallpaper_files.len() == 7;
    save(&bar, &dir, "own-image")?;
    let flakes = bar.click_id("w:snow");
    settle(&mut bar)?;
    let frozen = bar.click_id("w:pause");
    settle(&mut bar)?;
    let paused = bar.cfg.wallpaper_paused && bar.cfg.snowfall();
    save(&bar, &dir, "own-snow")?;
    let off = bar.click_id("w:snow");
    settle(&mut bar)?;
    actions.push(serde_json::json!({"id":"image-snow-pause","clicked":flakes,"ok":flakes && frozen && paused && off && !bar.cfg.snowfall() && !bar.cfg.wallpaper_paused}));
    let list = bar.click_id("w:files");
    settle(&mut bar)?;
    save(&bar, &dir, "mixed-library")?;
    let selected = bar.click_id("w:use:1");
    settle(&mut bar)?;
    actions.push(serde_json::json!({"id":"own-images-and-video","clicked":picker,"ok":picker && list && selected && opened && bar.cfg.wallpaper_file()==Some(clip.as_path())}));
    bar.cfg = config;
    bar.repaint();
    bar.close(false);
    settle(&mut bar)?;
    for (id, page) in [
        ("s:launcher", "launcher"),
        ("s:search", "search"),
        ("s:windows", "windows"),
        ("m:pill", "music"),
        ("s:controls", "controls"),
        ("s:speaker", "outputs"),
        ("s:tray", "tray"),
        ("s:hub", "hub"),
        ("s:calendar", "calendar"),
    ] {
        if bar.cfg.islands && matches!(id, "s:tray" | "s:hub") {
            assert!(bar.click_id("s:controls"));
            settle(&mut bar)?;
        }
        let clicked = bar.click_id(id);
        settle(&mut bar)?;
        let mut ok = bar.page == page;
        if page == "controls" && ok {
            let center = bar.click_id("s:dial");
            let neutral = bar.press.is_none() && bar.page == "controls";
            let switches = bar.click_id("s:audio");
            settle(&mut bar)?;
            actions.push(serde_json::json!({"id":"dial-and-outputs","clicked":center,"ok":center && neutral && switches && bar.page=="outputs"}));
        }
        if page == "search" && ok {
            for ch in "Поиск 🪐".encode_utf16() {
                bar.character(ch);
            }
            ok &= bar.value(&bar.editor.focus) == "Поиск 🪐";
            bar.key_down(8, false, false);
            ok &= bar.value(&bar.editor.focus) == "Поиск ";
            bar.key_down(65, true, false);
            bar.character('Т' as u16);
            ok &= bar.value(&bar.editor.focus) == "Т";
        }
        if page == "music" && ok {
            ok &= bar.click_id("m:pip") && bar.page == "pip";
            settle(&mut bar)?;
            ok &= bar.click_id("s:music") && bar.page == "music";
            settle(&mut bar)?;
            ok &= bar.click_id("m:close") && bar.page.is_empty();
            settle(&mut bar)?;
        }
        actions.push(serde_json::json!({"id":id,"clicked":clicked,"ok":ok}));
        bar.close(false);
        settle(&mut bar)?;
    }
    sizing::exercise(&mut bar, &dir, &mut actions)?;
    colors::exercise(&mut bar, &dir, &mut actions)?;
    wave::exercise(&mut bar, &dir, &mut actions)?;
    experience::exercise(&mut bar, &dir, &mut actions)?;
    exercise_panels(&mut bar, &dir, &mut actions)?;
    exercise_icons(&mut bar, &dir, &mut actions)?;
    exercise_context(&mut bar, &dir, &mut actions)?;
    taskbar::exercise(&mut bar, &dir, &mut actions)?;
    let interruptions = exercise_interruptions(&mut bar)?;
    bar.pip.preview_demo(&mut bar.sound);
    bar.dirty(MUSIC);
    settle(&mut bar)?;
    save(&bar, &dir, "browser-pill")?;
    let quick = bar.pip.quick().map(|p| p.label()).unwrap_or_default();
    let mini_bars = |bar: &Bar| {
        bar.layers[MUSIC].as_ref().map_or(0, |l| l.ui.ops.iter().filter(|op| matches!(op,crate::ui::Draw::Box(r,..) if r.x>=222. && r.x<240. && (r.w-2.7).abs()<0.01)).count())
    };
    let mut good = mini_bars(&bar) == 4
        && !quick.is_empty()
        && bar.layers[MUSIC]
            .as_ref()
            .is_some_and(|l| l.ui.hits.iter().any(|b| b.id == quick));
    bar.hover = "m:pill".into();
    bar.dirty(MUSIC);
    settle(&mut bar)?;
    save(&bar, &dir, "browser-hover")?;
    good &= mini_bars(&bar) == 0;
    if let Some(l) = &bar.layers[MUSIC] {
        let hits = &l.ui.hits;
        good &= ["m:prev", "m:toggle", "m:next", &quick]
            .iter()
            .all(|id| hits.iter().any(|b| b.id == *id));
    }
    // The title area, including its centre, still opens the player on hover.
    good &= bar.click_id("m:pill");
    settle(&mut bar)?;
    save(&bar, &dir, "browser-player")?;
    good &= bar.layers[MUSIC]
        .as_ref()
        .is_some_and(|l| l.ui.hits.iter().any(|b| b.id == quick));
    good &= bar.click_id("m:pip");
    settle(&mut bar)?;
    bar.pip.preview_demo(&mut bar.sound);
    bar.dirty(MUSIC);
    settle(&mut bar)?;
    save(&bar, &dir, "browser-pip")?;
    good &= bar.click_id("v:next");
    settle(&mut bar)?;
    good &= bar
        .pip
        .selected()
        .is_some_and(|p| p.label() != quick && !p.playing());
    good &= bar.click_id("v:prev");
    settle(&mut bar)?;
    good &= bar
        .pip
        .selected()
        .is_some_and(|p| p.label() == quick && p.playing());
    good &= bar.click_id("v:windows");
    settle(&mut bar)?;
    good &= bar.pip.selected().is_some_and(|p| p.media.is_none());
    good &= bar.click_id("v:windows");
    settle(&mut bar)?;
    good &= bar.pip.selected().is_some_and(|p| p.label() == quick);
    actions.push(serde_json::json!({"id":"browser","clicked":true,"ok":good}));
    bar.close(false);
    settle(&mut bar)?;
    bar.health();
    let report = serde_json::json!({"frames":checks,"partial":partial,"slides":slides,"interruptions":interruptions,"clicks":actions,"stats":bar.stats,"total_frames":bar.frame_count});
    write(
        &dir,
        "render.json",
        &serde_json::to_vec_pretty(&report).unwrap(),
    )
}
