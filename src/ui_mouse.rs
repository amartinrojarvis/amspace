//! Main-thread mouse boundaries survive nested AX/AppKit delivery, without motion polling.
use super::*;
use crate::interaction_trace::{self as trace, Stage, Token};

const CAPACITY: usize = 8;
const MAX_AGE: Duration = Duration::from_millis(350);

#[derive(Clone, Copy)]
struct Boundary {
    down: bool,
    point: NSPoint,
    grab: Option<crate::tile_mouse::Grab>,
    queued: Instant,
    token: Token,
}

#[derive(Default)]
struct Boundaries {
    entries: [Option<Boundary>; CAPACITY],
    head: usize,
    len: usize,
    cancel: bool,
    armed: bool,
    // At most one move after the newest boundary, including AX reentry
    // while drain is still resolving the recipient of a press.
    early: Option<(NSPoint, Token)>,
}
impl Boundaries {
    fn clear_motion(&mut self) {
        if let Some((_, token)) = self.early.take() {
            trace::mark_for(token, Stage::Superseded);
        }
    }
    fn park_motion(&mut self, point: NSPoint, token: Token) -> bool {
        if !self.armed {
            return false;
        }
        self.clear_motion();
        self.early = Some((point, token));
        true
    }
    fn discard(&mut self) {
        self.clear_motion();
        for event in self.entries.iter().flatten() {
            trace::mark_for(event.token, Stage::Dropped);
        }
        *self = Self {
            armed: self.armed,
            ..Self::default()
        };
    }
    fn push(&mut self, event: Boundary) {
        self.clear_motion();
        if self.len == CAPACITY {
            // Never keep a release whose matching press was lost to overflow.
            self.discard();
            self.cancel = true;
            if !event.down {
                trace::mark_for(event.token, Stage::Dropped);
                return;
            }
        }
        self.entries[(self.head + self.len) % CAPACITY] = Some(event);
        self.len += 1;
    }
    fn pop(&mut self, now: Instant) -> Option<Boundary> {
        if self.len == 0 {
            return None;
        }
        let event = self.entries[self.head].take().unwrap();
        self.head = (self.head + 1) % CAPACITY;
        self.len -= 1;
        if now.saturating_duration_since(event.queued) >= MAX_AGE {
            trace::mark_for(event.token, Stage::Dropped);
            self.discard();
            self.cancel = true;
            None
        } else {
            Some(event)
        }
    }
}
thread_local! {
    static PENDING: RefCell<Boundaries> = RefCell::new(Boundaries::default());
}

pub(super) fn clear(target: Obj) {
    PARKED_INPUT.set(PARKED_INPUT.get() & !PARKED_MOUSE);
    PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        pending.discard();
        pending.armed = false;
    });
    unsafe {
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:target, selector:sel!(tileMouseEvent:), object:ptr::null::<AnyObject>()];
    }
}

pub(super) fn receive(target: Obj, input: crate::tile_mouse::Input) {
    use crate::tile_mouse::Input;
    match input {
        Input::Boundary(down, point, grab, token) => enqueue(target, down, point, grab, token),
        Input::Motion(point, token) => {
            if !PENDING.with_borrow_mut(|q| q.park_motion(point, token)) {
                motion_delivery::dragged(target, point, token);
            }
        }
        Input::Cancel => {
            let wake = PENDING.with_borrow_mut(|q| {
                q.discard();
                q.cancel = true;
                !std::mem::replace(&mut q.armed, true)
            });
            if wake {
                schedule_app_callback(target, sel!(tileMouseEvent:), 0.);
            }
        }
    }
}

pub(super) fn enqueue(
    target: Obj,
    down: bool,
    point: NSPoint,
    grab: Option<crate::tile_mouse::Grab>,
    token: Token,
) {
    let queued = Instant::now();
    let wake = PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        let wake = !pending.armed;
        pending.push(Boundary {
            down,
            point,
            grab,
            queued,
            token,
        });
        pending.armed = true;
        wake
    });
    if wake {
        schedule_app_callback(target, sel!(tileMouseEvent:), 0.);
    }
}

