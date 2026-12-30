//! Wait for the next wave frame or UI input, whichever comes first.
//! No periodic tick, secondary thread or system timer-resolution change.
use crate::wave::PERIOD;
use std::cell::OnceCell;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
    System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, SYNCHRONIZATION_SYNCHRONIZE,
        SetWaitableTimer, TIMER_MODIFY_STATE,
    },
    UI::WindowsAndMessaging::{MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT},
};
use windows::core::PCWSTR;

#[derive(Default)]
pub(crate) struct Pace {
    timer: OnceCell<Option<Timer>>,
    frame: Option<(Instant, Instant)>,
}

impl Pace {
    pub fn wait(&mut self, requested: Instant) {
        let target = self.deadline(requested);
        if let Some(timer) = self.timer.get_or_init(Timer::open)
            && timer.wait(target)
        {
            return;
        }
        // Older Windows builds may reject high-resolution timers. Keep the
        // normal input-aware wait and avoid retrying creation on every frame.
        let ms = remaining(target, Instant::now())
            .as_nanos()
            .div_ceil(1_000_000) as u32;
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }

    fn deadline(&mut self, requested: Instant) -> Instant {
        let mut target = requested;
        if let Some((previous, scheduled)) = self.frame {
            if requested == previous {
                // A message woke us up before a new frame was sampled.
                return scheduled;
            }
            // Absorb small wakeup delays instead of accumulating them over
            // the song. Stay above the wave's 15 ms duplicate-sample guard.
            // A long render, a pause or a transition starts a fresh cadence.
            let ideal = scheduled + PERIOD;
            if requested >= ideal && requested - ideal <= Duration::from_millis(1) {
                target = ideal;
            }
        }
        self.frame = Some((requested, target));
        target
    }
}

fn remaining(target: Instant, now: Instant) -> Duration {
    // When rendering overruns, yield briefly instead of polling an expired deadline.
    target
        .saturating_duration_since(now)
        .clamp(Duration::from_micros(250), PERIOD)
}

// The generated signature is gated on SECURITY_ATTRIBUTES. The private
// unnamed timer always uses default attributes, as do the other UI helpers.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateWaitableTimerExW(
        attributes: *const core::ffi::c_void,
        name: PCWSTR,
        flags: u32,
        access: u32,
    ) -> HANDLE;
}
struct Timer(HANDLE);

impl Timer {
    fn open() -> Option<Self> {
        let handle = unsafe {
            CreateWaitableTimerExW(
                core::ptr::null(),
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                (SYNCHRONIZATION_SYNCHRONIZE | TIMER_MODIFY_STATE).0,
            )
        };
        (!handle.is_invalid()).then(|| Self(handle))
    }

    fn wait(&self, target: Instant) -> bool {
        // Negative due times are relative, in 100 ns units. Use time left
        // after both monitors finish rendering, not another full frame.
        let due = -(remaining(target, Instant::now()).as_nanos().div_ceil(100) as i64);
        unsafe {
            if SetWaitableTimer(self.0, &due, 0, None, None, false).is_err() {
                return false;
            }
            let wake =
                MsgWaitForMultipleObjectsEx(Some(&[self.0]), 40, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if wake != WAIT_OBJECT_0 {
                // Input can stop the wave or start a DWM transition. Nothing
                // should remain armed in either case.
                let _ = CancelWaitableTimer(self.0);
            }
            wake != WAIT_FAILED
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_wakes_and_small_delays_do_not_shift_the_frame_grid() {
        let mut pace = Pace::default();
        let start = Instant::now();
        let mut requested = start + PERIOD;
        for i in 1..=600 {
            let expected = start + PERIOD * i;
            assert_eq!(pace.deadline(requested), expected);
            assert_eq!(pace.deadline(requested), expected);
            requested = expected + PERIOD + Duration::from_micros(750);
        }
        assert!(pace.timer.get().is_none());
    }

    #[test]
    fn slow_frames_rebase_and_overdue_waits_never_spin() {
        let mut pace = Pace::default();
        let start = Instant::now();
        let next = pace.deadline(start + PERIOD);
        assert_eq!(
            remaining(next, start + Duration::from_millis(5)),
            PERIOD - Duration::from_millis(5)
        );
        let late = next + Duration::from_millis(90);
        assert!(remaining(next, late) > Duration::ZERO);
        assert_eq!(pace.deadline(late + PERIOD), late + PERIOD);
        let early = late + PERIOD + Duration::from_millis(15);
        assert_eq!(pace.deadline(early), early);
    }
}
