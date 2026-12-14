//! Observe native left-button sequences without intercepting or synthesizing input.
use crate::interaction_trace::{self as trace, Source, Token};
use crate::{
    accessibility::{Cf, Owned},
    native::Obj,
};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSPoint, NSRect};
use std::{cell::Cell, ffi::c_void, ptr, rc::Rc};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventGetLocation(event: *const std::ffi::c_void) -> NSPoint;
    fn CGEventGetIntegerValueField(event: *const std::ffi::c_void, field: u32) -> i64;
    fn CGEventGetTimestamp(event: Cf) -> u64;
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        mask: u64,
        callback: extern "C" fn(Cf, u32, Cf, *mut c_void) -> Cf,
        data: *mut c_void,
    ) -> Cf;
    fn CGEventTapEnable(port: Cf, enabled: bool);
    fn CGEventTapIsEnabled(port: Cf) -> bool;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

pub(super) fn primary_button_down() -> bool {
    const COMBINED_SESSION_STATE: i32 = 0;
    const LEFT_MOUSE_BUTTON: u32 = 0;
    // Independent of delivery to the AppKit monitor.
    unsafe { CGEventSourceButtonState(COMBINED_SESSION_STATE, LEFT_MOUSE_BUTTON) }
}

/// Preserve the recipient recorded when the native event was generated, even
/// when AppKit delivers its global-monitor copy after the window has moved.
#[derive(Clone, Copy)]
pub(crate) struct Grab {
    pub pid: i32,
    pub id: u32,
    pub frame: NSRect,
}
impl Grab {
    /// # Safety
    /// `event` must be a live CGEvent, or null when no native payload is available.
    pub unsafe fn from_event(event: *const std::ffi::c_void, point: NSPoint) -> Option<Self> {
        if !event.is_null() {
            // Public CGEvent fields: recipient under pointer (92), geometric
            // window under pointer (91), and target Unix process ID (40).
            let recipient = unsafe { CGEventGetIntegerValueField(event, 92) };
            let id = if recipient > 0 {
                recipient
            } else {
                unsafe { CGEventGetIntegerValueField(event, 91) }
            };
            if let Ok(id) = u32::try_from(id)
                && id != 0
            {
                let pid = i32::try_from(unsafe { CGEventGetIntegerValueField(event, 40) })
                    .ok()
                    .filter(|pid| *pid > 0)
                    .or_else(|| crate::window_server::owner_pid(id))?;
                // A vanished recipient must not become a different window
                // merely because that window now occupies the old point.
                let frame = crate::window_server::bounds(id)?;
                return Some(Self { pid, id, frame });
            }
        }
        // Without recipient metadata, take identity and frame from the same
        // compositor row. A second bounds read could describe a later move.
        let (pid, id, frame) = crate::window_server::pointer_hits(point, None)?.next()?;
        Some(Self { pid, id, frame })
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopGetMain() -> Cf;
    fn CFMachPortCreateRunLoopSource(allocator: Cf, port: Cf, order: isize) -> Cf;
    fn CFRunLoopAddSource(run: Cf, source: Cf, mode: Cf);
    fn CFRunLoopRemoveSource(run: Cf, source: Cf, mode: Cf);
    fn CFMachPortInvalidate(port: Cf);
    static kCFRunLoopCommonModes: Cf;
}

const DOWN: u32 = 1;
const UP: u32 = 2;
const DRAG: u32 = 6;
const MASK: u64 = (1 << DOWN) | (1 << UP) | (1 << DRAG);

pub(crate) enum Input {
    Boundary(bool, NSPoint, Option<Grab>, Token),
    Motion(NSPoint, Token),
    Cancel,
}

struct Listener {
    handler: Box<dyn Fn(Input)>,
    pressed: Cell<bool>,
    port: Cell<Cf>,
}
impl Listener {
    // Both sources run on the main loop. Never borrow App, query AX or move
    // windows here. Keep the original native recipient before deferred delivery.
    fn receive(&self, kind: u32, event: Cf) {
        if kind == u32::MAX - 1 || kind == u32::MAX {
            if self.pressed.replace(false) {
                (self.handler)(Input::Cancel)
            }
            if kind == u32::MAX - 1 && !self.port.get().is_null() {
                unsafe { CGEventTapEnable(self.port.get(), true) }
            }
            return;
        }
        if event.is_null() || !matches!(kind, DOWN | UP | DRAG) {
            return;
        }
        unsafe {
            if kind == DOWN {
                // Local UI (including tab pans) owns its entire sequence.
                if CGEventGetIntegerValueField(event, 40) == i64::from(std::process::id()) {
                    if self.pressed.replace(false) {
                        (self.handler)(Input::Cancel)
                    }
                    return;
                }
                self.pressed.set(true);
            } else if !self.pressed.get() {
                return;
            }
            let point = CGEventGetLocation(event);
            let time = Some(CGEventGetTimestamp(event) as f64 / 1e9);
            if kind == DRAG {
                (self.handler)(Input::Motion(point, trace::begin(Source::Motion, time)));
            } else {
                let down = kind == DOWN;
                let token = trace::begin(if down { Source::Press } else { Source::Release }, time);
                if !down {
                    self.pressed.set(false)
                }
                let grab = down.then(|| Grab::from_event(event, point)).flatten();
                (self.handler)(Input::Boundary(down, point, grab, token));
            }
        }
    }
}

extern "C" fn observe(_: Cf, kind: u32, event: Cf, data: *mut c_void) -> Cf {
    // The port and its context are owned together and invalidated on this
    // same loop. Hold the listener through any nested AppKit delivery.
    unsafe {
        let raw = data.cast::<Listener>();
        Rc::increment_strong_count(raw);
        let listener = Rc::from_raw(raw);
        listener.receive(kind, event);
    }
    event
}

struct PassiveTap {
    port: Owned,
    source: Owned,
    listener: Rc<Listener>,
}
impl PassiveTap {
    fn new(listener: &Rc<Listener>) -> Option<Self> {
        const ANNOTATED_SESSION: u32 = 2;
        const TAIL: u32 = 1;
        const LISTEN_ONLY: u32 = 1;
        unsafe {
            let port = Owned::new(CGEventTapCreate(
                ANNOTATED_SESSION,
                TAIL,
                LISTEN_ONLY,
                MASK,
                observe,
                Rc::as_ptr(listener).cast_mut().cast(),
            ))?;
            let Some(source) = Owned::new(CFMachPortCreateRunLoopSource(ptr::null(), port.0, 0))
            else {
                CFMachPortInvalidate(port.0);
                return None;
            };
            let tap = Self {
                port,
                source,
                listener: listener.clone(),
            };
            listener.port.set(tap.port.0);
            CFRunLoopAddSource(CFRunLoopGetMain(), tap.source.0, kCFRunLoopCommonModes);
            CGEventTapEnable(tap.port.0, true);
            CGEventTapIsEnabled(tap.port.0).then_some(tap)
        }
    }
}
impl Drop for PassiveTap {
    fn drop(&mut self) {
        self.listener.port.set(ptr::null());
        unsafe {
            CGEventTapEnable(self.port.0, false);
            CFRunLoopRemoveSource(CFRunLoopGetMain(), self.source.0, kCFRunLoopCommonModes);
            CFMachPortInvalidate(self.port.0);
        }
    }
}

/// One ordered stream, including motion from the very first drag sample.
/// No mouseMoved, keyboard, scrolling or additional thread. The two backends
/// are mutually exclusive so one release can never commit twice.
pub(crate) struct Stream {
    tap: Option<PassiveTap>,
    _fallback: Option<Monitor>,
}
impl Stream {
    pub(crate) fn new(handler: impl Fn(Input) + 'static) -> Option<Self> {
        let listener = Rc::new(Listener {
            handler: Box::new(handler),
            pressed: Cell::new(false),
            port: Cell::new(ptr::null()),
        });
        if let Some(tap) = PassiveTap::new(&listener) {
            return Some(Self {
                tap: Some(tap),
                _fallback: None,
            });
        }
        let block = block2::RcBlock::new(move |event: Obj| unsafe {
            let kind: usize = msg_send![event, type];
            listener.receive(kind as u32, msg_send![event, CGEvent]);
        });
        let token: Obj = unsafe {
            msg_send![class!(NSEvent),addGlobalMonitorForEventsMatchingMask:MASK as usize,handler:&*block]
        };
        Some(Self {
            tap: None,
            _fallback: Some(Monitor(unsafe { Retained::retain(token) }?)),
        })
    }
    pub(crate) fn label(&self) -> &'static str {
        match &self.tap {
            None => "AppKit",
            Some(tap) if unsafe { CGEventTapIsEnabled(tap.port.0) } => "Quartz",
            Some(_) => "Quartz disabled",
        }
    }
}

