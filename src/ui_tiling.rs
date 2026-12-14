//! Main-run-loop delivery: an immediate source for new work and at most one
//! deadline for work already in flight. Enabling Mosaico does not start a clock.
use super::*;
use crate::accessibility::Cf;
use crate::interaction_trace::{self as trace, Counter, Token};
use block2::{Block, RcBlock};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopGetMain() -> Cf;
    fn CFRunLoopPerformBlock(run: Cf, mode: Cf, block: &Block<dyn Fn()>);
    fn CFRunLoopWakeUp(run: Cf);
    static kCFRunLoopCommonModes: Cf;
}

const COVERAGE_RECHECK: Duration = Duration::from_millis(500);

struct Deadline {
    at: Instant,
    timer: Retained<AnyObject>,
}
impl Drop for Deadline {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![&self.timer, invalidate];
        }
    }
}

pub(super) struct Clock {
    delivery: RcBlock<dyn Fn()>,
    deadline: Option<Deadline>,
    queued: bool,
    waiting_for_mouse_up: bool,
    trace: Token,
}
impl Clock {
    pub(super) fn new(target: Retained<AnyObject>) -> Self {
        Self {
            delivery: RcBlock::new(move || {
                tile_tick(
                    Retained::as_ptr(&target) as Obj,
                    sel!(tileTick:),
                    ptr::null_mut(),
                );
            }),
            deadline: None,
            queued: false,
            waiting_for_mouse_up: false,
            trace: Token::EMPTY,
        }
    }
    pub(super) fn armed(&self) -> bool {
        self.queued || self.deadline.is_some()
    }
    fn clear(&mut self, target: Obj) {
        self.waiting_for_mouse_up = false;
        if self.armed() {
            self.queued = false;
            self.trace = Token::EMPTY;
            self.deadline = None;
            unsafe {
                let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:target, selector:sel!(tileTick:), object:ptr::null::<AnyObject>()];
            }
        }
    }
    fn signal(&mut self) {
        self.trace = self.trace.join(Token::current());
        if self.queued || self.waiting_for_mouse_up {
            return;
        }
        self.deadline = None;
        self.queued = true;
        unsafe {
            let run = CFRunLoopGetMain();
            CFRunLoopPerformBlock(run, kCFRunLoopCommonModes, &self.delivery);
            CFRunLoopWakeUp(run);
        }
    }
    fn at(&mut self, target: Obj, at: Instant, now: Instant) {
        if self.queued || self.deadline.as_ref().is_some_and(|old| old.at <= at) {
            return;
        }
        if at <= now {
            self.signal();
            return;
        }
        let delay = at.duration_since(now);
        unsafe {
            let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval:delay.as_secs_f64(), target:target, selector:sel!(tileTick:), userInfo:ptr::null::<AnyObject>(), repeats:false];
            if delay >= COVERAGE_RECHECK {
                let _: () = msg_send![&timer, setTolerance:0.025f64];
            }
            let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
            add_common_timer(run, &timer);
            self.deadline = Some(Deadline { at, timer });
        }
    }
    fn wait_for_mouse_up(&mut self, target: Obj, now: Instant) {
        self.waiting_for_mouse_up = true;
        // Normally the native up resumes work. Reuse the slow coverage
        // deadline so a missing up cannot leave pending work parked forever.
        self.at(target, now + COVERAGE_RECHECK, now);
    }

    pub(super) fn resume_after_boundary(&mut self) {
        if std::mem::take(&mut self.waiting_for_mouse_up) {
            self.deadline = None;
        }
    }
    fn arrived(&mut self, timer: Obj, now: Instant) -> bool {
        let valid = if timer.is_null() {
            // A one-shot that fired during AX reentry is redelivered without
            // its NSTimer. Never consume the new owner's later deadline.
            self.queued || self.deadline.as_ref().is_some_and(|d| d.at <= now)
        } else {
            self.deadline
                .as_ref()
                .is_some_and(|d| std::ptr::eq(Retained::as_ptr(&d.timer), timer))
        };
        if valid {
            self.deadline = None;
            self.queued = false;
            self.waiting_for_mouse_up = false;
        }
        valid
    }
}

