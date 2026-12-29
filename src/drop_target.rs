//! Native Explorer drops. The OLE callbacks never borrow the bar or run a command.
//! Only screen points and owned names cross the boundary into the UI loop.
use std::sync::{Arc, Mutex, MutexGuard};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, POINT, POINTL, RECT},
        System::{
            Com::{CoTaskMemFree, IDataObject},
            Ole::{
                DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{
            IShellItem, IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN,
            SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_PARENTRELATIVEPARSING,
        },
    },
    core::{Error, Ref, Result, implement},
};

const MAX_ITEMS: u32 = 32;
const MAX_BYTES: usize = 64 * 1024;
const MAX_EVENTS: usize = 16;

#[derive(Debug, PartialEq)]
pub enum Event {
    Hover(POINT),
    FileHover(POINT),
    Leave,
    Drop(POINT, Vec<String>),
}

/// Keep one registration per physical window. Drop it on the UI thread *before*
/// DestroyWindow, including when a display disappears or changes roles.
pub struct Target {
    hwnd: HWND,
    inbox: Inbox,
}

impl Target {
    pub fn attach(hwnd: HWND) -> Option<Self> {
        // RegisterDragDrop takes a reference. OLE releases it on RevokeDragDrop.
        Self::register(hwnd).map(|(target, _)| target)
    }

    fn register(hwnd: HWND) -> Option<(Self, IDropTarget)> {
        unsafe { OleInitialize(None) }.ok()?;
        let inbox = Inbox::default();
        let receiver: IDropTarget = Receiver {
            inbox: inbox.clone(),
        }
        .into();
        if unsafe { RegisterDragDrop(hwnd, &receiver) }.is_err() {
            // In particular, never revoke someone else's registration on failure.
            drop(receiver);
            unsafe { OleUninitialize() };
            return None;
        }
        Some((Self { hwnd, inbox }, receiver))
    }

    /// The actual dock in physical screen coordinates, not its transparent canvas.
    pub fn area(&self, area: Option<RECT>) {
        self.inbox.lock().set_area(area);
    }

    /// Optional thumbnail row above the dock. A document can hover a window
    /// there, but the row never accepts pinned shortcuts or any drop.
    pub fn file_area(&self, area: Option<RECT>) {
        self.inbox.lock().set_file_area(area);
    }

    pub fn take(&self) -> Vec<Event> {
        std::mem::take(&mut self.inbox.lock().events)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.area(None);
        self.file_area(None);
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
            OleUninitialize();
        }
    }
}

#[derive(Default, Clone)]
struct Inbox(Arc<Mutex<State>>);
impl Inbox {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(PartialEq)]
enum Offer {
    Apps(Vec<String>),
    Other,
}

#[derive(Default)]
struct State {
    area: Option<RECT>,
    file_area: Option<RECT>,
    offer: Option<Offer>,
    over: Option<POINT>,
    events: Vec<Event>,
}

