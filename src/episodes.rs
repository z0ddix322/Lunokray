//! Optional episode navigation for sites without MediaSession previous / next.
//! Called only for an intentional user action on a dedicated COM worker.
use super::*;
use crate::{players::BrowserWindow, sound::EpisodeReply};
#[path = "episode_cards.rs"]
mod cards;

struct Control {
    el: IUIAutomationElement,
    role: UIA_CONTROLTYPE_ID,
    label: String,
    selected: bool,
}

impl Control {
    fn is(&self, role: UIA_CONTROLTYPE_ID) -> bool {
        self.role == role
    }
    fn unchanged(&self, pid: u32) -> bool {
        unsafe {
            self.el.CurrentProcessId().ok().map(|n| n as u32) == Some(pid)
                && self.el.CurrentControlType().ok() == Some(self.role)
                && enabled(&self.el)
                && name(&self.el) == self.label
        }
    }
}

fn display_label(label: &str) -> String {
    normalized(label.trim_matches(|c: char| c.is_whitespace() || "◀▶←→‹›«»<>".contains(c)))
        .replace('ё', "е")
}

fn direction(label: &str, in_episode_group: bool) -> Option<bool> {
    let label = display_label(label);
    let s = label.strip_prefix("перейти ").unwrap_or(&label);
    match s {
        "следующая серия"
        | "след. серия"
        | "следующий эпизод"
        | "следующую серию"
        | "к следующей серии"
        | "на следующую серию"
        | "к следующему эпизоду"
        | "на следующий эпизод"
        | "смотреть следующую серию"
        | "включить следующую серию"
        | "next episode"
        | "play next episode"
        | "go to next episode"
        | "下一集"
        | "播放下一集"
        | "转到下一集"
        | "跳转到下一集"
        | "下一话" => Some(true),
        "предыдущая серия"
        | "пред. серия"
        | "предыдущий эпизод"
        | "предыдущую серию"
        | "к предыдущей серии"
        | "на предыдущую серию"
        | "к предыдущему эпизоду"
        | "на предыдущий эпизод"
        | "смотреть предыдущую серию"
        | "включить предыдущую серию"
        | "previous episode"
        | "prev episode"
        | "play previous episode"
        | "go to previous episode"
        | "上一集"
        | "播放上一集"
        | "转到上一集"
        | "跳转到上一集"
        | "上一话" => Some(false),
        "вперед" | "следующая" | "next" | "forward" | "下一个" if in_episode_group => {
            Some(true)
        }
        "назад" | "предыдущая" | "prev" | "previous" | "back" | "上一个" if in_episode_group => {
            Some(false)
        }
        _ => None,
    }
}
fn episode_group(label: &str) -> bool {
    matches!(
        display_label(label).as_str(),
        "серии"
            | "серия"
            | "список серий"
            | "навигация по сериям"
            | "выбор серии"
            | "переключение серий"
            | "эпизоды"
            | "список эпизодов"
            | "выбор эпизода"
            | "episodes"
            | "episode"
            | "episode list"
            | "episode navigation"
            | "select episode"
            | "剧集"
            | "选集"
            | "剧集列表"
            | "选择剧集"
            | "分集列表"
            | "集数"
    )
}
fn chinese_episode(label: &str) -> Option<u32> {
    let tail = label.strip_prefix('第')?;
    let digits = tail
        .strip_suffix('集')
        .or_else(|| tail.strip_suffix('话'))?
        .trim();
    if digits.len() > 5 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn number(label: &str, in_episode_group: bool) -> Option<u32> {
    let clean = display_label(label);
    if clean.starts_with('第') {
        return chinese_episode(&clean);
    }
    let mut parts = clean.split_whitespace();
    let first = parts.next()?;
    let digits = match (first, parts.next(), parts.next()) {
        ("серия" | "эпизод" | "episode", n, None) => n?,
        (n, Some("серия" | "эпизод" | "episode"), None) => n,
        (n, None, None) if in_episode_group => n,
        _ => return None,
    }
    .trim_start_matches(['#', '№']);
    if digits.len() > 5 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}
// Require one current episode and its unique numeric neighbour. This works
// with either list order. Never wrap, pick a distant item, or guess a season.
fn adjacent(rows: &[(usize, u32, bool)], forward: bool) -> Option<(usize, usize)> {
    let mut current = rows.iter().filter(|v| v.2);
    let &(index, n, _) = current.next()?;
    if current.next().is_some() || rows.iter().filter(|v| v.1 == n).count() != 1 {
        return None;
    }
    let to = if forward {
        n.checked_add(1)?
    } else {
        n.checked_sub(1)?
    };
    let mut targets = rows.iter().filter(|v| v.1 == to);
    let &(dst, _, _) = targets.next()?;
    targets.next().is_none().then_some((index, dst))
}

fn aria_selected(props: &str) -> bool {
    props.split(';').any(|kv| {
        matches!(
            kv.trim(),
            "selected=true"
                | "pressed=true"
                | "checked=true"
                | "current=true"
                | "current=step"
                | "current=page"
        )
    })
}
fn selected(el: &IUIAutomationElement) -> bool {
    unsafe {
        el.CachedAriaProperties()
            .is_ok_and(|s| aria_selected(&s.to_string()))
            || el
                .GetCachedPropertyValue(UIA_SelectionItemIsSelectedPropertyId)
                .is_ok_and(|v| bool::try_from(&v).unwrap_or(false))
            || el
                .GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId)
                .is_ok_and(|v| i32::try_from(&v).ok() == Some(ToggleState_On.0))
    }
}
fn any(
    api: &IUIAutomation2,
    conditions: impl IntoIterator<Item = Option<IUIAutomationCondition>>,
) -> Option<IUIAutomationCondition> {
    let mut values = conditions.into_iter();
    let mut result = values.next()??;
    for cond in values {
        result = unsafe { api.CreateOrCondition(&result, &cond?) }.ok()?;
    }
    Some(result)
}