/// Exercise the real common-mode source without letting a diagnostic window
/// become a target for placement. Called on AppKit's main thread.
pub(super) fn check_clock(target: Obj) -> Result<(), String> {
    let calls = std::rc::Rc::new(Cell::new(0_u32));
    let seen = calls.clone();
    let mut clock = Clock {
        delivery: RcBlock::new(move || seen.set(seen.get() + 1)),
        deadline: None,
        queued: false,
        waiting_for_mouse_up: false,
        trace: Token::EMPTY,
    };
    let now = Instant::now();
    clock.at(target, now + Duration::from_secs(5), now);
    let stale = clock.deadline.as_ref().unwrap().timer.clone();
    for _ in 0..256 {
        clock.signal();
    }
    diagnostics::pump(0.04);
    if calls.get() != 1
        || clock.arrived(Retained::as_ptr(&stale) as Obj, Instant::now())
        || !clock.arrived(ptr::null_mut(), Instant::now())
        || clock.armed()
    {
        return Err(
            "Se perdió el primer aviso, se duplicó la entrega o sobrevivió un plazo obsoleto."
                .into(),
        );
    }
    clock.signal();
    clock.clear(target);
    diagnostics::pump(0.04);
    if calls.get() != 2 || clock.arrived(ptr::null_mut(), Instant::now()) || clock.armed() {
        return Err("Una entrega ya publicada pudo rearmar el motor después de cancelar.".into());
    }
    println!(
        "PASS: 256 avisos, un turno en modos comunes; plazo sustituido y entrega cancelada sin reloj residual."
    );
    check_untracked_drag(target)?;
    Ok(())
}

fn check_untracked_drag(target: Obj) -> Result<(), String> {
    let mut resumed = false;
    with_app(|app| {
        let sleeping = std::mem::replace(&mut app.sleeping, false);
        let active = std::mem::replace(&mut app.tile_active, true);
        app.tile_manager.invalidate();
        app.kick_tiling();
        app.deliver_tiling_sample(target, ptr::null_mut(), || true);
        let retry = app.tile_clock.deadline.as_ref().map(|deadline| deadline.at);
        for _ in 0..256 {
            app.kick_tiling();
            app.update_tile_timer();
        }
        let parked = app.tile_clock.waiting_for_mouse_up
            && !app.tile_clock.queued
            && retry.is_some()
            && retry == app.tile_clock.deadline.as_ref().map(|deadline| deadline.at)
            && !app.tile_manager.gesture_captured();
        app.tile_clock.resume_after_boundary();
        app.update_tile_timer();
        resumed = parked && app.tile_clock.queued;
        app.tile_clock.clear(target);
        app.tile_active = active;
        app.sleeping = sleeping;
        app.tile_fallback_at = None;
    });
    if !resumed {
        return Err("Un arrastre sin pulsación entregada no aplazó el mosaico o no recuperó su trabajo al soltar.".into());
    }
    println!(
        "PASS: an untracked primary press parks tiling despite 256 wakes; release resumes the pending work without starting a gesture."
    );
    Ok(())
}

