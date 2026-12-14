//! Latest sample wins. Shares the display link with bounded magnetic edge
//! transitions; it pauses between samples and after the spring settles.
use super::*;
use crate::interaction_trace::{self as trace, Counter, Stage, Token};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGDisplayBounds(display: u32) -> NSRect;
}

pub(super) struct Display {
    bounds: NSRect,
    link: Option<Retained<AnyObject>>,
}
impl Drop for Display {
    fn drop(&mut self) {
        if let Some(link) = &self.link {
            unsafe {
                let _: () = msg_send![link, invalidate];
            }
        }
    }
}
fn contains(rect: NSRect, p: NSPoint) -> bool {
    p.x >= rect.origin.x
        && p.x < rect.origin.x + rect.size.width
        && p.y >= rect.origin.y
        && p.y < rect.origin.y + rect.size.height
}
impl Display {
    pub(super) fn contains(&self, p: NSPoint) -> bool {
        contains(self.bounds, p)
    }
    pub(super) fn link(&self) -> Option<&AnyObject> {
        self.link.as_deref()
    }
    pub(super) fn for_point(p: NSPoint, target: Obj, callback: Sel) -> Option<Self> {
        unsafe {
            let screens: Obj = msg_send![class!(NSScreen), screens];
            let count: usize = msg_send![screens, count];
            for index in 0..count {
                let screen: Obj = msg_send![screens,objectAtIndex:index];
                let info: Obj = msg_send![screen, deviceDescription];
                let number: Obj =
                    msg_send![info,objectForKey:objc2_foundation::ns_string!("NSScreenNumber")];
                let display: u32 = msg_send![number, unsignedIntValue];
                let bounds = CGDisplayBounds(display);
                if !contains(bounds, p) {
                    continue;
                }
                let supported: bool =
                    msg_send![screen,respondsToSelector:sel!(displayLinkWithTarget:selector:)];
                let link = if supported {
                    let link: Obj =
                        msg_send![screen,displayLinkWithTarget:target,selector:callback];
                    Retained::retain(link)
                } else {
                    None
                };
                if let Some(link) = &link {
                    let _: () = msg_send![link,setPaused:true];
                    let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
                    let _: () = msg_send![link,addToRunLoop:run,forMode:objc2_foundation::NSRunLoopCommonModes];
                }
                return Some(Self { bounds, link });
            }
            None
        }
    }
}
#[derive(Default)]
struct Frames {
    generation: u64,
    active: bool,
    armed: bool,
    latest: Option<(NSPoint, Token)>,
    // A foreign app may publish its real frame after the last mouseDragged.
    // One geometry notification may revisit that point; no stationary polling.
    awaiting_geometry: Option<(NSPoint, Token)>,
    display: Option<Display>,
    last: Option<Instant>,
    delivered_point: Option<NSPoint>,
}
impl Frames {
    fn geometry_sample(
        &mut self,
        recovery: impl FnOnce() -> Option<NSPoint>,
    ) -> Option<(NSPoint, Token)> {
        if !self.active {
            return None;
        }
        let pending = self.awaiting_geometry.take();
        if self.armed {
            return None;
        }
        // WindowServer can publish movement before any drag event arrives.
        // Fall back to the held cursor only for the already captured window.
        pending.or_else(|| recovery().map(|p| (p, Token::EMPTY)))
    }
    fn stalled(&self, now: Instant) -> bool {
        self.active
            && self
                .last
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(100))
    }
}
thread_local! { static FRAMES:RefCell<Frames>=RefCell::new(Frames::default()); }
fn cancel_selector(target: Obj) {
    unsafe {
        let _: () = msg_send![class!(NSObject),cancelPreviousPerformRequestsWithTarget:target,selector:sel!(tileMotionFrame:),object:ptr::null::<AnyObject>()];
    }
}
pub(super) fn end(app: &mut App) {
    FRAMES.with_borrow_mut(|f| {
        if !f.active {
            return;
        }
        if f.armed {
            cancel_selector(Retained::as_ptr(&app.target) as Obj);
        }
        if let Some((_, token)) = f.latest {
            trace::mark_for(token, Stage::Superseded);
        }
        *f = Frames {
            generation: f.generation,
            ..Frames::default()
        };
    });
}
pub(super) fn sync_capture(app: &mut App) {
    if !app.tile_active || !app.tile_manager.native_pointer_captured() || geometry_barrier_pending()
    {
        end(app);
        return;
    }
    FRAMES.with_borrow_mut(|f| {
        if !f.active {
            f.active = true;
            f.generation = f.generation.wrapping_add(1);
        }
    });
}
pub(super) fn dragged(target: Obj, p: NSPoint, token: Token) {
    let generation = FRAMES.with_borrow_mut(|f| {
        if !f.active {
            return None;
        }
        f.awaiting_geometry = Some((p, token));
        Some(f.generation)
    });
    if let Some(generation) = generation {
        sample(target, generation, p, token)
    }
}
pub(super) fn geometry_arrived(app: &App, pid: Option<i32>, id: u32) {
    geometry_arrived_at(app, pid, id, || {
        if app.tile_manager.can_recover_motion() && crate::tile_mouse::primary_button_down() {
            crate::tile_manager::pointer()
        } else {
            None
        }
    });
}
fn geometry_arrived_at(
    app: &App,
    pid: Option<i32>,
    id: u32,
    recovery: impl FnOnce() -> Option<NSPoint>,
) {
    if !app.tile_manager.captured_id(pid, id) || input_boundary_pending() {
        return;
    }
    let pending = FRAMES.with_borrow_mut(|f| {
        let sample = f.geometry_sample(recovery)?;
        Some((f.generation, sample))
    });
    if let Some((generation, (point, token))) = pending {
        sample(
            Retained::as_ptr(&app.target) as Obj,
            generation,
            point,
            token,
        );
    }
}
/// Reuse the existing capture deadline if both the event and the display
/// clock go quiet. Never arm work in idle or synthesize a down or release.
pub(super) fn recover_stalled(app: &mut App, now: Instant) {
    if !app.tile_manager.can_recover_motion()
        || input_boundary_pending()
        || !FRAMES.with_borrow(|f| f.stalled(now))
        || !crate::tile_mouse::primary_button_down()
    {
        return;
    }
    let Some(point) = crate::tile_manager::pointer() else {
        return;
    };
    let target = Retained::as_ptr(&app.target) as Obj;
    let retry = FRAMES.with_borrow_mut(|f| {
        if !f.stalled(now) || (!f.armed && f.delivered_point == Some(point)) {
            return false;
        }
        if f.armed {
            cancel_selector(target);
            f.display = None;
            f.armed = false;
            if let Some((_, token)) = f.latest.take() {
                trace::mark_for(token, Stage::Superseded);
            }
        }
        f.awaiting_geometry = None;
        f.last = Some(now);
        f.delivered_point = Some(point);
        true
    });
    if retry {
        app.tile_manager.mouse_motion(
            Retained::as_ptr(&app.defaults) as Obj,
            point,
            Duration::from_secs_f64(1. / 60.),
        );
    }
}
fn sample(target: Obj, generation: u64, p: NSPoint, token: Token) {
    if geometry_barrier_pending() {
        trace::mark_for(token, Stage::Dropped);
        return;
    }
    FRAMES.with_borrow_mut(|f| {
        if !f.active || f.generation != generation {
            trace::mark_for(token, Stage::Dropped);
            return;
        }
        if let Some((_, old)) = f.latest.replace((p, token)) {
            trace::mark_for(old, Stage::Superseded);
        }
        if let Some(display) = &f.display
            && !contains(display.bounds, p)
        {
            f.display = None;
            if f.armed {
                cancel_selector(target);
                f.armed = false;
            }
        }
        arm(f, target, p);
    });
}

