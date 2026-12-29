//! Card-based playlists inside the AS player. The DOM is not scripted.
//! Use the selected document's accessibility provider, including clipped
//! cards outside its scroll viewport. Never use a global key or a mouse click.
use super::*;
use windows::Win32::System::Variant::VARIANT;

const LIST: &str = "ListVideos";
const VIDEO: &str = "video_player";
const MAX_CARDS: i32 = 512;

fn card_class(classes: &str) -> Option<bool> {
    let mut vid = false;
    let mut active = false;
    for s in classes.split_ascii_whitespace() {
        match s {
            "vid" if !vid => vid = true,
            "active" if !active => active = true,
            _ => return None,
        }
    }
    vid.then_some(active)
}
fn card_number(label: &str) -> Option<u32> {
    let s = label.trim();
    if s.starts_with('第') {
        return chinese_episode(s.strip_suffix(" #2").unwrap_or(s).trim_end());
    }
    let mut iter = s.split_whitespace();
    if !matches!(iter.next()?.to_lowercase().as_str(), "серия" | "episode") {
        return None;
    }
    let digits = iter.next()?;
    if digits.len() > 5 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // A provider can append the alternate player affordance "#2" to the name.
    if iter.any(|s| s != "#2") {
        return None;
    }
    digits.parse().ok()
}
fn query(
    ctx: &Chrome<'_>,
    root: &IUIAutomationElement,
    scope: TreeScope,
    cond: &IUIAutomationCondition,
    max: i32,
) -> Option<Vec<IUIAutomationElement>> {
    if Instant::now() >= ctx.until {
        return None;
    }
    unsafe {
        let cache = ctx.api.CreateCacheRequest().ok()?;
        cache
            .SetTreeFilter(&ctx.api.RawViewCondition().ok()?)
            .ok()?;
        for key in [
            UIA_ControlTypePropertyId,
            UIA_ProcessIdPropertyId,
            UIA_AutomationIdPropertyId,
            UIA_NamePropertyId,
            UIA_ClassNamePropertyId,
        ] {
            cache.AddProperty(key).ok()?;
        }
        let items = root.FindAllBuildCache(scope, cond, &cache).ok()?;
        let n = items.Length().ok()?;
        if !(0..=max).contains(&n) || Instant::now() >= ctx.until {
            return None;
        }
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let item = items.GetElement(i).ok()?;
            if item.CachedProcessId().ok()? as u32 != ctx.target.pid {
                return None;
            }
            out.push(item);
        }
        Some(out)
    }
}
fn parent_doc(ctx: &Chrome<'_>, el: &IUIAutomationElement) -> Option<IUIAutomationElement> {
    let mut item = el.clone();
    for _ in 0..32 {
        if Instant::now() >= ctx.until {
            return None;
        }
        unsafe {
            item = ctx.walker.GetParentElement(&item).ok()?;
            if item.CurrentProcessId().ok()? as u32 != ctx.target.pid {
                return None;
            }
            match item.CurrentControlType().ok()? {
                UIA_DocumentControlTypeId => return Some(item),
                UIA_HyperlinkControlTypeId
                | UIA_ButtonControlTypeId
                | UIA_MenuControlTypeId
                | UIA_EditControlTypeId => return None,
                _ => {}
            }
        }
    }
    None
}
fn owned_frame(
    ctx: &Chrome<'_>,
    host: &BrowserWindow,
    video: &IUIAutomationElement,
    list: &IUIAutomationElement,
) -> Option<()> {
    let player = parent_doc(ctx, video)?;
    let mut doc = parent_doc(ctx, list)?;
    if !unsafe { ctx.api.CompareElements(&doc, &player) }
        .ok()?
        .as_bool()
    {
        return None;
    }
    for _ in 0..4 {
        if exact_title(&name(&doc), host.tab()) {
            return Some(());
        }
        doc = parent_doc(ctx, &doc)?;
    }
    None
}
fn row_number(ctx: &Chrome<'_>, item: &IUIAutomationElement) -> Option<u32> {
    if let Some(n) = unsafe { item.CachedName() }
        .ok()
        .and_then(|s| card_number(&s.to_string()))
    {
        return Some(n);
    }
    let filter = unsafe {
        ctx.api
            .CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TextControlTypeId.0.into())
    }
    .ok()?;
    let labels = query(ctx, item, TreeScope_Descendants, &filter, 12)?;
    let mut numbers = labels.iter().filter_map(|v| {
        unsafe { v.CachedName() }
            .ok()
            .and_then(|s| card_number(&s.to_string()))
    });
    let n = numbers.next()?;
    numbers.next().is_none().then_some(n)
}
fn state(
    ctx: &Chrome<'_>,
    list: &IUIAutomationElement,
) -> Option<Vec<(IUIAutomationElement, u32, bool)>> {
    unsafe {
        let any = ctx.api.CreateTrueCondition().ok()?;
        let items = query(ctx, list, TreeScope_Children, &any, MAX_CARDS)?;
        let mut result = Vec::new();
        for row in items {
            let kind = row.CachedControlType().ok()?;
            let classes = row.CachedClassName().ok()?.to_string();
            if !matches!(
                kind,
                UIA_GroupControlTypeId
                    | UIA_CustomControlTypeId
                    | UIA_PaneControlTypeId
                    | UIA_ListItemControlTypeId
            ) {
                return None;
            }
            let current = card_class(&classes)?;
            let n = row_number(ctx, &row)?;
            result.push((row, n, current));
        }
        (result.len() >= 2).then_some(result)
    }
}
fn confirmed(item: &IUIAutomationElement, active: bool) -> bool {
    card_class(&class(item)) == Some(active)
        && unsafe { item.CurrentIsEnabled() }.is_ok_and(|v| v.as_bool())
}
// UIA in current Chromium describes custom DIV cards as groups. It
// exposes the classes and text but often no Invoke pattern. Bind the very
// same row through its renderer's accessibility provider, including nodes
// outside the visible scroll region. Never invoke a row with an anchor tag.
fn child(acc: &IAccessible, i: i32) -> Option<IAccessible> {
    use windows::core::Interface;
    if i < 1 {
        return None;
    }
    unsafe {
        acc.get_accChild(&VARIANT::from(i))
            .and_then(|d| d.cast::<IAccessible>())
            .ok()
    }
}
fn role(acc: &IAccessible) -> Option<u32> {
    unsafe {
        acc.get_accRole(&VARIANT::from(0))
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
            .map(|r| r as u32)
    }
}
fn is_doc(acc: &IAccessible, caption: &str) -> bool {
    role(acc) == Some(ROLE_SYSTEM_DOCUMENT)
        && unsafe { acc.get_accName(&VARIANT::from(0)) }
            .is_ok_and(|s| exact_title(&s.to_string(), caption))
}
fn document(ctx: &Chrome<'_>, host: &BrowserWindow) -> Option<IAccessible> {
    use windows::core::{PCWSTR, w};
    let mut previous = None;
    let mut found = None;
    unsafe {
        // The visible page is normally exposed as a direct child window.
        for _ in 0..8 {
            let Ok(h) = FindWindowExW(
                Some(ctx.target.hwnd),
                previous,
                w!("Chrome_RenderWidgetHostHWND"),
                PCWSTR::null(),
            ) else {
                break;
            };
            previous = Some(h);
            if !IsWindowVisible(h).as_bool() || process(h).0 != ctx.target.pid {
                continue;
            }
            if let Some(acc) = media_tag::from_window(h)
                && is_doc(&acc, host.tab())
                && found.replace(acc).is_some()
            {
                return None;
            }
        }
        if found.is_some() {
            return found;
        }
        // While minimized, the renderer HWND can be detached. Descend only
        // through container roles of this one top-level browser.
        let mut stack = vec![(media_tag::from_window(ctx.target.hwnd)?, 0usize)];
        let mut visits = 0;
        while let Some((acc, depth)) = stack.pop() {
            visits += 1;
            if visits > 290 || depth > 20 || Instant::now() >= ctx.until {
                return None;
            }
            let Some(r) = role(&acc) else { continue };
            let count = acc.accChildCount().unwrap_or_default();
            if r == ROLE_SYSTEM_DOCUMENT {
                if is_doc(&acc, host.tab()) && found.replace(acc).is_some() {
                    return None;
                }
                continue;
            }
            if !matches!(
                r,
                ROLE_SYSTEM_PANE
                    | ROLE_SYSTEM_APPLICATION
                    | ROLE_SYSTEM_CLIENT
                    | ROLE_SYSTEM_WINDOW
                    | ROLE_SYSTEM_GROUPING
                    | ROLE_SYSTEM_PROPERTYPAGE
            ) || !(1..=100).contains(&count)
            {
                continue;
            }
            for i in (1..=count).rev() {
                if let Some(c) = child(&acc, i) {
                    stack.push((c, depth + 1))
                }
            }
        }
        found
    }
}
fn as_playlist(ctx: &Chrome<'_>, doc: IAccessible) -> Option<IAccessible> {
    let mut stack = vec![(doc, 0usize)];
    let mut visited = 0usize;
    while let Some((a, depth)) = stack.pop() {
        visited += 1;
        if visited > 420 || depth > 38 || Instant::now() >= ctx.until {
            return None;
        }
        let n = unsafe { a.accChildCount() }.unwrap_or(0);
        if !(1..=MAX_CARDS).contains(&n) {
            continue;
        }
        let Some(r) = role(&a) else { continue };
        if matches!(
            r,
            ROLE_SYSTEM_LINK
                | ROLE_SYSTEM_PUSHBUTTON
                | ROLE_SYSTEM_TEXT
                | ROLE_SYSTEM_MENUITEM
                | ROLE_SYSTEM_LISTITEM
                | ROLE_SYSTEM_STATICTEXT
                | ROLE_SYSTEM_GRAPHIC
        ) {
            continue;
        }
        if r == ROLE_SYSTEM_GROUPING
            && media_tag::attr(&a, "id").as_deref() == Some(LIST)
            && media_tag::tag(&a)?.eq_ignore_ascii_case("div")
        {
            return Some(a);
        }
        if n > 120 {
            continue;
        }
        for i in (1..=n).rev() {
            if Instant::now() >= ctx.until {
                return None;
            }
            if let Some(c) = child(&a, i) {
                stack.push((c, depth + 1))
            }
        }
    }
    None
}
fn confirm_card(acc: &IAccessible, num: u32, current: bool) -> Option<()> {
    if !media_tag::tag(acc)?.eq_ignore_ascii_case("div")
        || card_class(&media_tag::attr(acc, "class")?) != Some(current)
    {
        return None;
    }
    let mut found = None;
    for i in 1..=unsafe { acc.accChildCount() }.ok()?.min(10) {
        let Some(c) = child(acc, i) else { continue };
        if role(&c) != Some(ROLE_SYSTEM_STATICTEXT) {
            continue;
        }
        if let Some(n) = unsafe { c.get_accName(&VARIANT::from(0)) }
            .ok()
            .and_then(|s| card_number(&s.to_string()))
            && found.replace(n).is_some()
        {
            return None;
        }
    }
    (found == Some(num)).then_some(())
}
fn confirmed_target(
    ctx: &Chrome<'_>,
    host: &BrowserWindow,
    rows: &[(IUIAutomationElement, u32, bool)],
    a: usize,
    b: usize,
) -> Option<(IAccessible, IAccessible)> {
    let doc = document(ctx, host)?;
    let list = as_playlist(ctx, doc)?;
    if unsafe { list.accChildCount() }.ok()? as usize != rows.len() {
        return None;
    }
    let current = child(&list, a as i32 + 1)?;
    let target = child(&list, b as i32 + 1)?;
    confirm_card(&current, rows[a].1, true)?;
    confirm_card(&target, rows[b].1, false)?;
    if !host.valid(true)
        || !ctx.target.alive()
        || !confirmed(&rows[a].0, true)
        || !confirmed(&rows[b].0, false)
        || !modifier_free()
        || Instant::now() >= ctx.until
    {
        return None;
    }
    Some((current, target))
}
fn dispatch(
    ctx: &Chrome<'_>,
    host: &BrowserWindow,
    list: &IUIAutomationElement,
    video: &IUIAutomationElement,
    forward: bool,
) -> Option<EpisodeReply> {
    let rows = state(ctx, list)?;
    let numeric: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, (_, n, a))| (i, *n, *a))
        .collect();
    let (a, b) = adjacent(&numeric, forward)?;
    let current = &rows[a].0;
    let to = &rows[b].0;
    if !confirmed(current, true)
        || !confirmed(to, false)
        || !host.valid(true)
        || !ctx.target.alive()
        || Instant::now() >= ctx.until
        || !modifier_free()
    {
        return None;
    }
    owned_frame(ctx, host, video, list)?;
    if !host.valid(true) || Instant::now() >= ctx.until {
        return None;
    }
    let (old_card, new_card) = confirmed_target(ctx, host, &rows, a, b)?;
    let iconic = unsafe { IsIconic(ctx.target.hwnd) }.as_bool();
    if unsafe { new_card.accDoDefaultAction(&VARIANT::from(0)) }.is_err() {
        return Some(EpisodeReply::Unknown);
    }
    // An accepted action is not proof of a new playing card. Never send
    // the same command twice when the player was slow or rejected it.
    let until =
        (Instant::now() + Duration::from_millis(if iconic { 650 } else { 1150 })).min(ctx.until);
    while Instant::now() < until && ctx.target.alive() && host.valid(true) {
        if confirmed(current, false) && confirmed(to, true) {
            return Some(EpisodeReply::Played);
        }
        thread::sleep(Duration::from_millis(48));
    }
    if !host.valid(true) || !ctx.target.alive() {
        return Some(EpisodeReply::Changed);
    }
    if confirm_card(&old_card, rows[a].1, false).is_some()
        && confirm_card(&new_card, rows[b].1, true).is_some()
    {
        return Some(EpisodeReply::Played);
    }
    // Chromium can suppress tree updates while the tab is minimized. A
    // successful targeted action is distinct from confirmed playback.
    Some(
        if iconic && unsafe { IsIconic(ctx.target.hwnd) }.as_bool() {
            EpisodeReply::Dispatched
        } else {
            EpisodeReply::Unknown
        },
    )
}
pub(super) fn attempt(
    ctx: &Chrome<'_>,
    host: &BrowserWindow,
    forward: bool,
) -> Option<EpisodeReply> {
    if ctx.target.browser != Browser::Chromium {
        return None;
    }
    let root = ctx.root(ctx.target.hwnd)?;
    let cond = any(
        &ctx.api,
        [LIST, VIDEO].iter().map(|&id| {
            unsafe {
                ctx.api
                    .CreatePropertyCondition(UIA_AutomationIdPropertyId, &id.into())
            }
            .ok()
        }),
    )?;
    let mut hits = query(ctx, &root, TreeScope_Descendants, &cond, 12)?;
    // Chromium can attach a fresh renderer after entering native PiP.
    // Retry read-only discovery, never dispatch the action twice.
    if hits.is_empty() && host.valid(true) && ctx.target.alive() {
        thread::sleep(Duration::from_millis(94));
        let fresh = ctx.root(ctx.target.hwnd)?;
        hits = query(ctx, &fresh, TreeScope_Descendants, &cond, 12)?;
    }

    let mut lists = Vec::new();
    let mut movies = Vec::new();
    for h in hits {
        match unsafe { h.CachedAutomationId() }.ok()?.to_string().as_str() {
            LIST => lists.push(h),
            VIDEO
                if unsafe { h.CachedClassName() }.is_ok_and(|s| {
                    s.to_string()
                        .split_ascii_whitespace()
                        .any(|v| v == "mejs__player")
                }) =>
            {
                movies.push(h)
            }
            _ => {}
        }
    }
    if lists.is_empty() {
        return None;
    }
    let ([list], [video]) = (lists.as_slice(), movies.as_slice()) else {
        return Some(EpisodeReply::NoCommand);
    };
    Some(dispatch(ctx, host, list, video, forward).unwrap_or(EpisodeReply::NoCommand))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_number_not_position_or_alternate_player() {
        for (s, n) in [
            ("Серия 12", Some(12)),
            ("Серия 3 #2", Some(3)),
            ("Episode 3 #2", Some(3)),
            ("第 3 集 #2", Some(3)),
            ("第15集", Some(15)),
            ("第1季 第3集", None),
            ("第1集 广告", None),
            ("Серия 1.5", None),
            ("Серия 2 сезон 1", None),
            ("#2", None),
            ("Серия 3 реклама", None),
        ] {
            assert_eq!(card_number(s), n);
        }
        assert_eq!(card_class("vid active"), Some(true));
        assert_eq!(card_class("vid"), Some(false));
        assert_eq!(card_class("vid disabled"), None);
        assert_eq!(card_class("video active"), None);
    }
}