impl App {
    pub(super) fn cancel_tile_inputs(&mut self) {
        let target = Retained::as_ptr(&self.target) as Obj;
        mouse_delivery::clear(target);
        tab_delivery::clear(target);
        motion_delivery::end(self);
        self.tile_manager.cancel_drag();
    }
    pub(super) fn schedule_tile_observer(&mut self) {
        if (self.tile_active || self.activity.enabled)
            && !self.tile_observer_queued
            && self.tile_observers.has_pending()
        {
            self.tile_observer_queued = true;
            schedule_app_callback(
                Retained::as_ptr(&self.target) as Obj,
                sel!(tileObserverStep:),
                0.,
            );
        }
    }
    pub(super) fn suspend_tile_sources(&mut self) {
        let target = Retained::as_ptr(&self.target) as Obj;
        self.tile_clock.clear(target);
        self.cancel_tile_inputs();
        self.tile_mouse = None;
        self.tile_fallback_at = None;
        let watching = self.activity.enabled;
        self.activity.suspend();
        if self.tile_active || watching {
            self.tile_active = false;
            self.tile_observers.clear();
            if self.tile_observer_queued {
                self.tile_observer_queued = false;
                unsafe {
                    let _: () = msg_send![class!(NSObject),cancelPreviousPerformRequestsWithTarget:target, selector:sel!(tileObserverStep:), object:ptr::null::<AnyObject>()];
                }
            }
            ws::set_tiling_interest(false);
            self.tile_ws_covered = false;
        }
    }
    pub(super) fn configure_tiling(&mut self) {
        self.ensure_desktop_observer();
        self.configure_shortcuts();
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        if self.sleeping
            || self.tiling_paused
            || crate::desktop_mode::active()
            || crate::tile_manager::pref(defaults, "tile.enabled") == 0
            || !ax::trusted()
        {
            self.suspend_tile_sources();
            self.configure_activity();
            if self.activity.enabled {
                self.tile_observers.refresh();
                self.schedule_tile_observer();
            }
            self.layout_picker = None;
            self.cancel_scene(
                crate::tr_format!(
                    "Se interrumpió la escena: cambió el control de ventanas.",
                    "The scene was interrupted: window control changed."
                )
                .as_str(),
            );
            return;
        }
        if !self.tile_active && self.activity.enabled {
            self.tile_observers.clear();
        }
        self.configure_activity();
        if self.tile_active {
            self.update_tile_timer();
            return;
        }
        self.tile_active = true;
        // Subscribe before taking the inventory: an app may open its first
        // window inside an AX call while the initial plan is still borrowed.
        self.ensure_tile_mouse();
        self.tile_ws_covered = ws::set_tiling_interest(true);
        self.tile_observers.refresh();
        self.update_reduce_motion();
        self.refresh_picker_hint();
        self.tile_manager.invalidate();
        self.tile_manager.resume_space_strips();
        self.kick_tiling();
        self.schedule_tile_observer();
    }
    fn ensure_tile_mouse(&mut self) {
        if self.tile_mouse.is_none() {
            let target = Retained::as_ptr(&self.target) as Obj;
            self.tile_mouse =
                crate::tile_mouse::Stream::new(move |event| mouse_delivery::receive(target, event));
        }
    }
    pub(super) fn update_reduce_motion(&mut self) {
        let reduced: bool = unsafe {
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            msg_send![workspace, accessibilityDisplayShouldReduceMotion]
        };
        self.tile_manager.set_reduce_motion(reduced);
        self.update_tile_timer();
    }
    fn tile_runnable(&self) -> bool {
        self.tile_active
            && !self.tiling_paused
            && !self.sleeping
            && self.tab_menu.is_none()
            && self.layout_picker.is_none()
            && !self.scene_owns_geometry()
            && self.transfer.is_none()
            && self.switching.is_none()
            && !geometry_barrier_pending()
            && !crate::desktop_mode::active()
    }
    pub(super) fn kick_tiling(&mut self) {
        if self.tile_runnable() {
            self.tile_clock.signal();
        }
    }
    pub(super) fn update_tile_timer(&mut self) {
        let target = Retained::as_ptr(&self.target) as Obj;
        if !self.tile_runnable() {
            self.tile_clock.clear(target);
            return;
        }
        if self.tile_clock.waiting_for_mouse_up {
            return;
        }
        let now = Instant::now();
        self.tile_ws_covered = ws::tiling_covered();
        if (self.tile_ws_covered || self.tile_observers.covered())
            && self.tile_mouse.is_some()
            && !self.tile_manager.missing_authority()
        {
            self.tile_fallback_at = None;
        } else if self.tile_fallback_at.is_none() {
            self.tile_fallback_at = Some(now + COVERAGE_RECHECK);
        }
        let work = self
            .tile_manager
            .next_wake(now, self.tile_mouse.is_some())
            .map(|delay| now + delay);
        let observer = self
            .tile_observers
            .retry_at()
            .filter(|_| !self.gesture_owns_tiling_turn());
        match work
            .into_iter()
            .chain(self.tile_fallback_at)
            .chain(observer)
            .min()
        {
            Some(at) => self.tile_clock.at(target, at, now),
            None => self.tile_clock.clear(target),
        }
    }
    fn gesture_owns_tiling_turn(&self) -> bool {
        self.tile_manager.gesture_captured()
            && (self.tile_mouse.is_some() || !self.tile_manager.native_pointer_captured())
    }
    pub(super) fn deliver_tiling(&mut self, target: Obj, timer: Obj) {
        self.deliver_tiling_sample(target, timer, crate::tile_mouse::primary_button_down);
    }