fn arm(f: &mut Frames, target: Obj, p: NSPoint) {
    if f.armed {
        return;
    }
    f.armed = true;
    // Onset is not delayed by a vblank. Continuous work follows the display.
    let Some(last) = f.last else {
        schedule_app_callback(target, sel!(tileMotionFrame:), 0.);
        return;
    };
    if f.display.is_none() {
        f.display = Display::for_point(p, target, sel!(tileMotionFrame:));
    }
    if let Some(link) = f.display.as_ref().and_then(|d| d.link.as_ref()) {
        unsafe {
            let _: () = msg_send![link,setPaused:false];
        }
    } else {
        schedule_app_callback(
            target,
            sel!(tileMotionFrame:),
            (1. / 60. - last.elapsed().as_secs_f64()).max(0.),
        );
    }
}
pub(super) extern "C-unwind" fn frame(target: Obj, _: Sel, sender: Obj) {
    let scheduled = FRAMES.with_borrow_mut(|f| {
        if !f.armed {
            return false;
        }
        if !sender.is_null() {
            let Some(link) = f.display.as_ref().and_then(|d| d.link.as_ref()) else {
                return false;
            };
            if !std::ptr::eq(Retained::as_ptr(link), sender) {
                return false;
            }
            unsafe {
                let _: () = msg_send![link,setPaused:true];
            }
            trace::count(Counter::DisplayFrame);
        }
        true
    });
    if !scheduled {
        return;
    }
    if !try_with_app(|app| {
        let sample = FRAMES.with_borrow_mut(|f| {
            f.armed = false;
            f.last = Some(Instant::now());
            f.delivered_point = f.latest.map(|v| v.0);
            f.latest.take()
        });
        let Some((point, token)) = sample else {
            return;
        };
        if geometry_barrier_pending()
            || mouse_delivery::pending_count() != 0
            || !app.tile_manager.gesture_captured()
        {
            trace::mark_for(token, Stage::Dropped);
            return;
        }
        let _scope = trace::enter(token);
        trace::mark(Stage::Delivered);
        let cycle: f64 = if sender.is_null() {
            1. / 60.
        } else {
            unsafe { msg_send![sender, duration] }
        };
        let period = Duration::from_secs_f64(if cycle.is_finite() && cycle > 0. {
            cycle.min(0.1)
        } else {
            1. / 60.
        });
        app.tile_manager
            .mouse_motion(Retained::as_ptr(&app.defaults) as Obj, point, period);
        if app.tile_manager.animating_magnetic_edge() {
            FRAMES.with_borrow_mut(|f| {
                if f.active && f.latest.is_none() {
                    f.latest = Some((point, Token::EMPTY));
                    arm(f, target, point);
                }
            });
        }
        sync_capture(app);
        app.update_tile_timer();
    }) {
        schedule_app_callback(target, sel!(tileMotionFrame:), 0.005);
    }
}

