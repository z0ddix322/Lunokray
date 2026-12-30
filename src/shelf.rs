//! A temporary file shelf, shared by every display. The controller stores only
//! native paths. The optional popup and its OLE interfaces live on one STA.
mod files;
mod model;
mod payload;
mod transfer;
mod view;
mod window;

pub(crate) use files::shell_path;
pub(crate) use model::{MAX_ITEMS, MAX_UNITS};
use transfer::DropZone;

use crate::panel_color::MenuStyle;
use model::{Bucket, Notice};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub(crate) fn drop_paths(data: &windows::Win32::System::Com::IDataObject) -> Option<Vec<PathBuf>> {
    payload::read(data).ok()
}

pub(crate) fn supported_drop(paths: &[PathBuf]) -> bool {
    !paths.is_empty() && paths.iter().all(|p| model::path_units(p).is_some())
}

#[cfg(test)]
pub(crate) fn test_drag(paths: &[PathBuf]) -> windows::Win32::System::Com::IDataObject {
    payload::object(paths)
}

#[cfg(feature = "review")]
pub(crate) fn preview() -> windows::core::Result<(u32, u32, Vec<u8>)> {
    view::preview()
}

const WAKE: u32 = WM_APP + 41;

#[derive(Default, Clone)]
pub(crate) struct Shelf(Arc<Inner>);

#[derive(Default)]
struct Inner {
    state: Arc<Shared>,
    worker: Mutex<Option<Worker>>,
}

#[derive(Default)]
struct Shared {
    bucket: Mutex<Bucket>,
    style: Mutex<MenuStyle>,
    visible: AtomicBool,
    dragging: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct Worker {
    tx: Sender<Command>,
    hwnd: Arc<AtomicIsize>,
}

#[derive(Clone, Copy)]
enum Command {
    Show(RECT),
    Toggle(RECT),
    Hide,
    Refresh,
    Stop,
}

impl Worker {
    fn send(&self, command: Command) -> bool {
        if self.tx.send(command).is_err() {
            return false;
        }
        let id = self.hwnd.load(Ordering::Acquire);
        // Before window creation the queue is drained on startup.
        if id != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(id as _)), WAKE, WPARAM(0), LPARAM(0));
            }
        }
        true
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(worker) = lock(&self.worker).take() {
            worker.send(Command::Stop);
        }
    }
}

impl Shelf {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        lock(&self.0.state.bucket).paths.len()
    }

    pub fn is_visible(&self) -> bool {
        self.0.state.visible.load(Ordering::Acquire)
    }

    pub fn set_style(&self, style: MenuStyle) {
        {
            let mut current = lock(&self.0.state.style);
            if *current == style {
                return;
            }
            *current = style;
        }
        self.send(Command::Refresh);
    }

    /// The caller can update the dock badge immediately, even before the
    /// first show. A rejected selection never overwrites an earlier batch.
    pub fn add(&self, paths: Vec<PathBuf>) -> bool {
        self.receive(Ok(paths))
    }

    pub fn reject_capacity(&self) {
        self.receive(Err(Notice::Capacity));
    }

    pub fn reject_unsupported(&self) {
        self.receive(Err(Notice::Unsupported));
    }

    fn receive(&self, selection: Result<Vec<PathBuf>, Notice>) -> bool {
        let added = match selection {
            Ok(paths) => lock(&self.0.state.bucket).add(paths),
            Err(error) => {
                lock(&self.0.state.bucket).notice = Some(error);
                false
            }
        };
        self.send(Command::Refresh);
        added
    }

    /// Physical screen coordinates, including negative origins.
    pub fn show(&self, anchor: RECT) {
        self.send(Command::Show(anchor));
    }
    pub fn toggle(&self, anchor: RECT) {
        self.send(Command::Toggle(anchor));
    }
    pub fn hide(&self) {
        self.send(Command::Hide);
    }

    fn send(&self, command: Command) {
        let mut slot = lock(&self.0.worker);
        if slot.as_ref().is_some_and(|worker| worker.send(command)) {
            return;
        }
        if !matches!(command, Command::Show(_) | Command::Toggle(_)) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let addr = Arc::new(AtomicIsize::new(0));
        let worker = Worker {
            tx,
            hwnd: addr.clone(),
        };
        worker.send(command);
        let state = self.0.state.clone();
        let owner = Arc::downgrade(&self.0);
        if thread::Builder::new()
            .name("Lunokray shelf".into())
            .spawn(move || {
                let _ = window::run(&state, owner, rx, &addr);
                addr.store(0, Ordering::Release);
                state.visible.store(false, Ordering::Release);
            })
            .is_ok()
        {
            *slot = Some(worker);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sharing_is_synchronous_and_lazy() {
        fn check<T: Send + Sync>() {}
        check::<Shelf>();
        let shelf = Shelf::new();
        let other = shelf.clone();
        assert!(other.add(vec![r"E:\one".into(), r"E:\two".into()]));
        assert_eq!(shelf.len(), 2);
        shelf.hide();
        assert!(!other.is_visible());
        assert!(lock(&other.0.worker).is_none());
    }
}