pub struct Monitor(Retained<AnyObject>);
impl Monitor {
    /// Installed only while hover focus is parked. AppKit delivers these on the
    /// main thread. Do not inspect, retain, consume or synthesize the event.
    pub fn hover_wake(handler: impl Fn() + 'static) -> Option<[Self; 2]> {
        let mask = (1usize << 5) | (1 << 2) | (1 << 4) | (1 << 26); // move / button up
        let handler = std::rc::Rc::new(handler);
        let on_global = handler.clone();
        let global = block2::RcBlock::new(move |_: Obj| on_global());
        let local = block2::RcBlock::new(move |event: Obj| {
            handler();
            event
        });
        unsafe {
            let token: Obj = msg_send![class!(NSEvent),addGlobalMonitorForEventsMatchingMask:mask,handler:&*global];
            let global = Self(Retained::retain(token)?);
            let token: Obj = msg_send![class!(NSEvent),addLocalMonitorForEventsMatchingMask:mask,handler:&*local];
            Some([global, Self(Retained::retain(token)?)])
        }
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![class!(NSEvent), removeMonitor:&*self.0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateMouseEvent(source: Cf, kind: u32, point: NSPoint, button: u32) -> Cf;
        fn CGEventSetIntegerValueField(event: Cf, field: u32, value: i64);
    }
    #[test]
    fn passive_delivery_preserves_native_event_and_ignores_local_ui_and_unmatched_edges() {
        assert_eq!(MASK, 0x46);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        let listener = Rc::new(Listener {
            handler: Box::new(move |event| {
                log.borrow_mut().push(match event {
                    Input::Boundary(down, p, _, _) => (if down { DOWN } else { UP }, p.x as i32),
                    Input::Motion(p, _) => (DRAG, p.x as i32),
                    Input::Cancel => (0, 0),
                })
            }),
            pressed: Cell::new(false),
            port: Cell::new(ptr::null()),
        });
        let send = |kind: u32, pid: i32, x: i32| unsafe {
            let cg = Owned::new(CGEventCreateMouseEvent(
                ptr::null(),
                DOWN,
                NSPoint::new(x as f64, 80.),
                0,
            ))
            .unwrap();
            CGEventSetIntegerValueField(cg.0, 40, i64::from(pid));
            CGEventSetIntegerValueField(cg.0, 92, i64::from(u32::MAX));
            assert_eq!(
                observe(
                    ptr::null(),
                    kind,
                    cg.0,
                    Rc::as_ptr(&listener).cast_mut().cast()
                ),
                cg.0
            );
        };
        let local = std::process::id() as i32;
        for kind in [DRAG, UP, DOWN, DRAG, UP] {
            send(kind, local, 0)
        }
        assert!(seen.borrow().is_empty());
        for (kind, x) in [
            (DOWN, 1),
            (DRAG, 2),
            (UP, 3),
            (UP, 4),
            (DOWN, 5),
            (u32::MAX - 1, 6),
            (UP, 7),
            (DRAG, 8),
        ] {
            send(kind, local + 1, x)
        }
        assert_eq!(
            *seen.borrow(),
            [(DOWN, 1), (DRAG, 2), (UP, 3), (DOWN, 5), (0, 0)]
        );
        assert_eq!(Rc::strong_count(&listener), 1);
    }
}