/// Replay WindowServer geometry without delivering any mouseDragged event.
/// The caller has already moved its foreign fixture and captured a real model.
pub(crate) fn check_geometry_drag(
    manager: &mut crate::tile_manager::Manager,
    defaults: &Retained<AnyObject>,
    pid: i32,
    id: u32,
    point: NSPoint,
) -> Result<(), String> {
    if APP.with_borrow(Option::is_some) || FRAMES.with_borrow(|f| f.active) {
        return Err("El diagnóstico requiere un proceso aislado.".into());
    }
    let target = unsafe { controller() };
    let mut app = unsafe { App::build(target.clone(), defaults.clone()) };
    app.border_enabled = false;
    app.sleeping = true;
    app.tile_active = true;
    app.tile_manager = std::mem::take(manager);
    // No monitor, global input, or placement clock in this replay.
    FRAMES.with_borrow_mut(|f| f.active = true);
    geometry_arrived_at(&app, Some(pid), id, || Some(point));
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    diagnostics::pump(0.04);
    let mut app = APP.with(|cell| cell.borrow_mut().take().unwrap());
    let delivered = FRAMES.with_borrow(|f| f.last.is_some());
    end(&mut app);
    *manager = std::mem::take(&mut app.tile_manager);
    unsafe {
        let _: () = msg_send![class!(NSObject),cancelPreviousPerformRequestsWithTarget:&*target];
        let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
        let _: () = msg_send![bar,removeStatusItem:&*app.status];
    }
    if !delivered {
        return Err("Movimiento confirmado sin mouseDragged no llegó al mosaico.".into());
    }
    Ok(())
}