const ITEMS: &[UIA_CONTROLTYPE_ID] = &[
    UIA_ButtonControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_TabItemControlTypeId,
];
const GROUPS: &[UIA_CONTROLTYPE_ID] = &[
    UIA_GroupControlTypeId,
    UIA_ListControlTypeId,
    UIA_TabControlTypeId,
    UIA_ToolBarControlTypeId,
];

// Only an exact document name, controls with episode-related names or
// candidates in a named episode list. No links, fields, page text or URLs.
fn find(
    ctx: &Chrome<'_>,
    root: &IUIAutomationElement,
    roles: &[UIA_CONTROLTYPE_ID],
    words: &[&str],
    exact: bool,
) -> Option<Vec<Control>> {
    if Instant::now() >= ctx.until {
        return None;
    }
    let api = &ctx.api;
    unsafe {
        let mut filter = any(
            api,
            roles.iter().map(|role| {
                api.CreatePropertyCondition(UIA_ControlTypePropertyId, &role.0.into())
                    .ok()
            }),
        )?;
        if !words.is_empty() {
            let flags = if exact {
                PropertyConditionFlags_None
            } else {
                PropertyConditionFlags(
                    PropertyConditionFlags_IgnoreCase.0 | PropertyConditionFlags_MatchSubstring.0,
                )
            };
            let labels = any(
                api,
                words.iter().map(|&word| {
                    api.CreatePropertyConditionEx(UIA_NamePropertyId, &word.into(), flags)
                        .ok()
                }),
            )?;
            filter = api.CreateAndCondition(&filter, &labels).ok()?;
        }
        let cache = api.CreateCacheRequest().ok()?;
        for property in [
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_ProcessIdPropertyId,
            UIA_AriaPropertiesPropertyId,
            UIA_SelectionItemIsSelectedPropertyId,
            UIA_ToggleToggleStatePropertyId,
        ] {
            cache.AddProperty(property).ok()?;
        }
        let matches = root
            .FindAllBuildCache(TreeScope_Descendants, &filter, &cache)
            .ok()?;
        let n = matches.Length().ok()?;
        if !(0..=256).contains(&n) || Instant::now() >= ctx.until {
            return None;
        }
        let mut out = vec![];
        for i in 0..n {
            let el = matches.GetElement(i).ok()?;
            if el.CachedProcessId().ok()? as u32 != ctx.target.pid
                || el.CachedIsOffscreen().ok()?.as_bool()
            {
                continue;
            }
            let role = el.CachedControlType().ok()?;
            let label = el.CachedName().ok()?.to_string();
            if roles.contains(&role) && valid_caption(&label) {
                out.push(Control {
                    role,
                    label,
                    selected: selected(&el),
                    el,
                });
            }
        }
        Some(out)
    }
}

