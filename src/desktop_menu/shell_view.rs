//! Resolve the actual Shell view. All interfaces live only in the menu's STA.
//! No path reconstruction, registry writes, shortcut simulation or file deletion.
use super::{
    health::Fallback,
    input::{Site, modified, pointer_busy},
    model::{Action, Background, Flyout, Selection, Sort, Target},
};
use crate::{i18n::tr, system};
use std::mem::size_of;
use windows::{
    Win32::{
        Foundation::*,
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        System::{
            Com::{
                CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, IDispatch, IServiceProvider,
            },
            DataExchange::IsClipboardFormatAvailable,
            Ole::CF_HDROP,
            SystemServices::{
                SFGAO_CANCOPY, SFGAO_CANDELETE, SFGAO_CANMOVE, SFGAO_CANRENAME, SFGAO_FILESYSTEM,
                SFGAO_FOLDER,
            },
            Variant::{VARIANT, VT_DISPATCH, VT_I4},
        },
        UI::{
            Accessibility::*,
            Shell::{PropertiesSystem::PSGetPropertyKeyFromName, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, s, w},
};

mod batch;
mod explorer;
#[cfg(feature = "review")]
mod inspect;
#[cfg(feature = "review")]
pub(super) use inspect::test_folder_view;
mod list;
mod shelf;

pub(super) struct Resolver {
    api: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
    desktop: Option<IShellView>,
}

pub(super) struct Plan {
    pub site: Site,
    pub target: Target,
    view: IShellView,
    folder: IFolderView2,
    location: Option<IShellItem>,
    selection: Option<IShellItemArray>,
}
// Above this size, prefer two Shell ID arrays to a round trip per item.
const BATCH_THRESHOLD: u32 = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Background,
    Selected,
}
fn supported(hit: Hit, count: i32) -> bool {
    match hit {
        Hit::Background => count == 0,
        Hit::Selected => count > 0,
    }
}
enum PointTarget {
    Background,
    Item(IUIAutomationSelectionItemPattern),
    Icon(list::Icon),
    Unsupported,
}
// Ask the very same list window that received the press. The list client
// itself means background. Empty results, children and COM errors are not
// evidence of empty space.
fn list_client(hwnd: HWND) -> Option<IAccessible> {
    unsafe {
        let mut raw = std::ptr::null_mut();
        AccessibleObjectFromWindow(hwnd, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw)
            .ok()?;
        if raw.is_null() {
            return None;
        }
        Some(IAccessible::from_raw(raw))
    }
}
#[cfg(feature = "review")]
pub(super) fn test_list_hit(hwnd: HWND, point: POINT, select: bool) -> Option<bool> {
    match list::detect(hwnd, point)? {
        list::Target::Background => Some(false),
        list::Target::OtherChild => None,
        list::Target::Item(icon) => {
            if select {
                if crate::shell::pid(hwnd) != std::process::id() || crate::shell::tray().is_some() {
                    return None;
                }
                icon.select(|| crate::shell::pid(hwnd) == std::process::id())?;
            }
            Some(true)
        }
    }
}
fn list_result(role: &VARIANT, hit: &VARIANT) -> Option<bool> {
    if role.vt() != VT_I4 || i32::try_from(role).ok()? != ROLE_SYSTEM_LIST as i32 {
        return None;
    }
    if hit.vt() == VT_DISPATCH {
        return Some(false);
    }
    if hit.vt() != VT_I4 {
        return None;
    }
    match i32::try_from(hit).ok()? {
        0 => Some(true),
        1.. => Some(false),
        _ => None,
    }
}
// A transparent overlay can be visible to UI Automation even though Windows
// sends the click to the list below it. A confirmed list hit takes priority.
// A child must never be treated as empty space if the two providers disagree.
fn resolve_target(
    list: Option<list::Target>,
    automation: impl FnOnce() -> Option<PointTarget>,
) -> Option<PointTarget> {
    match list {
        Some(list::Target::Background) => Some(PointTarget::Background),
        Some(list::Target::Item(icon)) => Some(PointTarget::Icon(icon)),
        Some(list::Target::OtherChild) => match automation()? {
            PointTarget::Background => Some(PointTarget::Unsupported),
            other => Some(other),
        },
        None => automation(),
    }
}
// Only repeat a read. Never run a selection change or command twice.
fn probe_point<T>(
    mut read: impl FnMut() -> Option<T>,
    current: impl FnOnce() -> bool,
) -> Option<T> {
    read().or_else(|| if current() { read() } else { None })
}
impl Resolver {
    pub fn new() -> Option<Self> {
        unsafe {
            let api: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            api.SetConnectionTimeout(200).ok()?;
            api.SetTransactionTimeout(200).ok()?;
            let walker = api.RawViewWalker().ok()?;
            // Only obtain the view interface here. A selection is queried
            // later, strictly in response to a real eligible button press.
            Some(Self {
                api,
                walker,
                desktop: desktop_view(),
            })
        }
    }
    fn locate(&self, site: Site) -> Option<PointTarget> {
        resolve_target(list::detect(site.list(), site.point), || {
            self.automation_target(site)
        })
    }
    fn automation_target(&self, site: Site) -> Option<PointTarget> {
        unsafe {
            let mut element = self.api.ElementFromPoint(site.point).ok()?;
            let mut item = None;
            for _ in 0..6 {
                if element.CurrentProcessId().ok()? as u32 != site.pid {
                    return None;
                }
                let kind = element.CurrentControlType().ok()?;
                if [UIA_ListItemControlTypeId, UIA_DataItemControlTypeId].contains(&kind) {
                    item = Some(
                        element
                            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                                UIA_SelectionItemPatternId,
                            )
                            .ok()?,
                    );
                }
                if [UIA_ListControlTypeId, UIA_PaneControlTypeId].contains(&kind)
                    && element.CurrentNativeWindowHandle().ok()? == site.list()
                {
                    // A matching Explorer process alone is not sufficient.
                    // An icon must belong to this particular desktop list.
                    return Some(item.map_or(PointTarget::Background, PointTarget::Item));
                }
                if [
                    UIA_EditControlTypeId,
                    UIA_ButtonControlTypeId,
                    UIA_HeaderControlTypeId,
                    UIA_HeaderItemControlTypeId,
                    UIA_ScrollBarControlTypeId,
                    UIA_CheckBoxControlTypeId,
                ]
                .contains(&kind)
                {
                    return Some(PointTarget::Unsupported);
                }
                element = self.walker.GetParentElement(&element).ok()?;
            }
            None
        }
    }
    fn hit(&self, site: Site, current: &impl Fn() -> bool) -> Option<Hit> {
        // UI Automation can still resolve the just-hidden layered popup.
        // Query the live desktop again before taking the Shell fallback.
        let valid = || current() && site.current() && !pointer_busy();
        match probe_point(|| self.locate(site), valid)? {
            PointTarget::Unsupported => None,
            PointTarget::Background => Some(Hit::Background),
            PointTarget::Icon(icon) => icon.select(valid).map(|()| Hit::Selected),
            PointTarget::Item(selection) => unsafe {
                if !selection.CurrentIsSelected().ok()?.as_bool() {
                    if !valid() {
                        return None;
                    }
                    selection.Select().ok()?;
                }
                selection
                    .CurrentIsSelected()
                    .ok()?
                    .as_bool()
                    .then_some(Hit::Selected)
            },
        }
    }
    // No Select, Invoke or menu presentation in the interactive desktop test.
    #[cfg(feature = "review")]
    pub fn check_list_item(&self, hwnd: HWND) -> Option<serde_json::Value> {
        let list = list_client(hwnd)?;
        let mut tested = 0;
        let mut ready = 0;
        let mut wrong = 0;
        unsafe {
            for index in 1..=list.accChildCount().ok()?.min(8) {
                let id = VARIANT::from(index);
                let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
                if list
                    .accLocation(&mut x, &mut y, &mut w, &mut h, &id)
                    .is_err()
                    || w <= 0
                    || h <= 0
                {
                    continue;
                }
                let point = POINT {
                    x: x.checked_add(w / 2)?,
                    y: y.checked_add(h / 3)?,
                };
                let hit = list.accHitTest(point.x, point.y).ok()?;
                if hit.vt() == VT_DISPATCH
                    || (hit.vt() == VT_I4 && i32::try_from(&hit).ok() == Some(index))
                {
                    tested += 1;
                    match test_list_hit(hwnd, point, false) {
                        Some(true) => ready += 1,
                        Some(false) => wrong += 1,
                        None => (),
                    }
                }
            }
        }
        Some(serde_json::json!({"tested":tested,"ready":ready,"mistakenForBackground":wrong}))
    }
    #[cfg(feature = "review")]
    pub fn check_background(&self, site: Site) -> &'static str {
        if !site.current() {
            return "Changed";
        }
        match self.locate(site) {
            Some(PointTarget::Background) => (),
            Some(PointTarget::Item(_) | PointTarget::Icon(_)) => return "Item",
            Some(PointTarget::Unsupported) => return "Control",
            None => return "Unresolved",
        }
        unsafe {
            let Some(view) = self.desktop.as_ref() else {
                return "NoView";
            };
            if view.GetWindow().ok() != Some(site.view()) {
                return "Changed";
            }
            let Ok(folder) = view.cast::<IFolderView2>() else {
                return "NoFolder";
            };
            match folder.ItemCount(SVGIO_SELECTION) {
                Ok(0) => {
                    let plan = Plan {
                        site,
                        target: Target::Background(background(&folder, None)),
                        location: None,
                        view: view.clone(),
                        folder,
                        selection: None,
                    };
                    if !plan.still_selected() {
                        return "Changed";
                    }
                    if super::Popup::prepare(plan.target, site.point, &mut None).is_some() {
                        "Ready"
                    } else {
                        "RenderFailed"
                    }
                }
                Ok(_) => "Selected",
                Err(_) => "NoCount",
            }
        }
    }
    #[cfg(feature = "review")]
    pub fn desktop_bounds(&self) -> Option<(HWND, HWND, RECT)> {
        unsafe {
            let view = self.desktop.as_ref()?.GetWindow().ok()?;
            let pid = crate::shell::pid(GetShellWindow());
            if pid == 0
                || crate::shell::pid(view) != pid
                || crate::shell::class(view) != "SHELLDLL_DefView"
            {
                return None;
            }
            let list = FindWindowExW(Some(view), None, w!("SysListView32"), PCWSTR::null()).ok()?;
            if crate::shell::pid(list) != pid {
                return None;
            }
            let mut bounds = RECT::default();
            GetWindowRect(list, &mut bounds).ok()?;
            (bounds.left < bounds.right && bounds.top < bounds.bottom)
                .then_some((view, list, bounds))
        }
    }
    // Never reselect or resolve the drop target. A stationary mouse chord
    // may also request an empty background menu, a file drag never may.
    fn origin(&self, site: Site) -> Option<Hit> {
        match self.locate(site)? {
            PointTarget::Background => Some(Hit::Background),
            PointTarget::Icon(icon) => icon.selected()?.then_some(Hit::Selected),
            PointTarget::Item(item) => unsafe {
                item.CurrentIsSelected()
                    .ok()?
                    .as_bool()
                    .then_some(Hit::Selected)
            },
            PointTarget::Unsupported => None,
        }
    }

    pub fn drag_source(&mut self, site: Site, held: bool) -> Option<Plan> {
        if !site.attached() {
            return None;
        }
        let hit = self.origin(site)?;
        if !held && hit != Hit::Selected {
            return None;
        }
        unsafe {
            let view = if site.explorer() {
                explorer::resolve(site)?
            } else {
                if self.desktop.as_ref().and_then(|v| v.GetWindow().ok()) != Some(site.view()) {
                    self.desktop = desktop_view();
                }
                self.desktop.clone()?
            };
            if view.GetWindow().ok()? != site.view() {
                return None;
            }
            let folder: IFolderView2 = view.cast().ok()?;
            let location = if site.explorer() {
                Some(explorer::location(&folder)?)
            } else {
                None
            };
            let count = folder.ItemCount(SVGIO_SELECTION).ok()?;
            if !supported(hit, count) {
                return None;
            }
            let (target, selection) = if hit == Hit::Selected {
                let (target, items) = selection_target(&folder, count).ok()?;
                (target, Some(items))
            } else {
                (
                    Target::Background(background(&folder, location.as_ref())),
                    None,
                )
            };
            if self.origin(site) != Some(hit) || !site.attached() {
                return None;
            }
            Some(Plan {
                site,
                target,
                view,
                folder,
                location,
                selection,
            })
        }
    }
    pub fn prepare(&mut self, site: Site, current: impl Fn() -> bool) -> Result<Plan, Fallback> {
        use Fallback::*;
        unsafe {
            if !current() || !site.current() {
                return Err(Stale);
            }
            let view = if site.explorer() {
                explorer::resolve(site).ok_or(View)?
            } else {
                if self.desktop.as_ref().and_then(|v| v.GetWindow().ok()) != Some(site.view()) {
                    self.desktop = desktop_view();
                }
                self.desktop.clone().ok_or(View)?
            };
            if view.GetWindow().map_err(|_| View)? != site.view() {
                return Err(Stale);
            }
            let folder: IFolderView2 = view.cast().map_err(|_| View)?;
            let location = if site.explorer() {
                Some(explorer::location(&folder).ok_or(Location)?)
            } else {
                None
            };
            let valid = || current() && in_folder(site, &view, &folder, location.as_ref());
            let hit = self.hit(site, &valid).ok_or(HitTest)?;
            let mut count = folder
                .ItemCount(SVGIO_SELECTION)
                .map_err(|_| SelectionRead)?;
            if hit == Hit::Background && count > 0 {
                let i = folder.GetSelectedItem(-1).map_err(|_| SelectionRead)?;
                if i < 0 || !valid() || !site.current() || pointer_busy() {
                    return Err(Stale);
                }
                folder
                    .SelectItem(i, (SVSI_DESELECT.0 | SVSI_DESELECTOTHERS.0) as u32)
                    .map_err(|_| SelectionRead)?;
                count = folder
                    .ItemCount(SVGIO_SELECTION)
                    .map_err(|_| SelectionRead)?;
            }
            if !current() || !supported(hit, count) {
                return Err(SelectionRead);
            }
            let (target, selection) = if hit == Hit::Background {
                (
                    Target::Background(background(&folder, location.as_ref())),
                    None,
                )
            } else {
                let (target, items) = selection_target(&folder, count)?;
                (target, Some(items))
            };
            Ok(Plan {
                site,
                target,
                view,
                folder,
                location,
                selection,
            })
        }
    }
}