    fn deliver_tiling_sample(
        &mut self,
        target: Obj,
        timer: Obj,
        primary_down: impl FnOnce() -> bool,
    ) {
        let now = Instant::now();
        if !std::ptr::eq(Retained::as_ptr(&self.target), target)
            || !self.tile_clock.arrived(timer, now)
            || !self.tile_runnable()
        {
            return;
        }
        let _cause = trace::enter(std::mem::take(&mut self.tile_clock.trace));
        if mouse_delivery::pending_count() != 0 {
            // The boundary drain owns the next turn; never write between its
            // down and up, even if an old verification deadline fired here.
            return;
        }
        if self.gesture_owns_tiling_turn() {
            self.tile_manager.capture_watchdog(now);
            motion_delivery::recover_stalled(self, now);
            motion_delivery::sync_capture(self);
            // Defer degraded inventory until the native gesture has returned;
            // do not rearm a fallback that is already overdue.
            if self.tile_fallback_at.is_some_and(|at| at <= now) {
                self.tile_fallback_at = Some(now + COVERAGE_RECHECK);
            }
            self.update_tile_timer();
            return;
        }
        if !self.tile_manager.gesture_captured() && primary_down() {
            // A press can predate our monitor or be discarded at a topology
            // change. It cannot authorize a drop, but native geometry still
            // belongs to the gesture until release, not to background repair.
            self.tile_clock.wait_for_mouse_up(target, now);
            return;
        }
        if self.tile_manager.drain_direct() {
            self.update_tile_timer();
            return;
        }
        if self.tile_observers.retry_at().is_some_and(|at| at <= now) {
            self.tile_observers.promote_retries(now);
            self.schedule_tile_observer();
            if self.tile_fallback_at.is_none_or(|at| at > now)
                && self
                    .tile_manager
                    .next_wake(now, self.tile_mouse.is_some())
                    .is_none()
            {
                self.update_tile_timer();
                return;
            }
        }
        if self.tile_fallback_at.is_some_and(|due| due <= now) {
            trace::count(Counter::Fallback);
            self.tile_fallback_at = Some(now + COVERAGE_RECHECK);
            self.ensure_tile_mouse();
            if (!self.tile_ws_covered && !self.tile_observers.covered())
                || self.tile_manager.missing_authority()
            {
                self.tile_manager.fallback_scan();
            } else if self
                .tile_manager
                .next_wake(now, self.tile_mouse.is_some())
                .is_none()
            {
                self.update_tile_timer();
                return;
            }
        }
        trace::count(Counter::Tick);
        if !self
            .tile_manager
            .tick(Retained::as_ptr(&self.defaults) as Obj)
        {
            self.configure_tiling();
            return;
        }
        motion_delivery::sync_capture(self);
        self.update_tile_timer();
        if let Some(error) = self.tile_manager.interaction_error.take() {
            self.show_notice(&error, crate::discovery::NoticeKind::Error);
        }
        if let Some(error) = self.tile_manager.last_error.take() {
            self.last_tiling_feedback = error.clone();
            if self
                .transfer_feedback_at
                .is_none_or(|at| at.elapsed() > Duration::from_secs(30))
            {
                self.feedback(&error);
            }
        }
    }

    pub(super) fn tile_coverage_label(&self) -> &'static str {
        if !self.tile_active {
            "inactive"
        } else if self.tile_mouse.is_none() {
            "partial: mouse"
        } else if self.tile_manager.missing_authority() {
            "partial: Space/visibleFrame"
        } else if self.tile_ws_covered {
            "WindowServer"
        } else if self.tile_observers.covered() {
            "AX"
        } else {
            "partial"
        }
    }
}

pub(super) extern "C-unwind" fn observer_step(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        a.tile_observer_queued = false;
        if !a.tile_active {
            if a.activity.enabled {
                a.tile_observers.install_creation();
                a.schedule_tile_observer();
            }
            return;
        }
        if let Some(pid) = a.tile_observers.install_next()
            && a.tile_manager.native_change(Some(pid), None, true)
        {
            a.kick_tiling();
        }
        a.schedule_tile_observer();
        a.update_tile_timer();
    });
}