fn same_parent(ctx: &Chrome<'_>, a: &Control, b: &Control) -> Option<bool> {
    unsafe {
        let first = ctx.walker.GetParentElement(&a.el).ok()?;
        let second = ctx.walker.GetParentElement(&b.el).ok()?;
        Some(ctx.api.CompareElements(&first, &second).ok()?.as_bool())
    }
}
fn choose(ctx: &Chrome<'_>, entries: &[Control], grouped: bool, forward: bool) -> Option<usize> {
    let mut direct = entries.iter().enumerate().filter(|(_, el)| {
        el.is(UIA_ButtonControlTypeId) && direction(&el.label, grouped) == Some(forward)
    });
    if let Some((i, selected)) = direct.next() {
        if direct.next().is_some() {
            return None;
        }
        // Generic "back" and "forward" need a real episode navigator and
        // their exact peer. They must never address browser history.
        if direction(&selected.label, false).is_none() {
            let mut peers = entries.iter().filter(|el| {
                el.is(UIA_ButtonControlTypeId) && direction(&el.label, true) == Some(!forward)
            });
            let peer = peers.next()?;
            if peers.next().is_some() || !same_parent(ctx, selected, peer)? {
                return None;
            }
        }
        return Some(i);
    }
    let rows = entries
        .iter()
        .enumerate()
        .filter(|(_, el)| ITEMS.contains(&el.role))
        .filter_map(|(i, el)| Some((i, number(&el.label, grouped)?, el.selected)))
        .collect::<Vec<_>>();
    let (a, b) = adjacent(&rows, forward)?;
    (entries[a].role == entries[b].role && same_parent(ctx, &entries[a], &entries[b])?).then_some(b)
}

// UIA can expose <a role="button"> as a button. Confirm the HTML
// element through the same IA2 provider used to identify a video. This
// is a read-only hit test in the selected window; never send a click at
// these coordinates. Only the original UIA command can be invoked.
fn html_control(ctx: &Chrome<'_>, control: &Control) -> Option<bool> {
    use windows::Win32::System::{Com::IDispatch, Variant::VARIANT};
    use windows::core::Interface;
    unsafe {
        let r = control.el.CurrentBoundingRectangle().ok()?;
        if r.left >= r.right || r.top >= r.bottom {
            return None;
        }
        let center = r.left.midpoint(r.right);
        let y = r.top.midpoint(r.bottom);
        let root = media_tag::from_window(ctx.target.hwnd)?;
        // A wide list row can expose only its text to the renderer's hit
        // test. In all cases require the same accessible name and bounds.
        let mut points = vec![center];
        if r.left.abs_diff(r.right) > 55 {
            points.push(r.left + 8);
        }
        for x in points {
            let mut item = root.clone();
            for _ in 0..6 {
                if Instant::now() >= ctx.until {
                    return None;
                }
                let hit = item.accHitTest(x, y).ok()?;
                if i32::try_from(&hit).ok() == Some(0) {
                    break;
                }
                let child = IDispatch::try_from(&hit)
                    .or_else(|_| item.get_accChild(&hit))
                    .ok()?
                    .cast::<IAccessible>()
                    .ok()?;
                if child == item {
                    break;
                }
                item = child;
            }
            let self_id = VARIANT::from(0i32);
            let mut matched = false;
            // Require a genuine control outside anchor ancestors.
            for _ in 0..8 {
                if Instant::now() >= ctx.until {
                    return None;
                }
                if let Some(tag) = media_tag::tag(&item) {
                    let tag = tag.to_ascii_lowercase();
                    if matches!(tag.as_str(), "a" | "area") {
                        return None;
                    }
                    if matches!(
                        tag.as_str(),
                        "iframe" | "body" | "html" | "#document" | "main"
                    ) {
                        break;
                    }
                    if matches!(
                        tag.as_str(),
                        "button" | "option" | "input" | "div" | "span" | "li" | "label"
                    ) {
                        let (mut l, mut t, mut w, mut h) = (0, 0, 0, 0);
                        item.accLocation(&mut l, &mut t, &mut w, &mut h, &self_id)
                            .ok()?;
                        if l.abs_diff(r.left) <= 2
                            && t.abs_diff(r.top) <= 2
                            && l.checked_add(w)?.abs_diff(r.right) <= 2
                            && t.checked_add(h)?.abs_diff(r.bottom) <= 2
                            && item
                                .get_accName(&self_id)
                                .is_ok_and(|s| s == control.label.as_str())
                        {
                            matched = true;
                        }
                    }
                }
                let Some(parent) = item.accParent().and_then(|d| d.cast::<IAccessible>()).ok()
                else {
                    break;
                };
                item = parent;
            }
            if matched {
                return Some(true);
            }
        }
    }
    None
}

