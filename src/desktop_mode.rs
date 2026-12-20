//! Presentation state from WindowManager metadata, with legacy Dock signals.
use std::{
    cell::Cell,
    collections::HashSet,
    ffi::c_void,
    sync::atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    #[default]
    Normal = 0,
    Overview = 1,
    Desktop = 2,
    Authentication = 3,
}
pub const NOTIFICATIONS: &[(&str, Mode)] = &[
    ("AXExposeShowAllWindows", Mode::Overview),
    ("AXExposeShowFrontWindows", Mode::Overview),
    ("AXExposeShowDesktop", Mode::Desktop),
    ("AXExposeExit", Mode::Normal),
];
pub const DISTRIBUTED_NOTIFICATIONS: &[(&str, Mode)] = &[
    ("com.apple.showdesktop.start", Mode::Desktop),
    ("com.apple.showdesktop.stop", Mode::Normal),
    ("com.apple.expose.start", Mode::Overview),
    ("com.apple.expose.stop", Mode::Normal),
    ("com.apple.expose.front.start", Mode::Overview),
    ("com.apple.expose.front.stop", Mode::Normal),
    ("com.apple.MissionControl.start", Mode::Overview),
    ("com.apple.MissionControl.stop", Mode::Normal),
];
pub fn distributed_mode(name: &str) -> Option<Mode> {
    DISTRIBUTED_NOTIFICATIONS
        .iter()
        .find_map(|(event, mode)| (*event == name).then_some(*mode))
}
static MODE: AtomicU8 = AtomicU8::new(0);
static SIGNAL_MODE: AtomicU8 = AtomicU8::new(0);
static COMPOSITOR_MODE: AtomicU8 = AtomicU8::new(0);
type DesktopInventory = HashSet<(i32, u32)>;
thread_local! {
    // The presentation producers and manager run on the main thread. Keep the
    // entry inventory even when a nested AppKit loop has already seen the exit.
    static DESKTOP_ENTRY: Cell<Option<Option<DesktopInventory>>> = const { Cell::new(None) };
}

pub(crate) fn take_desktop_entry() -> Option<Option<DesktopInventory>> {
    DESKTOP_ENTRY.take()
}
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void),
    );
    fn dispatch_after_f(
        when: u64,
        queue: *const c_void,
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void),
    );
    fn dispatch_time(when: u64, delta: i64) -> u64;
}
pub fn active() -> bool {
    MODE.load(Ordering::Acquire) != 0
}
pub fn current() -> Mode {
    decoded(MODE.load(Ordering::Acquire))
}
pub fn update(mode: Mode) {
    SIGNAL_MODE.store(mode as u8, Ordering::Release);
    publish(merged(current_signal(), current_compositor()));
}
fn decoded(value: u8) -> Mode {
    match value {
        1 => Mode::Overview,
        2 => Mode::Desktop,
        3 => Mode::Authentication,
        _ => Mode::Normal,
    }
}
fn current_signal() -> Mode {
    decoded(SIGNAL_MODE.load(Ordering::Acquire))
}
fn current_compositor() -> Mode {
    decoded(COMPOSITOR_MODE.load(Ordering::Acquire))
}
fn merged(signal: Mode, compositor: Mode) -> Mode {
    decoded((signal as u8).max(compositor as u8))
}
pub fn observe_compositor(mode: Mode) {
    let previous = COMPOSITOR_MODE.swap(mode as u8, Ordering::AcqRel);
    // Closing an independent authorization panel is not a Dock exit.
    if mode == Mode::Normal && matches!(decoded(previous), Mode::Desktop | Mode::Overview) {
        SIGNAL_MODE.store(0, Ordering::Release);
    }
    publish(merged(current_signal(), mode));
}
pub fn refresh() {
    if let Some(mode) = crate::window_server::presentation_mode() {
        observe_compositor(mode);
    }
}
fn publish(mode: Mode) {
    if MODE.swap(mode as u8, Ordering::AcqRel) == mode as u8 {
        return;
    }
    if mode == Mode::Desktop {
        DESKTOP_ENTRY.with(|pending| {
            let entry = pending.take();
            pending.set(entry.or_else(|| Some(crate::window_server::all_window_ids())));
        });
    }
    if std::env::var_os("AMSPACE_TRACE_DESKTOP").is_some() {
        eprintln!("desktop-mode: {mode:?}");
    }
    // Publish the gate before hopping to AppKit: a reentrant AX call cannot
    // resume placement/focus while the UI's RefCell is temporarily borrowed.
    unsafe {
        dispatch_async_f(
            std::ptr::addr_of!(_dispatch_main_q),
            mode as usize as *mut c_void,
            deliver,
        );
    }
}
extern "C" fn deliver(context: *mut c_void) {
    let mode = decoded(context as u8);
    // A deferred obsolete transition must not stop clocks after a newer resume.
    if mode != current() {
        return;
    }
    if !objc2::rc::autoreleasepool(|_| crate::ui::desktop_presentation_changed(mode)) {
        // AX can dispatch this callback with the UI already borrowed. Retain the
        // transition until that call returns; never poll after it is delivered.
        unsafe {
            dispatch_after_f(
                dispatch_time(0, 10_000_000),
                std::ptr::addr_of!(_dispatch_main_q),
                context,
                deliver,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authentication_cannot_be_cleared_by_a_dock_exit() {
        for signal in [Mode::Normal, Mode::Overview, Mode::Desktop] {
            assert_eq!(merged(signal, Mode::Authentication), Mode::Authentication);
            assert_eq!(merged(signal, Mode::Normal), signal);
        }
        for mode in [
            Mode::Normal,
            Mode::Overview,
            Mode::Desktop,
            Mode::Authentication,
        ] {
            assert_eq!(decoded(mode as u8), mode);
        }
    }
    #[test]
    fn showing_desktop_and_overview_have_distinct_enter_and_exit_signals() {
        assert_eq!(
            distributed_mode("com.apple.showdesktop.start"),
            Some(Mode::Desktop)
        );
        assert_eq!(
            distributed_mode("com.apple.showdesktop.stop"),
            Some(Mode::Normal)
        );
        assert_eq!(
            distributed_mode("com.apple.expose.start"),
            Some(Mode::Overview)
        );
        assert_eq!(
            distributed_mode("com.apple.expose.front.stop"),
            Some(Mode::Normal)
        );
        assert_eq!(distributed_mode("com.apple.unrelated.start"), None);
        let names: std::collections::HashSet<_> = DISTRIBUTED_NOTIFICATIONS
            .iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names.len(), DISTRIBUTED_NOTIFICATIONS.len());
    }
}