/// Exercise an expired boundary after it has intercepted a due tiling turn.
/// No global input or event monitor is needed.
pub(super) fn check_expired_boundary_wake(target: Obj) -> Result<(), String> {
    PENDING.with(|pending| {
        pending.borrow_mut().push(Boundary {
            down: true,
            point: NSPoint::ZERO,
            grab: None,
            queued: Instant::now() - MAX_AGE,
            token: trace::begin(trace::Source::Press, None),
        });
    });
    let mut intercepted = false;
    with_app(|app| {
        app.sleeping = false;
        app.tile_active = true;
        crate::tile_manager::save(Retained::as_ptr(&app.defaults) as Obj, "tile.enabled", 1);
        app.tile_manager.invalidate();
        app.kick_tiling();
        let armed = app.tile_clock.armed();
        app.deliver_tiling(target, ptr::null_mut());
        intercepted = armed && !app.tile_clock.armed();
    });
    drain(target, sel!(tileMouseEvent:), ptr::null_mut());
    let mut recovered = false;
    with_app(|app| {
        recovered = app.tile_clock.armed();
        app.tile_active = false;
        app.sleeping = true;
        app.tile_fallback_at = None;
        app.update_tile_timer();
        unsafe {
            let _: () =
                msg_send![&*app.defaults, removeObjectForKey:&*NSString::from_str("tile.enabled")];
        }
    });
    if !intercepted || !recovered || pending_count() != 0 {
        return Err("Una frontera vencida dejó trabajo de Mosaico sin despertar.".into());
    }
    println!(
        "PASS: an expired mouse boundary recovered the intercepted tiling wake without delivering stale input."
    );
    Ok(())
}

pub(super) extern "C-unwind" fn drain(target: Obj, _: Sel, _: Obj) {
    loop {
        let mut found_app = false;
        let delivered = try_with_app(|app| {
            found_app = true;
            // A passive move may still be awaiting confirmation. Yield to a
            // real press and reconcile later, never roll back the native move.
            if app.transfer.as_ref().is_some_and(|p| p.automatic)
                && PENDING.with_borrow(|q| {
                    q.entries[q.head].is_some_and(|e| e.down && e.queued.elapsed() < MAX_AGE)
                })
            {
                app.transfer = None;
                app.activity.cancel();
                app.tile_manager.invalidate();
                app.update_tile_timer();
            }
            if app.layout_picker.is_some()
                || geometry_barrier_pending()
                || crate::desktop_mode::active()
                || !app.tile_active
                || app.tiling_paused
                || app.tab_menu.is_some()
                || app.transfer.is_some()
                || app.switching.is_some()
                || app.sleeping
                || crate::tile_manager::pref(Retained::as_ptr(&app.defaults) as Obj, "tile.enabled")
                    == 0
            {
                app.cancel_tile_inputs();
                return;
            }
            let (event, cancel) = PENDING.with(|pending| {
                let mut pending = pending.borrow_mut();
                let event = pending.pop(Instant::now());
                (event, std::mem::take(&mut pending.cancel))
            });
            if app.scene_owns_geometry() {
                if event
                    .as_ref()
                    .is_some_and(|event| event.down && event.grab.is_some())
                {
                    app.cancel_scene(&crate::tr_format!(
                        "La escena se interrumpió al iniciar un arrastre.",
                        "The scene was interrupted when a drag started."
                    ));
                }
                return;
            }
            if cancel {
                app.tile_manager.cancel_drag();
                motion_delivery::end(app);
            }
            if let Some(event) = event {
                // A delivered boundary supersedes the slow, untracked-button
                // wait even if a placement noticed the press before the tap.
                app.tile_clock.resume_after_boundary();
                motion_delivery::end(app);
                let _scope = trace::enter(event.token);
                trace::mark(Stage::Delivered);
                app.tile_manager.mouse_event(
                    Retained::as_ptr(&app.defaults) as Obj,
                    event.down,
                    event.point,
                    event.grab,
                );
                if let Some(error) = app.tile_manager.interaction_error.take() {
                    app.show_notice(&error, crate::discovery::NoticeKind::Error);
                }
                motion_delivery::sync_capture(app);
                app.update_tile_timer();
            } else if cancel {
                // The tiling clock yields to queued native boundaries. A
                // discarded boundary still owns returning that turn to it.
                app.update_tile_timer();
            }
        });
        if !delivered {
            trace::count(trace::Counter::MousePark);
            PARKED_INPUT.set(PARKED_INPUT.get() | PARKED_MOUSE);
            return;
        }
        if !found_app || pending_count() == 0 {
            let early = PENDING.with_borrow_mut(|q| q.early.take());
            clear(target);
            if found_app && let Some((point, token)) = early {
                motion_delivery::dragged(target, point, token);
            }
            return;
        }
    }
}