fn perform(control: &Control) -> bool {
    unsafe {
        if control.role == UIA_ButtonControlTypeId {
            if let Ok(pattern) = control
                .el
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            {
                return pattern.Invoke().is_ok();
            }
            // aria-pressed buttons may offer only the Toggle pattern.
            return control
                .el
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .is_ok_and(|p| {
                    p.CurrentToggleState().ok() == Some(ToggleState_Off) && p.Toggle().is_ok()
                });
        }
        control
            .el
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            .is_ok_and(|p| p.CurrentIsSelected().is_ok_and(|s| !s.as_bool()) && p.Select().is_ok())
    }
}
fn has_video(source: isize, title: &str) -> bool {
    if visible_video(source).is_some() {
        return true;
    }
    active_mini(source).is_some()
        && audible_tabs(source)
            .iter()
            .filter(|(s, mini)| {
                *mini && exact_title(s.strip_suffix(" - YouTube").unwrap_or(s), title)
            })
            .count()
            == 1
}

// Chrome can populate its accessibility tree lazily on the very first
// request. Only retry read-only discovery; a dispatched command is final.
fn video_document(ctx: &Chrome<'_>, host: &BrowserWindow) -> Option<Control> {
    let caption = host.tab();
    let yt = format!("{caption} - YouTube");
    let warmup = Instant::now() + Duration::from_millis(480);
    while host.valid(true) && ctx.target.valid() && Instant::now() < ctx.until {
        let root = ctx.root(ctx.target.hwnd)?;
        if let Some(mut docs) = find(
            ctx,
            &root,
            &[UIA_DocumentControlTypeId],
            &[caption, &yt],
            true,
        ) {
            if docs.len() > 1 {
                return None;
            }
            if let Some(doc) = docs.pop()
                && has_video(host.hwnd, caption)
            {
                return Some(doc);
            }
        }
        if Instant::now() >= warmup {
            break;
        }
        thread::sleep(Duration::from_millis(85));
    }
    None
}

fn within_document(ctx: &Chrome<'_>, doc: &Control, selected: &Control) -> Option<bool> {
    let mut node = selected.el.clone();
    for _ in 0..28 {
        if Instant::now() >= ctx.until {
            return None;
        }
        unsafe {
            node = ctx.walker.GetParentElement(&node).ok()?;
            if node.CurrentProcessId().ok()? as u32 != ctx.target.pid {
                return None;
            }
            match node.CurrentControlType().ok()? {
                UIA_HyperlinkControlTypeId
                | UIA_EditControlTypeId
                | UIA_MenuControlTypeId
                | UIA_ButtonControlTypeId => {
                    return None;
                }
                UIA_DocumentControlTypeId
                    if ctx.api.CompareElements(&doc.el, &node).ok()?.as_bool() =>
                {
                    return Some(true);
                }
                _ => {}
            }
        }
    }
    None
}

