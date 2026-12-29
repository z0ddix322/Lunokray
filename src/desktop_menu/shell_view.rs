//! Resolve the actual Shell view. All interfaces live only in the menu's STA.
//! No path reconstruction, registry writes, shortcut simulation or file deletion.
use super::{
    input::{Site, modified},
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
            SystemServices::{
                SFGAO_CANCOPY, SFGAO_CANDELETE, SFGAO_CANMOVE, SFGAO_CANRENAME, SFGAO_FILESYSTEM,
                SFGAO_FOLDER,
            },
            Variant::VARIANT,
        },
        UI::{
            Accessibility::*,
            Shell::{PropertiesSystem::PSGetPropertyKeyFromName, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, s, w},
};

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
    selection: Option<IShellItemArray>,
}
const MAX_SELECTED: u32 = 32;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Background,
    Selected,
}
fn supported(hit: Hit, count: i32) -> bool {
    match hit {
        Hit::Background => count == 0,
        Hit::Selected => (1..=MAX_SELECTED as i32).contains(&count),
    }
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
    // At this point both halves of a verified desktop click belong to us.
    // Reproduce only the selection change that Explorer would have made.
    fn hit(&self, site: Site, current: &impl Fn() -> bool) -> Option<Hit> {
        unsafe {
            let mut element = self.api.ElementFromPoint(site.point).ok()?;
            for _ in 0..4 {
                if element.CurrentProcessId().ok()? as u32 != site.pid {
                    return None;
                }
                let kind = element.CurrentControlType().ok()?;
                if [UIA_ListItemControlTypeId, UIA_DataItemControlTypeId].contains(&kind) {
                    let selection = element
                        .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                            UIA_SelectionItemPatternId,
                        )
                        .ok()?;
                    if !selection.CurrentIsSelected().ok()?.as_bool() {
                        if !current() || !site.current() || modified() {
                            return None;
                        }
                        selection.Select().ok()?;
                    }
                    return selection
                        .CurrentIsSelected()
                        .ok()?
                        .as_bool()
                        .then_some(Hit::Selected);
                }
                if [UIA_ListControlTypeId, UIA_PaneControlTypeId].contains(&kind)
                    && element.CurrentNativeWindowHandle().ok()? == site.list()
                {
                    return Some(Hit::Background);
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
                    return None;
                }
                element = self.walker.GetParentElement(&element).ok()?;
            }
            None
        }
    }
    #[cfg(feature = "review")]
    pub fn desktop_bounds(&self) -> Option<RECT> {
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
            (bounds.left < bounds.right && bounds.top < bounds.bottom).then_some(bounds)
        }
    }
    pub fn prepare(&mut self, site: Site, current: impl Fn() -> bool) -> Option<Plan> {
        unsafe {
            if !current() || !site.current() {
                return None;
            }
            if self.desktop.as_ref().and_then(|v| v.GetWindow().ok()) != Some(site.view()) {
                self.desktop = desktop_view();
            }
            let view = self.desktop.clone()?;
            if view.GetWindow().ok()? != site.view() {
                return None;
            }
            let folder: IFolderView2 = view.cast().ok()?;
            let hit = self.hit(site, &current)?;
            let mut count = folder.ItemCount(SVGIO_SELECTION).ok()?;
            if hit == Hit::Background && count > 0 {
                let i = folder.GetSelectedItem(-1).ok()?;
                if i < 0 || !current() || !site.current() || modified() {
                    return None;
                }
                folder
                    .SelectItem(i, (SVSI_DESELECT.0 | SVSI_DESELECTOTHERS.0) as u32)
                    .ok()?;
                count = folder.ItemCount(SVGIO_SELECTION).ok()?;
            }
            if !current() || !supported(hit, count) {
                return None;
            }
            let (target, selection) = if hit == Hit::Background {
                (Target::Background(background(&folder)), None)
            } else {
                let items = folder.GetSelection(false).ok()?;
                if items.GetCount().ok()? != count as u32 {
                    return None;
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
                    .ok()?;
                if !flags.contains(SFGAO_FILESYSTEM) {
                    return None;
                }
                (
                    Target::Selected(Selection {
                        count: count as u32,
                        cut: flags.contains(SFGAO_CANMOVE),
                        copy: flags.contains(SFGAO_CANCOPY),
                        rename: flags.contains(SFGAO_CANRENAME),
                        delete: flags.contains(SFGAO_CANDELETE),
                        folder: flags.contains(SFGAO_FOLDER),
                    }),
                    Some(items),
                )
            };
            Some(Plan {
                site,
                target,
                view,
                folder,
                selection,
            })
        }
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
fn background(folder: &IFolderView2) -> Background {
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
        Background {
            size,
            arrange: flags & FWF_AUTOARRANGE.0 as u32 != 0,
            snap: flags & FWF_SNAPTOGRID.0 as u32 != 0,
            sort,
        }
    }
}
fn same_items(a: &IShellItemArray, b: &IShellItemArray) -> Option<()> {
    unsafe {
        let n = a.GetCount().ok()?;
        if n == 0 || n > MAX_SELECTED || n != b.GetCount().ok()? {
            return None;
        }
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
            if !self.site.current() || self.view.GetWindow().ok()? != self.site.view() {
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
    // Called only after an enabled action in the visible menu was committed.
    pub fn execute(self, parent: HWND, sub: Option<Flyout>, action: Action) {
        if action == Action::Cancel
            || !self.target.allows(sub, action)
            || self.unchanged().is_none()
        {
            return;
        }
        if action == Action::Native {
            self.site.native();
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
                Native | Fly(_) | Cancel => Some(()),
            }
        }
    }
    fn new_item(&self, folder: bool) -> Option<()> {
        if self.selection.is_some() || !matches!(self.target, Target::Background(_)) {
            return None;
        }
        unsafe {
            let desktop: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).ok()?;
            op.SetOwnerWindow(self.site.root()).ok()?;
            op.SetOperationFlags(FOF_RENAMEONCOLLISION | FOF_ALLOWUNDO | FOFX_ADDUNDORECORD)
                .ok()?;
            let (name, attr) = if folder {
                ("Новая папка", FILE_ATTRIBUTE_DIRECTORY)
            } else {
                ("Новый текстовый документ.txt", FILE_ATTRIBUTE_NORMAL)
            };
            op.NewItem(
                &desktop,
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
    fn ambiguous_or_stale_desktop_selections_never_offer_file_actions() {
        assert!(!supported(Hit::Selected, 0));
        assert!(!supported(Hit::Background, 1));
        assert!(!supported(Hit::Selected, 33));
        assert!(supported(Hit::Background, 0));
        assert!(supported(Hit::Selected, 2));
    }
}