fn choose(allowed: DROPEFFECT) -> DROPEFFECT {
    // LINK is the natural action. COPY is safe for sources not offering LINK.
    // MOVE could cause the source to delete the original shortcut.
    if allowed.contains(DROPEFFECT_LINK) {
        DROPEFFECT_LINK
    } else if allowed.contains(DROPEFFECT_COPY) {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

impl State {
    fn inside(area: Option<RECT>, pt: POINT) -> bool {
        area.is_some_and(|r| (r.left..r.right).contains(&pt.x) && (r.top..r.bottom).contains(&pt.y))
    }

    fn accepts_hover(&self, pt: POINT) -> bool {
        Self::inside(self.area, pt)
            || matches!(self.offer, Some(Offer::Other)) && Self::inside(self.file_area, pt)
    }

    fn set_area(&mut self, area: Option<RECT>) {
        self.area = area;
        self.recheck_hover();
    }

    fn set_file_area(&mut self, area: Option<RECT>) {
        self.file_area = area;
        self.recheck_hover();
    }

    fn recheck_hover(&mut self) {
        if self.over.is_some_and(|pt| !self.accepts_hover(pt)) {
            self.clear_hover();
        }
    }

    fn coalesce(&mut self) {
        if matches!(
            self.events.last(),
            Some(Event::Hover(_) | Event::FileHover(_))
        ) {
            self.events.pop();
        }
    }

    fn clear_hover(&mut self) {
        if self.over.take().is_some() {
            self.coalesce();
            if !matches!(self.events.last(), Some(Event::Leave)) {
                self.events.push(Event::Leave);
            }
        }
    }

    fn leave(&mut self) {
        self.offer = None;
        self.clear_hover();
    }

    fn motion(&mut self, pt: POINT, allowed: DROPEFFECT) -> DROPEFFECT {
        self.coalesce();
        if !self.accepts_hover(pt) || self.events.len() >= MAX_EVENTS {
            self.clear_hover();
            return DROPEFFECT_NONE;
        }
        let effect = choose(allowed);
        let (hint, result) = match &self.offer {
            Some(Offer::Apps(_)) if effect != DROPEFFECT_NONE => (Event::Hover(pt), effect),
            // Let the UI reveal a running window without accepting a document.
            Some(Offer::Other) => (Event::FileHover(pt), DROPEFFECT_NONE),
            _ => {
                self.clear_hover();
                return DROPEFFECT_NONE;
            }
        };
        self.over = Some(pt);
        self.events.push(hint);
        result
    }

    fn commit(&mut self, pt: POINT, allowed: DROPEFFECT, data: Option<Offer>) -> DROPEFFECT {
        let entered = self.offer.take();
        self.coalesce();
        let effect = choose(allowed);
        if effect != DROPEFFECT_NONE
            && Self::inside(self.area, pt)
            && self.events.len() < MAX_EVENTS
            && data == entered
            && let Some(Offer::Apps(items)) = data
        {
            self.over = None;
            self.events.push(Event::Drop(pt, items));
            return effect;
        }
        self.clear_hover();
        DROPEFFECT_NONE
    }
}

#[implement(IDropTarget)]
struct Receiver {
    inbox: Inbox,
}

impl Receiver {
    fn feedback(
        &self,
        pt: &POINTL,
        output: *mut DROPEFFECT,
        update: impl FnOnce(&mut State, POINT, DROPEFFECT) -> DROPEFFECT,
    ) -> Result<()> {
        // This is the OLE in/out parameter, not a pointer in the drag payload.
        let effect = unsafe { output.as_mut() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        *effect = update(&mut self.inbox.lock(), POINT { x: pt.x, y: pt.y }, *effect);
        Ok(())
    }
}

impl IDropTarget_Impl for Receiver_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Shell calls may dispatch messages. Never hold the inbox lock across them.
        let offer = data.as_ref().map(read_offer);
        self.feedback(pt, effect, |state, p, mask| {
            state.leave();
            state.offer = offer;
            state.motion(p, mask)
        })
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.feedback(pt, effect, State::motion)
    }

    fn DragLeave(&self) -> Result<()> {
        self.inbox.lock().leave();
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Reject substitutions and expired offers. DragOver never contacts the source.
        let offer = data.as_ref().map(read_offer);
        self.feedback(pt, effect, |state, p, mask| state.commit(p, mask, offer))
    }
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    let name = unsafe { item.GetDisplayName(kind) }.ok()?;
    if name.is_null() {
        return None;
    }
    let text = unsafe { name.as_wide() };
    let value = if text.len() <= 32767 {
        String::from_utf16(text).ok()
    } else {
        None
    };
    unsafe { CoTaskMemFree(Some(name.0.cast())) };
    value
}

fn valid_components(value: &str) -> bool {
    !value.contains(['/', ':', '"', '<', '>', '|', '?', '*'])
        && !value.chars().any(char::is_control)
        && value
            .split('\\')
            .all(|c| !c.is_empty() && !c.ends_with(['.', ' ']))
}

fn local_app(path: &str) -> bool {
    path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && path.as_bytes().get(1..3) == Some(b":\\")
        && valid_components(&path[3..])
        && std::path::Path::new(path).extension().is_some_and(|ext| {
            ["exe", "lnk", "url"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        })
}

fn apps_folder(value: &str) -> bool {
    // Virtual folder parsing name, shell namespace CLSID, known folder ID.
    let folder = value.trim_end_matches('\\');
    [
        "shell:AppsFolder",
        "::{4234d49b-0245-4df3-b780-3893943456e1}",
        "::{1e87508d-89c2-42f0-8a7e-645a0f50ca58}",
    ]
    .iter()
    .any(|id| folder.eq_ignore_ascii_case(id))
}

fn virtual_app(folder: &str, name: &str) -> Option<String> {
    // These are catalog lookup keys only. The caller must match an installed app.
    (apps_folder(folder) && valid_components(name)).then(|| format!("shell:AppsFolder\\{name}"))
}

fn app_name(item: &IShellItem) -> Option<String> {
    if let Some(path) = display_name(item, SIGDN_FILESYSPATH) {
        return local_app(&path).then_some(path);
    }
    if let Some(path) = display_name(item, SIGDN_DESKTOPABSOLUTEPARSING)
        && let Some((folder, id)) = path.split_once('\\')
        && let Some(app) = virtual_app(folder, id)
    {
        return Some(app);
    }
    // Some virtual items expose only their ID relative to the parent folder.
    let parent = unsafe { item.GetParent() }.ok()?;
    let folder = display_name(&parent, SIGDN_DESKTOPABSOLUTEPARSING)?;
    let id = display_name(item, SIGDN_PARENTRELATIVEPARSING)?;
    virtual_app(&folder, &id)
}

fn read_offer(data: &IDataObject) -> Offer {
    // Let Shell interpret both filesystem and virtual shell selections. Do not
    // unpack foreign data structures, resolve links or transfer file contents.
    fn selection(data: &IDataObject) -> Option<Vec<String>> {
        let array: IShellItemArray = unsafe { SHCreateShellItemArrayFromDataObject(data) }.ok()?;
        let count = unsafe { array.GetCount() }.ok()?;
        if !(1..=MAX_ITEMS).contains(&count) {
            return None;
        }
        let mut budget = MAX_BYTES;
        let mut items = Vec::with_capacity(count as usize);
        for index in 0..count {
            let item = unsafe { array.GetItemAt(index) }.ok()?;
            let name = app_name(&item)?;
            budget = budget.checked_sub(name.len())?;
            items.push(name);
        }
        Some(items)
    }
    // The effect applies to the whole selection. Reject mixed drops as a unit.
    selection(data).map_or(Offer::Other, Offer::Apps)
}

#[cfg(test)]
mod tests;