fn run(source: isize, title: &str, forward: bool) -> Option<EpisodeReply> {
    let target = Target::passive(source)?;
    let mut buf = [0u16; 520];
    let len = unsafe { GetWindowTextW(target.hwnd, &mut buf) };
    if !(1..519).contains(&len) {
        return None;
    }
    let host = BrowserWindow {
        hwnd: source,
        owner: target.pid,
        name: "",
        title: String::from_utf16(&buf[..len as usize]).ok()?,
    };
    let caption = host.tab();
    if !exact_title(caption, title.strip_suffix(" - YouTube").unwrap_or(title)) {
        return None;
    }

    let ctx = Chrome::new(&target)?;
    if let Some(result) = cards::attempt(&ctx, &host, forward) {
        return Some(result);
    }
    if !target.valid() {
        return None;
    }
    let doc = video_document(&ctx, &host)?;
    let roles = [ITEMS, GROUPS].concat();
    let entries = find(
        &ctx,
        &doc.el,
        &roles,
        &["сери", "эпизод", "episode", "集", "话"],
        false,
    )?;
    let direct = entries
        .iter()
        .any(|e| e.is(UIA_ButtonControlTypeId) && direction(&e.label, false) == Some(forward));
    let groups = entries
        .iter()
        .filter(|e| GROUPS.contains(&e.role) && episode_group(&e.label))
        .collect::<Vec<_>>();
    let in_group;
    let selected = if !direct && !groups.is_empty() {
        let [group] = groups.as_slice() else {
            return None;
        };
        if !group.unchanged(target.pid) {
            return None;
        }
        in_group = find(&ctx, &group.el, ITEMS, &[], false)?;
        &in_group[choose(&ctx, &in_group, true, forward)?]
    } else {
        &entries[choose(&ctx, &entries, false, forward)?]
    };
    if Instant::now() >= ctx.until
        || !within_document(&ctx, &doc, selected)?
        || !html_control(&ctx, selected)?
        || !doc.unchanged(target.pid)
        || !selected.unchanged(target.pid)
        || !host.valid(true)
        || !target.valid()
        || Instant::now() >= ctx.until
    {
        return None;
    }
    perform(selected).then_some(EpisodeReply::Played)
}

