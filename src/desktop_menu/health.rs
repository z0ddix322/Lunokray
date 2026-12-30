//! Session counters for the desktop menu. No coordinates, item identities,
//! modifier keys or input history are written to the status document.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::POINT;

#[derive(Clone, Copy, Debug)]
pub(super) enum Fallback {
    Delivery,
    View,
    Location,
    HitTest,
    SelectionRead,
    ShellObject,
    Render,
    Stale,
    DisplayMenu,
}
impl Fallback {
    const ALL: [Self; 9] = [
        Self::Delivery,
        Self::View,
        Self::Location,
        Self::HitTest,
        Self::SelectionRead,
        Self::ShellObject,
        Self::Render,
        Self::Stale,
        Self::DisplayMenu,
    ];
}
#[derive(Default)]
pub(super) struct Health {
    reasons: [AtomicU32; Fallback::ALL.len()],
    pub responding: AtomicBool,
    pub recoveries: AtomicU32,
    pub desktop: AtomicU32,
    pub explorer: AtomicU32,
    pub file_menus: AtomicU32,
    pub drag_requests: AtomicU32,
    pub drag_sources: AtomicU32,
    pub drag_popups: AtomicU32,
    pub drag_shown: AtomicU32,
    pub translated: AtomicU32,
    pub modified: AtomicU32,
    pub busy: AtomicU32,
    pub claimed: AtomicU32,
    pub dismissed: AtomicU32,
    pub released: AtomicU32,
    pub shown: AtomicU32,
    pub fallbacks: AtomicU32,
}

impl Health {
    pub fn fallback(&self, reason: Fallback) {
        self.reasons[reason as usize].fetch_add(1, Relaxed);
        self.fallbacks.fetch_add(1, Relaxed);
    }
    pub fn counts(&self) -> serde_json::Value {
        let reasons: serde_json::Map<String, serde_json::Value> = Fallback::ALL
            .into_iter()
            .filter_map(|reason| {
                let count = self.reasons[reason as usize].load(Relaxed);
                (count > 0).then(|| (format!("{reason:?}"), count.into()))
            })
            .collect();
        serde_json::json!({
            "Responding": self.responding.load(Relaxed),
            "Recoveries": self.recoveries.load(Relaxed),
            "Desktop": self.desktop.load(Relaxed),
            "Explorer": self.explorer.load(Relaxed),
            "FileMenus": self.file_menus.load(Relaxed),
            "DragRequests": self.drag_requests.load(Relaxed),
            "DragSources": self.drag_sources.load(Relaxed),
            "DragPopups": self.drag_popups.load(Relaxed),
            "DragShown": self.drag_shown.load(Relaxed),
            "Translated": self.translated.load(Relaxed),
            "Modified": self.modified.load(Relaxed),
            "Busy": self.busy.load(Relaxed),
            "Claimed": self.claimed.load(Relaxed),
            "Dismissed": self.dismissed.load(Relaxed),
            "Released": self.released.load(Relaxed),
            "Shown": self.shown.load(Relaxed),
            "Fallbacks": self.fallbacks.load(Relaxed),
            "Reasons": reasons,
        })
    }
}

/// A valid hook handle can outlive event delivery. Compare one transient
/// cursor sample with the listener pulse. An idle mouse, one cursor warp,
/// a locked desktop, or an active gesture alone must never rearm the hook.
#[derive(Default)]
pub(super) struct Delivery {
    previous: Option<POINT>,
    missed: u8,
}

impl Delivery {
    pub fn lost(&mut self, now: Option<POINT>, delivered: bool, down: bool, pending: bool) -> bool {
        let changed = matches!((self.previous, now), (Some(a), Some(b)) if a != b);
        self.previous = now;
        if delivered || down || !changed {
            self.missed = 0;
        } else {
            self.missed += 1;
        }
        // A pressed button may have lost its release when delivery stopped.
        // Require twice as much evidence before discarding a stale pair.
        if self.missed < if pending { 6 } else { 3 } {
            return false;
        }
        self.missed = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(x: i32) -> Option<POINT> {
        Some(POINT { x, y: -8 })
    }

    #[test]
    fn only_repeated_lost_motion_rearms_a_listener() {
        let mut d = Delivery::default();
        for _ in 0..100 {
            assert!(!d.lost(sample(0), false, false, false));
        }
        for x in 1..10 {
            assert!(!d.lost(sample(x), false, false, false));
            assert!(!d.lost(sample(x), false, false, false));
        }
        for x in 1..25 {
            assert!(!d.lost(sample(x), x % 2 == 0, false, false));
        }
        assert!(!d.lost(sample(26), false, false, false));
        assert!(!d.lost(sample(27), false, false, false));
        assert!(d.lost(sample(28), false, false, false));
        assert!(!d.lost(sample(29), true, false, false));
        assert!(!d.lost(sample(30), false, false, false));
    }

    #[test]
    fn a_missing_release_does_not_prevent_recovery_after_delivery_stops() {
        let mut d = Delivery::default();
        for x in 0..10 {
            assert!(!d.lost(sample(x), false, true, true));
        }
        for x in 10..15 {
            assert!(!d.lost(sample(x), false, false, true));
        }
        assert!(d.lost(sample(15), false, false, true));
    }
    #[test]
    fn a_held_button_or_an_inaccessible_desktop_interrupts_the_check() {
        let mut d = Delivery::default();
        for x in 1..20 {
            assert!(!d.lost(sample(x), false, true, false));
        }
        assert!(!d.lost(sample(20), false, false, false));
        assert!(!d.lost(sample(21), false, false, false));
        assert!(!d.lost(None, false, false, false));
        for x in 0..3 {
            assert!(!d.lost(sample(x), false, false, false));
        }
    }
}
