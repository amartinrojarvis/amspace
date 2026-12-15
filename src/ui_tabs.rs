//! Tab actions retain their original control across nested AX/AppKit delivery.
use super::*;
use crate::interaction_trace::{self as trace, Source, Stage, Token};

const CAPACITY: usize = 8;
const MAX_AGE: Duration = Duration::from_millis(350);

#[derive(Clone, Copy)]
pub(super) enum Action {
    Select,
    Close,
    Drag {
        state: isize,
        location: NSPoint,
        independent: bool,
    },
}
struct Delivery {
    button: Retained<AnyObject>,
    action: Action,
    queued: Instant,
    token: Token,
}
struct Deliveries {
    entries: [Option<Delivery>; CAPACITY],
    head: usize,
    len: usize,
    cancel_drag: bool,
}
impl Deliveries {
    const fn new() -> Self {
        Self {
            entries: [const { None }; CAPACITY],
            head: 0,
            len: 0,
            cancel_drag: false,
        }
    }
    fn pop(&mut self) -> Option<Delivery> {
        if self.len == 0 {
            return None;
        }
        let delivery = self.entries[self.head].take();
        self.head = (self.head + 1) % CAPACITY;
        self.len -= 1;
        delivery
    }
    fn discard(&mut self) {
        for delivery in self.entries.iter().flatten() {
            trace::mark_for(delivery.token, Stage::Dropped);
        }
        *self = Self::new();
    }
    fn cancel(&mut self) {
        self.discard();
        self.cancel_drag = true;
    }
    fn push(&mut self, delivery: Delivery) {
        // Only supersede adjacent actions: never cross a close or a drag boundary.
        if self.len != 0 {
            let tail = (self.head + self.len - 1) % CAPACITY;
            if let Some(previous) = &mut self.entries[tail]
                && match (previous.action, delivery.action) {
                    (Action::Drag { state: 2, .. }, Action::Drag { state: 2, .. }) => {
                        Retained::as_ptr(&previous.button) == Retained::as_ptr(&delivery.button)
                    }
                    (Action::Select, Action::Select) => unsafe {
                        let strip: Obj = msg_send![&*delivery.button, window];
                        !strip.is_null() && strip == msg_send![&*previous.button, window]
                    },
                    _ => false,
                }
            {
                trace::mark_for(previous.token, Stage::Superseded);
                *previous = delivery;
                return;
            }
        }
        if self.len == CAPACITY {
            trace::mark_for(delivery.token, Stage::Dropped);
            if matches!(delivery.action, Action::Drag { .. }) {
                // Do not deliver an Ended after losing its matching boundary.
                self.cancel();
            }
            return;
        }
        self.entries[(self.head + self.len) % CAPACITY] = Some(delivery);
        self.len += 1;
    }
    fn completed_pan(&self) -> bool {
        self.len != 0
            && self
                .entries
                .iter()
                .flatten()
                .all(|d| matches!(d.action, Action::Drag { .. }))
            && self.entries[(self.head + self.len - 1) % CAPACITY]
                .as_ref()
                .is_some_and(|d| matches!(d.action, Action::Drag { state: 3..=5, .. }))
    }
    fn expire(&mut self) {
        while self.len != 0
            && self.entries[self.head]
                .as_ref()
                .is_some_and(|delivery| delivery.queued.elapsed() >= MAX_AGE)
        {
            let delivery = self.pop().unwrap();
            trace::mark_for(delivery.token, Stage::Dropped);
            if matches!(delivery.action, Action::Drag { .. }) {
                self.cancel();
                break;
            }
        }
    }
}
thread_local! {
    static PENDING: RefCell<Deliveries> = const { RefCell::new(Deliveries::new()) };
    static ARMED:Cell<bool>=const{Cell::new(false)};
    static LAST_FRAME:Cell<Option<Instant>>=const{Cell::new(None)};
    static VISUAL_WAIT:Cell<bool>=const{Cell::new(false)};
    static SCREEN:RefCell<Option<motion_delivery::Display>>=const{RefCell::new(None)};
}

pub(super) fn clear(target: Obj) {
    stop_visual(target);
    SCREEN.with_borrow_mut(|screen| *screen = None);
    LAST_FRAME.set(None);
    PENDING.with(|pending| pending.borrow_mut().discard());
    disarm(target);
}

fn disarm(target: Obj) {
    ARMED.set(false);
    PARKED_INPUT.set(PARKED_INPUT.get() & !PARKED_TAB);
    unsafe {
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:target, selector:sel!(tileTabClick:), object:ptr::null::<AnyObject>()];
    }
}