fn selection_target(
    folder: &IFolderView2,
    count: i32,
) -> Result<(Target, IShellItemArray), Fallback> {
    use Fallback::{SelectionRead, ShellObject, Stale};
    if !supported(Hit::Selected, count) {
        return Err(SelectionRead);
    }
    unsafe {
        let items = folder.GetSelection(false).map_err(|_| SelectionRead)?;
        if items.GetCount().map_err(|_| SelectionRead)? != count as u32 {
            return Err(Stale);
        }
        let flags = items
            .GetAttributes(
                SIATTRIBFLAGS_AND,
                SFGAO_CANMOVE
                    | SFGAO_CANCOPY
                    | SFGAO_CANRENAME
                    | SFGAO_CANDELETE
                    | SFGAO_FILESYSTEM
                    | SFGAO_FOLDER,
            )
            .map_err(|_| SelectionRead)?;
        if !flags.contains(SFGAO_FILESYSTEM) {
            return Err(ShellObject);
        }
        Ok((
            Target::Selected(Selection {
                count: count as u32,
                cut: flags.contains(SFGAO_CANMOVE),
                copy: flags.contains(SFGAO_CANCOPY),
                rename: flags.contains(SFGAO_CANRENAME),
                delete: flags.contains(SFGAO_CANDELETE),
                folder: flags.contains(SFGAO_FOLDER),
            }),
            items,
        ))
    }
}
fn active_view(disp: IDispatch) -> Option<IShellView> {
    unsafe {
        let provider: IServiceProvider = disp.cast().ok()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).ok()?;
        browser.QueryActiveShellView().ok()
    }
}
fn desktop_view() -> Option<IShellView> {
    unsafe {
        if GetShellWindow().is_invalid() {
            return None;
        }
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut handle = 0;
        let disp = windows
            .FindWindowSW(
                &VARIANT::from(CSIDL_DESKTOP as i32),
                &VARIANT::default(),
                SWC_DESKTOP,
                &mut handle,
                SWFO_NEEDDISPATCH,
            )
            .ok()?;
        active_view(disp)
    }
}
fn property(sort: Sort) -> Option<PROPERTYKEY> {
    let name = match sort {
        Sort::Name => w!("System.ItemNameDisplay"),
        Sort::Kind => w!("System.ItemTypeText"),
        Sort::Size => w!("System.Size"),
        Sort::Modified => w!("System.DateModified"),
    };
    let mut key = PROPERTYKEY::default();
    unsafe { PSGetPropertyKeyFromName(name, &mut key) }.ok()?;
    Some(key)
}
// Explorer can expose the same directory through different namespace
// parents. Let the Shell also compare filesystem paths for this case.
fn same_location(a: &IShellItem, b: &IShellItem) -> bool {
    let flags = (SICHINT_CANONICAL.0 | SICHINT_TEST_FILESYSPATH_IF_NOT_EQUAL.0) as u32;
    unsafe { a.Compare(b, flags).ok() == Some(0) }
}
fn in_folder(
    site: Site,
    view: &IShellView,
    folder: &IFolderView2,
    location: Option<&IShellItem>,
) -> bool {
    if !site.explorer() {
        return location.is_none();
    }
    let Some(captured) = location else {
        return false;
    };
    if !explorer::active(site, view) {
        return false;
    }
    explorer::location(folder).is_some_and(|here| same_location(&here, captured))
}
fn paste_available() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}
fn directory(item: &IShellItem) -> bool {
    let both = SFGAO_FILESYSTEM | SFGAO_FOLDER;
    unsafe { item.GetAttributes(both) }.is_ok_and(|flags| flags.contains(both))
}
fn background(folder: &IFolderView2, location: Option<&IShellItem>) -> Background {
    unsafe {
        let (mut mode, mut size) = (FVM_ICON, 0);
        let _ = folder.GetViewModeAndIconSize(&mut mode, &mut size);
        let flags = folder.GetCurrentFolderFlags().unwrap_or_default();
        let mut cols = [SORTCOLUMN::default()];
        let sort = folder.GetSortColumns(&mut cols).ok().and_then(|_| {
            [Sort::Name, Sort::Size, Sort::Kind, Sort::Modified]
                .into_iter()
                .find(|&s| property(s) == Some(cols[0].propkey))
                .map(|s| (s, cols[0].direction == SORT_ASCENDING))
        });
        let can_create = location.is_none_or(directory);
        Background {
            explorer: location.is_some(),
            can_create,
            can_paste: can_create && paste_available(),
            size: if location.is_some() && mode != FVM_ICON {
                0
            } else {
                size
            },
            arrange: flags & FWF_AUTOARRANGE.0 as u32 != 0,
            snap: flags & FWF_SNAPTOGRID.0 as u32 != 0,
            sort,
        }
    }
}
fn same_items(a: &IShellItemArray, b: &IShellItemArray) -> Option<()> {
    unsafe {
        let n = a.GetCount().ok()?;
        if n == 0 || n != b.GetCount().ok()? {
            return None;
        }
        if n > BATCH_THRESHOLD
            && let Some(equal) = batch::same(a, b, n)
        {
            return equal.then_some(());
        }
        // Some providers expose canonical Shell items only.
        for i in 0..n {
            let first = a.GetItemAt(i).ok()?;
            let second = b.GetItemAt(i).ok()?;
            if first.Compare(&second, SICHINT_CANONICAL.0 as u32).ok()? != 0 {
                return None;
            }
        }
        Some(())
    }
}
impl Plan {
    fn unchanged(&self) -> Option<()> {
        unsafe {
            if !self.site.current()
                || self.view.GetWindow().ok()? != self.site.view()
                || !in_folder(self.site, &self.view, &self.folder, self.location.as_ref())
            {
                return None;
            }
            match &self.selection {
                Some(items) => same_items(items, &self.folder.GetSelection(false).ok()?),
                None => (self.folder.ItemCount(SVGIO_SELECTION).ok()? == 0).then_some(()),
            }
        }
    }
    pub fn still_selected(&self) -> bool {
        self.unchanged().is_some()
    }
    pub fn still_at_origin(&self, resolver: &Resolver) -> bool {
        let expected = if self.selection.is_some() {
            Hit::Selected
        } else {
            Hit::Background
        };
        resolver.origin(self.site) == Some(expected) && self.still_selected()
    }
    // Called only after an enabled action in the visible menu was committed.
    pub fn execute(
        self,
        parent: HWND,
        sub: Option<Flyout>,
        action: Action,
        shelf: &crate::shelf::Shelf,
        gesture: &super::Gesture,
        point: POINT,
    ) {
        if action == Action::Cancel
            || !self.target.allows(sub, action)
            || self.unchanged().is_none()
        {
            return;
        }
        if action == Action::Native {
            self.site.native();
        } else if action == Action::AddToShelf {
            self.put_on_shelf(shelf, gesture, point);
        } else {
            // A started command or a failed provider must never open the
            // Shell menu on the next left click. Native is an explicit action.
            let _ = self.invoke(parent, action);
        }
    }
    fn invoke(&self, parent: HWND, action: Action) -> Option<()> {
        use Action::*;
        unsafe {
            match action {
                Settings => PostMessageW(Some(parent), crate::OPEN_LOOK, WPARAM(0), LPARAM(0)).ok(),
                Display => system::launch("ms-settings:display", "").then_some(()),
                Personalize => system::launch("ms-settings:personalization", "").then_some(()),
                Refresh => self.view.Refresh().ok(),
                Size(px) => self.folder.SetViewModeAndIconSize(FVM_ICON, px).ok(),
                Arrange | Snap => {
                    let flag = if action == Arrange {
                        FWF_AUTOARRANGE
                    } else {
                        FWF_SNAPTOGRID
                    }
                    .0 as u32;
                    let current = self.folder.GetCurrentFolderFlags().ok()?;
                    self.folder
                        .SetCurrentFolderFlags(flag, (!current) & flag)
                        .ok()
                }
                SortBy(by) => {
                    let propkey = property(by)?;
                    let mut cols = [SORTCOLUMN::default()];
                    let descending = self.folder.GetSortColumns(&mut cols).is_ok()
                        && cols[0].propkey == propkey
                        && cols[0].direction == SORT_ASCENDING;
                    self.folder
                        .SetSortColumns(&[SORTCOLUMN {
                            propkey,
                            direction: if descending {
                                SORT_DESCENDING
                            } else {
                                SORT_ASCENDING
                            },
                        }])
                        .ok()
                }
                Paste | FolderProperties => {
                    let (context, verb): (IContextMenu, _) = if action == Paste {
                        if !paste_available() {
                            return None;
                        }
                        (self.view.GetItemObject(SVGIO_BACKGROUND).ok()?, s!("paste"))
                    } else {
                        (
                            self.location
                                .as_ref()?
                                .BindToHandler(None, &BHID_SFUIObject)
                                .ok()?,
                            s!("properties"),
                        )
                    };
                    self.unchanged()?;
                    context
                        .InvokeCommand(&CMINVOKECOMMANDINFO {
                            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                            hwnd: self.site.root(),
                            lpVerb: verb,
                            nShow: SW_SHOWNORMAL.0,
                            ..Default::default()
                        })
                        .ok()
                }
                Folder | Document => self.new_item(action == Folder),
                Rename => {
                    let selected = self.selection.as_ref()?;
                    let index = self.folder.GetSelectedItem(-1).ok()?;
                    if index < 0 {
                        return None;
                    }
                    let item: IShellItem = self.folder.GetItem(index).ok()?;
                    if item
                        .Compare(&selected.GetItemAt(0).ok()?, SICHINT_CANONICAL.0 as u32)
                        .ok()?
                        != 0
                    {
                        return None;
                    }
                    let _ = SetForegroundWindow(self.site.root());
                    self.folder
                        .SelectItem(index, (SVSI_EDIT.0 | SVSI_FOCUSED.0) as u32)
                        .ok()
                }
                Cut | Copy | Open | OpenWith | Properties | ConfirmDelete => {
                    let items = self.selection.as_ref()?;
                    let verb = match action {
                        Cut => s!("cut"),
                        Copy => s!("copy"),
                        Open => s!("open"),
                        OpenWith => s!("openas"),
                        Properties => s!("properties"),
                        ConfirmDelete if !modified() => s!("delete"),
                        _ => return Some(()),
                    };
                    // Bind the command to the verified snapshot rather than
                    // asking Explorer to act on a potentially newer selection.
                    let context: IContextMenu = items.BindToHandler(None, &BHID_SFUIObject).ok()?;
                    self.unchanged()?;
                    if action == ConfirmDelete && modified() {
                        return Some(());
                    }
                    context
                        .InvokeCommand(&CMINVOKECOMMANDINFO {
                            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                            hwnd: self.site.root(),
                            lpVerb: verb,
                            nShow: SW_SHOWNORMAL.0,
                            ..Default::default()
                        })
                        .ok()
                }
                Native | AddToShelf | Fly(_) | Cancel => Some(()),
            }
        }
    }
    fn new_item(&self, folder: bool) -> Option<()> {
        if self.selection.is_some() || !matches!(self.target, Target::Background(_)) {
            return None;
        }
        unsafe {
            let destination: IShellItem = match (&self.location, self.site.explorer()) {
                (Some(item), true) if directory(item) => item.clone(),
                (None, false) => {
                    SHGetKnownFolderItem(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?
                }
                _ => return None,
            };
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).ok()?;
            op.SetOwnerWindow(self.site.root()).ok()?;
            op.SetOperationFlags(FOF_RENAMEONCOLLISION | FOF_ALLOWUNDO | FOFX_ADDUNDORECORD)
                .ok()?;
            let (name, attr) = if folder {
                ("Новая папка", FILE_ATTRIBUTE_DIRECTORY)
            } else {
                ("Новый текстовый документ.txt", FILE_ATTRIBUTE_NORMAL)
            };
            self.unchanged()?;
            op.NewItem(
                &destination,
                attr.0,
                &HSTRING::from(tr(name)),
                PCWSTR::null(),
                None,
            )
            .ok()?;
            // Once Windows owns the operation never retry it on abort.
            op.PerformOperations().ok()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_direct_hit_on_the_list_client_proves_background() {
        let list = VARIANT::from(ROLE_SYSTEM_LIST as i32);
        let item = VARIANT::from(ROLE_SYSTEM_LISTITEM as i32);
        let client = VARIANT::from(CHILDID_SELF as i32);
        assert_eq!(list_result(&list, &client), Some(true));
        assert_eq!(list_result(&list, &VARIANT::from(1i32)), Some(false));
        assert_eq!(list_result(&list, &VARIANT::from(-1i32)), None);
        assert_eq!(list_result(&list, &VARIANT::default()), None);
        assert_eq!(list_result(&list, &VARIANT::from(0u32)), None);
        assert_eq!(list_result(&item, &client), None);
    }
    #[test]
    fn a_transparent_window_cannot_steal_a_verified_background_click() {
        for _ in 0..3 {
            assert!(matches!(
                resolve_target(Some(list::Target::Background), || panic!(
                    "foreign window queried"
                )),
                Some(PointTarget::Background)
            ));
        }
        assert!(matches!(
            resolve_target(Some(list::Target::OtherChild), || Some(
                PointTarget::Background
            )),
            Some(PointTarget::Unsupported)
        ));
        assert!(matches!(
            resolve_target(None, || Some(PointTarget::Background)),
            Some(PointTarget::Background)
        ));
        assert!(resolve_target(None, || None).is_none());
        assert!(resolve_target(Some(list::Target::OtherChild), || None).is_none());
    }
    #[test]
    fn repeated_click_retries_a_transient_lookup_only_while_current() {
        let mut reads = 0;
        let result = probe_point(
            || {
                reads += 1;
                (reads == 2).then_some(Hit::Background)
            },
            || true,
        );
        assert!(result == Some(Hit::Background));
        assert_eq!(reads, 2);
        let mut reads = 0;
        assert!(
            probe_point(
                || {
                    reads += 1;
                    None::<Hit>
                },
                || false
            )
            .is_none()
        );
        assert_eq!(reads, 1);
        assert!(matches!(
            probe_point(
                || Some(PointTarget::Unsupported),
                || panic!("unsupported target must not be retried")
            ),
            Some(PointTarget::Unsupported)
        ));
    }
    #[test]
    fn ambiguous_or_stale_desktop_selections_never_offer_file_actions() {
        assert!(!supported(Hit::Selected, 0));
        assert!(!supported(Hit::Background, 1));
        assert!(!supported(Hit::Selected, -1));
        for count in [1, 2, 31, 32, 33, 653, 4096, 65_536] {
            assert!(supported(Hit::Selected, count));
            assert!(!supported(Hit::Background, count));
        }
        assert!(supported(Hit::Background, 0));
        assert!(supported(Hit::Selected, 2));
    }
}