pub(super) fn pending_count() -> usize {
    PENDING.with(|pending| {
        let pending = pending.borrow();
        pending.len + usize::from(pending.cancel)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(down: bool, x: f64, queued: Instant) -> Boundary {
        Boundary {
            down,
            point: NSPoint::new(x, 42.),
            queued,
            grab: None,
            token: Token::EMPTY,
        }
    }
    #[test]
    fn motion_during_press_delivery_is_bounded_and_never_crosses_a_boundary() {
        let now = Instant::now();
        let mut q = Boundaries::default();
        assert!(!q.park_motion(NSPoint::ZERO, Token::EMPTY));
        q.push(event(true, 20., now));
        q.armed = true;
        for i in 0..10000 {
            assert!(q.park_motion(NSPoint::new(i as f64, 0.), Token::EMPTY));
        }
        assert_eq!(q.len, 1);
        assert_eq!(q.pop(now).unwrap().point.x, 20.);
        assert_eq!(q.early.unwrap().0.x, 9999.);
        assert!(q.park_motion(NSPoint::new(1., 5.), Token::EMPTY));
        q.push(event(false, 30., now));
        assert!(q.early.is_none());
        assert!(!q.pop(now).unwrap().down);
        q.push(event(true, 50., now));
        q.park_motion(NSPoint::ZERO, Token::EMPTY);
        assert!(q.pop(now + MAX_AGE).is_none());
        assert!(q.cancel && q.early.is_none());
    }
    #[test]
    fn native_press_and_release_keep_order_and_the_actual_release_point() {
        let now = Instant::now();
        let mut queue = Boundaries::default();
        queue.push(event(true, 100., now));
        queue.push(event(false, 800., now + Duration::from_millis(20)));
        let press = queue.pop(now + Duration::from_millis(30)).unwrap();
        let release = queue.pop(now + Duration::from_millis(30)).unwrap();
        assert!(press.down);
        assert!(!release.down);
        assert_eq!(release.point, NSPoint::new(800., 42.));
        assert!(queue.pop(now).is_none());
        assert!(!queue.cancel);
    }
    #[test]
    fn overflow_cancels_instead_of_releasing_an_unrelated_gesture() {
        let now = Instant::now();
        let mut queue = Boundaries::default();
        for index in 0..CAPACITY {
            queue.push(event(index % 2 == 0, index as f64, now));
        }
        queue.push(event(false, 999., now));
        assert!(queue.cancel);
        assert!(queue.pop(now).is_none());
        queue.push(event(true, 120., now));
        queue.push(event(false, 140., now));
        assert!(queue.pop(now).unwrap().down);
        assert_eq!(queue.pop(now).unwrap().point.x, 140.);
    }
    #[test]
    fn expired_press_cannot_be_followed_by_a_fresh_but_unmatched_release() {
        let now = Instant::now();
        let mut queue = Boundaries::default();
        queue.push(event(true, 100., now));
        queue.push(event(false, 800., now + MAX_AGE));
        assert!(queue.pop(now + MAX_AGE).is_none());
        assert!(queue.cancel);
        assert!(queue.pop(now + MAX_AGE).is_none());
    }
}