fn stop_visual(target: Obj) {
    if VISUAL_WAIT.replace(false) {
        unsafe {
            SCREEN.with_borrow(|screen| {
                if let Some(link) = screen.as_ref().and_then(|s| s.link()) {
                    let _: () = msg_send![link,setPaused:true];
                }
            });
            let _: () = msg_send![class!(NSObject),cancelPreviousPerformRequestsWithTarget:target,selector:sel!(tileTabFrame:),object:ptr::null::<AnyObject>()];
        }
    }
}
pub(super) extern "C-unwind" fn frame(target: Obj, _: Sel, sender: Obj) {
    if !VISUAL_WAIT.get() {
        return;
    }
    if !sender.is_null() {
        let matches = SCREEN.with_borrow(|s| {
            s.as_ref()
                .and_then(|s| s.link())
                .is_some_and(|link| std::ptr::eq(link, sender))
        });
        if !matches {
            return;
        }
        trace::count(trace::Counter::DisplayFrame);
    }
    stop_visual(target);
    ARMED.set(true);
    drain(target, sel!(tileTabClick:), ptr::null_mut());
}
fn arm_visual(target: Obj, button: Obj, location: NSPoint, last: Instant) {
    if ARMED.get() || VISUAL_WAIT.replace(true) {
        return;
    }
    unsafe {
        let window: Obj = msg_send![button, window];
        let linked = !window.is_null()
            && primary_height().is_some_and(|h| {
                let p: NSPoint = msg_send![window,convertPointToScreen:location];
                let point = NSPoint::new(p.x, h - p.y);
                SCREEN.with_borrow_mut(|s| {
                    if !s.as_ref().is_some_and(|s| s.contains(point)) {
                        *s =
                            motion_delivery::Display::for_point(point, target, sel!(tileTabFrame:));
                    }
                    s.as_ref().and_then(|s| s.link()).is_some_and(|link| {
                        let _: () = msg_send![link,setPaused:false];
                        true
                    })
                })
            });
        if !linked {
            schedule_app_callback(
                target,
                sel!(tileTabFrame:),
                (1. / 60. - last.elapsed().as_secs_f64()).max(0.),
            );
        }
    }
}
pub(super) fn cancel_drag(target: Obj) {
    PENDING.with(|pending| pending.borrow_mut().cancel());
    stop_visual(target);
    arm(target);
}

pub(super) fn enqueue(target: Obj, sender: Obj, action: Action) {
    enqueue_sample(target, sender, action, None)
}
fn arm(target: Obj) {
    if ARMED.replace(true) {
        return;
    }
    // A nested AX run loop need not execute a selector just to discover
    // that the UI is borrowed. Its owner already has a wake on return.
    if APP.with(|app| app.try_borrow().is_err()) {
        trace::count(trace::Counter::TabPark);
        PARKED_INPUT.set(PARKED_INPUT.get() | PARKED_TAB);
    } else {
        schedule_app_callback(target, sel!(tileTabClick:), 0.);
    }
}

pub(super) fn resume(target: Obj) {
    // A terminal pan has no more visual frames to wait for. Keep ARMED
    // through the bounded FIFO drain so nested input joins that same drain.
    // Clicks, closes and ongoing previews retain their deferred delivery.
    if PENDING.with_borrow(Deliveries::completed_pan) {
        drain(target, sel!(tileTabClick:), ptr::null_mut());
    } else {
        schedule_app_callback(target, sel!(tileTabClick:), 0.);
    }
}
pub(super) fn enqueue_sample(target: Obj, sender: Obj, action: Action, stamp: Option<f64>) {
    let Some(button) = (unsafe { Retained::retain(sender) }) else {
        return;
    };
    PENDING.with(|pending| {
        pending.borrow_mut().push(Delivery {
            button,
            action,
            queued: Instant::now(),
            token: trace::begin(
                if matches!(action, Action::Drag { .. }) {
                    Source::TabDrag
                } else {
                    Source::TabControl
                },
                stamp,
            ),
        });
    });
    if let Action::Drag {
        state: 2, location, ..
    } = action
        && let Some(last) = LAST_FRAME.get()
    {
        arm_visual(target, sender, location, last);
    } else {
        stop_visual(target);
        arm(target);
    }
}

pub(super) extern "C-unwind" fn drain(target: Obj, _: Sel, _: Obj) {
    for _ in 0..CAPACITY {
        let mut found_app = false;
        let delivered = try_with_app(|app| {
            found_app = true;
            let (cancel, delivery) = PENDING.with(|pending| {
                let mut pending = pending.borrow_mut();
                pending.expire();
                (std::mem::take(&mut pending.cancel_drag), pending.pop())
            });
            if cancel {
                app.tile_manager.cancel_tab_drag();
            }
            let Some(delivery) = delivery else {
                return;
            };
            let _trace = trace::enter(delivery.token);
            trace::mark(Stage::Delivered);
            unsafe {
                let panel: Obj = msg_send![&*delivery.button, window];
                if panel.is_null()
                    || !msg_send![panel, isVisible]
                    || !msg_send![panel, isOnActiveSpace]
                {
                    trace::mark(Stage::Rejected);
                    if matches!(delivery.action, Action::Drag { .. }) {
                        app.tile_manager.cancel_tab_drag();
                    }
                    return;
                }
            }
            match delivery.action {
                Action::Drag { state: 1 | 2, .. } => LAST_FRAME.set(Some(Instant::now())),
                _ => {
                    LAST_FRAME.set(None);
                    SCREEN.with_borrow_mut(|s| *s = None);
                }
            }
            apply_tab_action(
                app,
                Retained::as_ptr(&delivery.button) as Obj,
                delivery.action,
            );
        });
        if delivered && !found_app {
            clear(target);
            return;
        }
        if !delivered {
            trace::count(trace::Counter::TabPark);
            PARKED_INPUT.set(PARKED_INPUT.get() | PARKED_TAB);
            return;
        }
        if pending_count() == 0 {
            disarm(target);
            return;
        }
    }
    if pending_count() == 0 {
        disarm(target);
    } else {
        schedule_app_callback(target, sel!(tileTabClick:), 0.01);
    }
}