/// Use the selected tab's own episode controls. Never simulate keyboard or
/// pointer input, activate a different window, launch a URL or retry a click.
pub fn switch(source: isize, title: &str, forward: bool) -> EpisodeReply {
    run(source, title, forward).unwrap_or(EpisodeReply::NoCommand)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_commands_require_episode_context() {
        for label in [
            "Перейти к следующей серии",
            "СЛЕДУЮЩАЯ СЕРИЯ →",
            "play next episode",
            "Следующий эпизод",
            "下一集 →",
            "播放下一集",
        ] {
            assert_eq!(direction(label, false), Some(true));
        }
        for label in [
            "Предыдущая серия",
            "← Перейти к предыдущему эпизоду",
            "Previous Episode",
            "上一集",
            "← 跳转到上一集",
        ] {
            assert_eq!(direction(label, false), Some(false));
        }
        for label in [
            "Назад",
            "Вперёд",
            "Next",
            "Forward",
            "Back",
            "上一个",
            "下一个",
        ] {
            assert_eq!(direction(label, false), None);
            assert!(direction(label, true).is_some());
        }
        for label in [
            "Вперёд 10 с",
            "Купить следующую серию",
            "Next episode promo",
            "Следующая страница",
            "Подписаться",
            "Сезон",
            "Предыдущий трек",
            "下一页",
            "下一集预告",
            "购买下一集",
            "快进10秒",
        ] {
            assert_eq!(direction(label, true), None);
        }
        assert!(episode_group("Навигация по сериям"));
        assert!(episode_group("选集"));
        assert!(episode_group("剧集列表"));
        assert!(!episode_group("Навигация"));
    }
    #[test]
    fn selection_is_local_and_never_guesses_or_wraps() {
        assert_eq!(number("Серия 12", false), Some(12));
        assert_eq!(number("04 серия", false), Some(4));
        assert_eq!(number("Episode #15", false), Some(15));
        assert_eq!(number("第12集", false), Some(12));
        assert_eq!(number("第 4 话", false), Some(4));
        for label in ["第1季", "第12集预告", "第3.5集", "第1季 第2集", "第集"] {
            assert_eq!(number(label, true), None);
        }
        assert_eq!(number("32", false), None);
        assert_eq!(number("32", true), Some(32));
        assert_eq!(number("Сезон 2", true), None);
        assert_eq!(number("Серия 2 сезон 1", true), None);
        let rows = [(0, 5, false), (1, 4, true), (2, 3, false)];
        assert_eq!(adjacent(&rows, true), Some((1, 0)));
        assert_eq!(adjacent(&rows, false), Some((1, 2)));
        assert_eq!(adjacent(&rows[1..], true), None);
        assert_eq!(adjacent(&[(0, 1, true), (1, 3, false)], true), None);
        assert_eq!(adjacent(&[(0, 1, false), (1, 2, false)], true), None);
        assert_eq!(adjacent(&[(0, 1, true), (1, 2, true)], true), None);
        assert_eq!(
            adjacent(&[(0, 1, true), (1, 2, false), (2, 2, false)], true),
            None
        );
        assert_eq!(
            adjacent(&[(0, 1, true), (1, 1, false), (2, 2, false)], true),
            None
        );
        assert!(aria_selected("setsize=5;selected=true;posinset=2"));
        assert!(!aria_selected("selected=false;current=false"));
        assert!(!aria_selected("label=selected=true;current=false"));
    }

    /// The matching browser is created by an external test driver
    /// and has an isolated profile and a fresh random token in its exact title.
    #[cfg(feature = "review")]
    #[test]
    #[ignore = "requires the disposable local episodes fixture"]
    fn fixture() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        let token = std::env::var("ORBITA_EPISODE_TEST").unwrap();
        assert!(token.len() == 32 && token.bytes().all(|c| c.is_ascii_hexdigit()));
        let title = format!("Orbita Test {token} Aurora");
        let matches: Vec<_> = crate::players::windows()
            .into_iter()
            .filter(|w| w.name == "Google Chrome" && w.tab() == title)
            .collect();
        let [host] = matches.as_slice() else {
            panic!("Expected one test host")
        };
        assert!(host.valid(true));
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let start = Instant::now();
        let forward = std::env::var("ORBITA_EPISODE_FORWARD").unwrap() == "1";
        let requested = if std::env::var_os("ORBITA_EPISODE_STALE").is_some() {
            format!("{title} (old)")
        } else {
            title
        };
        let iconic = std::env::var_os("ORBITA_EPISODE_MIN").is_some();
        let hwnd = HWND(host.hwnd as _);
        if iconic {
            unsafe {
                let _ = ShowWindowAsync(hwnd, SW_SHOWMINNOACTIVE);
            }
            thread::sleep(Duration::from_millis(210));
            assert!(unsafe { IsIconic(hwnd) }.as_bool());
        }
        let result = switch(host.hwnd, &requested, forward);
        let ok = result == EpisodeReply::Played;
        // The outer fixture independently checks the changed active card,
        // event count and that the browser remained minimized.
        let dispatched = iconic && result == EpisodeReply::Dispatched;
        println!("result={result:?}");
        if iconic {
            assert!(
                unsafe { IsIconic(hwnd) }.as_bool(),
                "Episode action restored Chrome"
            );
        }
        unsafe {
            CoUninitialize();
        }
        println!(
            "episode_switched={ok} elapsed_ms={}",
            start.elapsed().as_millis()
        );
        assert_eq!(
            ok || dispatched,
            std::env::var("ORBITA_EPISODE_EXPECT").unwrap() == "1"
        );
    }
}
