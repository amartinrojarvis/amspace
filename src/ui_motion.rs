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
}
thread_local! { static FRAMES:RefCell<Frames>=RefCell::new(Frames::default()); }
fn cancel_selector(target: Obj) {
    unsafe {
        let _: () = msg_send![class!(NSObject),cancelPreviousPerformRequestsWithTarget:target,selector:sel!(tileMotionFrame:),object:ptr::null::<AnyObject>()];
    }
}
pub(super) fn end(app: &mut App) {
    app.tile_motion = None;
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
    let target = Retained::as_ptr(&app.target) as Obj;
    let generation = FRAMES.with_borrow_mut(|f| {
        if f.active {
            return None;
        }
        f.generation = f.generation.wrapping_add(1);
        f.active = true;
        Some(f.generation)
    });
    if let Some(generation) = generation {
        app.tile_motion = crate::tile_mouse::Monitor::motion(move |p, token| {
            FRAMES.with_borrow_mut(|f| {
                if f.active && f.generation == generation {
                    f.awaiting_geometry = Some((p, token));
                }
            });
            sample(target, generation, p, token)
        });
    }
}
pub(super) fn geometry_arrived(app: &App, pid: Option<i32>, id: u32) {
    if !app.tile_manager.captured_id(pid, id) {
        return;
    }
    let pending = FRAMES.with_borrow_mut(|f| {
        if !f.active {
            return None;
        }
        let sample = f.awaiting_geometry.take()?;
        (!f.armed).then_some((f.generation, sample))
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
    fn crossing_monitor_edge_changes_clock_even_with_negative_coordinates() {
        let left = rect(-900., -300., 900., 1400.);
        let right = rect(0., 0., 1400., 900.);
        assert!(contains(left, NSPoint::new(-0.5, 10.)));
        assert!(!contains(left, NSPoint::new(0., 10.)));
        assert!(contains(right, NSPoint::new(0., 10.)));
        assert!(!contains(right, NSPoint::new(10., -0.5)));
    }
}