pub(super) fn pending_count() -> usize {
    PENDING.with(|pending| {
        let pending = pending.borrow();
        pending.len + usize::from(pending.cancel_drag)
    })
}

/// Exercise the actual AppKit fallback selector with an unattached button.
pub(super) fn check_visual_fallback(target: Obj, button: Obj) -> Result<(), String> {
    LAST_FRAME.set(Some(Instant::now()));
    enqueue(
        target,
        button,
        Action::Drag {
            state: 2,
            location: NSPoint::ZERO,
            independent: false,
        },
    );
    let waiting = VISUAL_WAIT.get() && pending_count() == 1;
    super::diagnostics::pump(0.08);
    if !waiting || VISUAL_WAIT.get() || pending_count() != 0 {
        return Err("El selector sin display link no entregó el cuadro pendiente.".into());
    }
    println!("PASS: selector de pestañas sin display link entregado por AppKit.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pan(button: &Retained<AnyObject>, state: isize, x: f64, independent: bool) -> Delivery {
        Delivery {
            button: button.clone(),
            action: Action::Drag {
                state,
                location: NSPoint::new(x, 20.),
                independent,
            },
            queued: Instant::now(),
            token: Token::EMPTY,
        }
    }

    #[test]
    fn only_a_terminal_pan_can_resume_inline_even_across_queue_wrap() {
        let button: Retained<AnyObject> = unsafe { msg_send![class!(NSObject), new] };
        for terminal in 3..=5 {
            let mut queue = Deliveries::new();
            for _ in 1..CAPACITY {
                queue.push(pan(&button, 2, 0., false));
                queue.pop();
            }
            assert!(!queue.completed_pan());
            queue.push(pan(&button, 1, 0., false));
            queue.push(pan(&button, 2, 8., false));
            assert!(!queue.completed_pan());
            queue.push(pan(&button, terminal, 12., true));
            assert!(queue.completed_pan());
            queue.push(Delivery {
                action: Action::Close,
                ..pan(&button, 1, 0., false)
            });
            queue.push(pan(&button, terminal, 16., false));
            assert!(!queue.completed_pan());
            queue.cancel();
            assert!(!queue.completed_pan());
        }
    }

    #[test]
    fn motion_burst_preserves_press_release_and_latest_modifiers() {
        let button: Retained<AnyObject> = unsafe { msg_send![class!(NSObject), new] };
        let mut pending = Deliveries::new();
        pending.push(pan(&button, 1, 10., false));
        for x in 0..10_000 {
            pending.push(pan(&button, 2, x as f64, x % 2 == 1));
        }
        pending.push(pan(&button, 3, 12_000., false));
        for (phase, x, independent) in [(1, 10., false), (2, 9_999., true), (3, 12_000., false)] {
            let event = pending.pop().unwrap();
            assert!(Retained::as_ptr(&event.button) == Retained::as_ptr(&button));
            assert!(
                matches!(event.action, Action::Drag { state, location, independent: actual } if state == phase && location.x == x && actual == independent)
            );
        }
        assert!(pending.pop().is_none());
        assert!(!pending.cancel_drag);
    }

    #[test]
    fn an_expired_pan_discards_its_release_and_requests_cancellation() {
        let button: Retained<AnyObject> = unsafe { msg_send![class!(NSObject), new] };
        let mut pending = Deliveries::new();
        let mut began = pan(&button, 1, 10., false);
        began.queued -= MAX_AGE;
        pending.push(began);
        pending.push(pan(&button, 2, 50., true));
        pending.push(pan(&button, 3, 80., false));
        pending.expire();
        assert!(pending.cancel_drag);
        assert!(pending.pop().is_none());
    }

    #[test]
    fn overflow_cancels_instead_of_delivering_an_unmatched_release() {
        let button: Retained<AnyObject> = unsafe { msg_send![class!(NSObject), new] };
        let mut pending = Deliveries::new();
        for _ in 0..CAPACITY {
            pending.push(pan(&button, 1, 10., false));
        }
        pending.push(pan(&button, 3, 80., false));
        assert!(pending.cancel_drag);
        assert!(pending.pop().is_none());
        pending.push(pan(&button, 1, 100., false));
        assert!(matches!(
            pending.pop().unwrap().action,
            Action::Drag { state: 1, .. }
        ));
    }
}
