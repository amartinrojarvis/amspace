//! Single-use visual cover for foreground keyboard transfers. No callbacks
//! into Rust: the existing transfer timer consumes the one-shot capture.
use std::{
    ffi::c_void,
    ptr::NonNull,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn CGEventSourceCounterForEventType(state: i32, event: u32) -> u32;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn am_veil_begin(display: u32, pid: i32, window: u32) -> *mut c_void;
    fn am_veil_status(handle: *mut c_void) -> i32;
    fn am_veil_show_cursor(handle: *mut c_void);
    fn am_veil_hide_cursor(handle: *mut c_void);
    fn am_veil_pin(handle: *mut c_void) -> bool;
    fn am_veil_show(handle: *mut c_void) -> bool;
    fn am_veil_opaque(handle: *mut c_void) -> bool;
    fn am_veil_finish(handle: *mut c_void, success: bool);
}

pub(crate) const KEY: &str = "shortcuts.smooth";
pub(crate) fn allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}
pub(crate) fn request() -> bool {
    allowed() || unsafe { CGRequestScreenCaptureAccess() }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Capture {
    Waiting,
    Ready,
    Unavailable,
}
fn decide(status: i32, elapsed: Duration) -> Capture {
    if elapsed >= Duration::from_millis(500) {
        return Capture::Unavailable;
    }
    match status {
        0 => Capture::Waiting,
        1 => Capture::Ready,
        _ => Capture::Unavailable,
    }
}

// Read aggregate event counts only during a transfer. Never capture the
// user's keys or install a second event tap. Quartz may report both legs after the return begins.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Activity {
    keys: u32,
    scrolls: u32,
    clicks: [u32; 3],
}
impl Activity {
    pub(super) fn current() -> Self {
        unsafe {
            Self {
                keys: CGEventSourceCounterForEventType(0, 10),
                scrolls: CGEventSourceCounterForEventType(0, 22),
                clicks: [1, 3, 25].map(|kind| CGEventSourceCounterForEventType(0, kind)),
            }
        }
    }
    fn interrupted(self, next: Self, pending: u32) -> bool {
        self.scrolls != next.scrolls || next.keys.wrapping_sub(self.keys) > pending
    }
    pub(super) fn intervened(&mut self, pending: &mut u32) -> bool {
        self.intervened_at(Self::current(), pending)
    }
    fn intervened_at(&mut self, now: Self, pending: &mut u32) -> bool {
        self.clicks != now.clicks || self.observe(now, pending)
    }
    fn observe(&mut self, next: Self, pending: &mut u32) -> bool {
        let interrupted = self.interrupted(next, *pending);
        // Delivery can lag several ticks. Spend the allowance on arrival,
        // never merely because a timer fired.
        *pending = pending.saturating_sub(next.keys.wrapping_sub(self.keys));
        *self = next;
        interrupted
    }
}

pub(super) struct Veil {
    activity: Activity,
    pending: u32,
    started: Instant,
    handle: NonNull<c_void>,
    pub(super) confirmed: bool,
}
impl Veil {
    pub(super) fn begin(display: u32, pid: i32, window: u32) -> Option<Self> {
        let handle = NonNull::new(unsafe { am_veil_begin(display, pid, window) })?;
        Some(Self {
            handle,
            confirmed: false,
            activity: Activity::current(),
            pending: 0,
            started: Instant::now(),
        })
    }
    pub(super) fn posted_arrow(&mut self) {
        self.pending += 1;
    }
    pub(super) fn interrupted(&mut self) -> bool {
        self.activity
            .observe(Activity::current(), &mut self.pending)
    }
    pub(super) fn expired(&self) -> bool {
        self.started.elapsed() >= Duration::from_secs(5)
    }
    pub(super) fn capture(&self, elapsed: Duration) -> Capture {
        decide(unsafe { am_veil_status(self.handle.as_ptr()) }, elapsed)
    }
    pub(super) fn show_cursor(&self) {
        unsafe { am_veil_show_cursor(self.handle.as_ptr()) }
    }
    pub(super) fn hide_cursor(&self) {
        unsafe { am_veil_hide_cursor(self.handle.as_ptr()) }
    }
    pub(super) fn pin(&self) -> bool {
        unsafe { am_veil_pin(self.handle.as_ptr()) }
    }
    pub(super) fn opaque(&self) -> bool {
        unsafe { am_veil_opaque(self.handle.as_ptr()) }
    }
    pub(super) fn show(&self) -> bool {
        unsafe { am_veil_show(self.handle.as_ptr()) }
    }
}
impl Drop for Veil {
    fn drop(&mut self) {
        unsafe { am_veil_finish(self.handle.as_ptr(), self.confirmed) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_posted_arrow_is_expected_even_at_counter_wrap() {
        let initial = Activity {
            keys: u32::MAX,
            scrolls: 3,
            clicks: [0; 3],
        };
        let next = Activity { keys: 0, ..initial };
        assert!(!initial.interrupted(initial, 0));
        assert!(!initial.interrupted(next, 1));
        assert!(initial.interrupted(next, 0));
        assert!(initial.interrupted(Activity { keys: 1, ..next }, 1));
        assert!(initial.interrupted(Activity { scrolls: 4, ..next }, 1));
    }
    #[test]
    fn a_completed_click_between_ticks_always_interrupts_the_dock() {
        let start = Activity {
            keys: 12,
            scrolls: 0,
            clicks: [0, 0, 0],
        };
        for clicks in [[1, 0, 0], [0, 1, 0], [0, 0, 1]] {
            let mut last = start;
            let mut pending = 1;
            assert!(last.intervened_at(
                Activity {
                    clicks,
                    keys: 13,
                    ..start
                },
                &mut pending
            ));
        }
    }
    #[test]
    fn delayed_arrow_does_not_cancel_or_mask_subsequent_input() {
        let mut last = Activity {
            keys: 10,
            clicks: [0; 3],
            scrolls: 0,
        };
        let mut arrow = 1;
        for keys in [10, 10, 10, 11, 11] {
            assert!(!last.observe(
                Activity {
                    keys,
                    scrolls: 0,
                    clicks: [0; 3]
                },
                &mut arrow
            ));
        }
        assert_eq!(arrow, 0);
        assert!(last.observe(
            Activity {
                keys: 12,
                scrolls: 0,
                clicks: [0; 3]
            },
            &mut arrow
        ));
    }
    #[test]
    fn both_legs_can_be_reported_after_the_return_starts() {
        for samples in [[10, 11, 12], [10, 10, 12]] {
            let start = Activity {
                keys: 10,
                clicks: [0; 3],
                scrolls: 0,
            };
            let mut last = start;
            let mut pending = 1;
            assert!(!last.observe(start, &mut pending));
            pending += 1;
            for keys in samples {
                assert!(!last.intervened_at(Activity { keys, ..start }, &mut pending));
            }
            assert!(last.intervened_at(Activity { keys: 13, ..start }, &mut pending));
        }
    }
    #[test]
    fn only_a_timely_complete_capture_can_cover_the_screen() {
        let fresh = Duration::from_millis(499);
        assert_eq!(decide(0, fresh), Capture::Waiting);
        assert_eq!(decide(1, fresh), Capture::Ready);
        for status in [-1, 2] {
            assert_eq!(decide(status, fresh), Capture::Unavailable);
        }
        for status in [-1, 0, 1] {
            assert_eq!(
                decide(status, Duration::from_millis(500)),
                Capture::Unavailable
            );
        }
    }
}