pub(super) fn check_display_clock() -> Result<(), String> {
    thread_local! { static FRAMES_SEEN:Cell<u32>=const{Cell::new(0)}; }
    extern "C-unwind" fn seen(_: Obj, _: Sel, link: Obj) {
        if !link.is_null() {
            unsafe {
                let _: () = msg_send![link,setPaused:true];
            }
        }
        FRAMES_SEEN.set(FRAMES_SEEN.get() + 1);
    }
    unsafe {
        let mut class = ClassBuilder::new(c"AMSpaceDiagnosticFrameTarget", class!(NSObject))
            .ok_or("El diagnóstico de reloj ya está activo.")?;
        class.add_method(
            sel!(tileMotionFrame:),
            seen as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        let target: Retained<AnyObject> = msg_send![class.register(), new];
        let target = Retained::as_ptr(&target) as Obj;
        unsafe extern "C" {
            fn CGMainDisplayID() -> u32;
        }
        let bounds = CGDisplayBounds(CGMainDisplayID());
        let center = NSPoint::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        let display = Display::for_point(center, target, sel!(tileMotionFrame:))
            .ok_or("No hay una pantalla activa para el reloj visual.")?;
        let before = FRAMES_SEEN.get();
        if let Some(link) = &display.link {
            let _: () = msg_send![link,setPaused:false];
        } else {
            schedule_app_callback(target, sel!(tileMotionFrame:), 1. / 60.);
        }
        diagnostics::pump(0.20);
        let active = FRAMES_SEEN.get() - before;
        diagnostics::pump(0.05);
        if active != 1 || FRAMES_SEEN.get() != before + 1 {
            return Err(format!(
                "El reloj visual recibió {active} callbacks iniciales o continuó en reposo."
            ));
        }
        println!(
            "PASS: {} entregó un cuadro y no volvió a despertar en reposo.",
            if display.link.is_some() {
                "CADisplayLink de NSScreen"
            } else {
                "el respaldo de una ejecución"
            }
        );
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_move_before_the_first_dragged_event_recovers_the_held_cursor() {
        let mut f = Frames {
            active: true,
            ..Default::default()
        };
        let p = NSPoint::new(120., 140.);
        assert_eq!(f.geometry_sample(|| Some(p)).map(|v| v.0), Some(p));
    }
    #[test]
    fn geometry_never_invents_a_press_or_overwrites_a_pending_drag() {
        let mut f = Frames::default();
        assert!(f.geometry_sample(|| panic!("no capture")).is_none());
        f.active = true;
        f.armed = true;
        let p = NSPoint::new(-15., 50.);
        f.awaiting_geometry = Some((p, Token::EMPTY));
        assert!(f.geometry_sample(|| panic!("pending")).is_none());
        f.armed = false;
        assert!(f.geometry_sample(|| None).is_none());
        f.awaiting_geometry = Some((p, Token::EMPTY));
        assert_eq!(
            f.geometry_sample(|| panic!("already sampled")).unwrap().0,
            p
        );
        assert!(f.geometry_sample(|| None).is_none());
    }
    #[test]
    fn only_a_silent_active_capture_needs_recovery() {
        let now = Instant::now();
        let mut f = Frames::default();
        assert!(!f.stalled(now));
        f.active = true;
        assert!(f.stalled(now));
        f.last = Some(now);
        assert!(!f.stalled(now + Duration::from_millis(80)));
        assert!(f.stalled(now + Duration::from_millis(120)));
    }
    #[test]
    fn crossing_monitor_edge_changes_clock_even_with_negative_coordinates() {
        let left = rect(-900., -300., 900., 1400.);
        let right = rect(0., 0., 1400., 900.);
        assert!(contains(left, NSPoint::new(-0.5, 10.)));
        assert!(!contains(left, NSPoint::new(0., 10.)));
        assert!(contains(right, NSPoint::new(0., 10.)));
        assert!(!contains(right, NSPoint::new(10., -0.5)));
    }
}
