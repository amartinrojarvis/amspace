//! Compositor-only continuous outline. One transparent panel plus one rounded
//! stroke per placement, regardless of display resolution; the stroke springs
//! from the frame the window left to the frame it reached. Never snapshot a
//! document or resize another process: no display link, no idle timer, no
//! extra AX round trip.
use super::*;
use crate::native::CgColor;
use objc2_foundation::ns_string;

const EDGE: f64 = 36.;
/// Underdamped spring: a soft overshoot, then rest, with no polling timer.
const SPRING_MASS: f64 = 1.;
const SPRING_STIFFNESS: f64 = 540.;
const SPRING_DAMPING: f64 = 24.;
const MIN_SETTLE: f64 = 0.14;
const MAX_SETTLE: f64 = 0.45;
/// Below this the two keyframes are the same rectangle.
const TRUST: f64 = 0.002;

#[derive(Default)]
pub(super) struct Liquid {
    enabled: bool,
    generation: Option<std::rc::Rc<std::cell::Cell<u64>>>,
    until: Option<Instant>,
    outline: Option<Outline>,
}
struct Outline {
    panel: Retained<AnyObject>,
    stroke: Retained<AnyObject>,
}
/// One rectangle inside the panel, in the layer's own coordinates (y grows
/// upwards, exactly as in the AppKit window frame that owns the panel).
#[derive(Clone, Copy)]
struct Trace {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}
impl Trace {
    /// `inner` and `panel` arrive in one shared rect system, so the layer's
    /// local y is the distance from the panel's far edge.
    fn new(inner: NSRect, panel: NSRect) -> Self {
        Trace {
            x: inner.origin.x - panel.origin.x,
            y: (panel.origin.y + panel.size.height) - (inner.origin.y + inner.size.height),
            width: inner.size.width,
            height: inner.size.height,
        }
    }
    fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2., self.y + self.height / 2.)
    }
}
/// The smallest rect holding both, so the panel never clips the travel.
fn union(a: NSRect, b: NSRect) -> NSRect {
    let x = a.origin.x.min(b.origin.x);
    let y = a.origin.y.min(b.origin.y);
    let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let top = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    // Reserve room beyond the destination edges for the underdamped overshoot.
    let dx = ((a.origin.x - b.origin.x).abs() + (a.size.width - b.size.width).abs()) * 0.18;
    let dy = ((a.origin.y - b.origin.y).abs() + (a.size.height - b.size.height).abs()) * 0.18;
    rect(x - dx, y - dy, right - x + 2. * dx, top - y + 2. * dy)
}
/// The spring settles in its own time; the fade shares it so both end together.
unsafe fn settle_time() -> f64 {
    unsafe {
        let probe: Retained<AnyObject> = msg_send![class!(CASpringAnimation), new];
        let _: () = msg_send![&probe,setMass:SPRING_MASS];
        let _: () = msg_send![&probe,setStiffness:SPRING_STIFFNESS];
        let _: () = msg_send![&probe,setDamping:SPRING_DAMPING];
        let seconds: f64 = msg_send![&probe, settlingDuration];
        if seconds.is_finite() && seconds > 0. {
            seconds.clamp(MIN_SETTLE, MAX_SETTLE)
        } else {
            MIN_SETTLE
        }
    }
}
impl Outline {
    unsafe fn new(primary: f64) -> Self {
        unsafe {
            let panel = new_overlay(rect(0., 0., EDGE, EDGE), primary);
            // Stay in the active Space, immediately above the recipient but
            // below its occluders. This window never takes focus or input.
            let _: () = msg_send![&panel,setLevel:0isize];
            let _: () = msg_send![&panel,setCollectionBehavior:((1usize<<3)|(1<<6))];
            let root: Obj = msg_send![&panel, contentView];
            let _: () = msg_send![root,setAccessibilityHidden:true];
            let _: () = msg_send![root,setWantsLayer:true];
            let layer: Obj = msg_send![root, layer];
            let _: () = msg_send![layer,setMasksToBounds:true];
            let stroke: Retained<AnyObject> = msg_send![class!(CALayer), new];
            // One closed rounded rect: the continuous outline of the tile.
            let _: () = msg_send![&stroke,setCornerRadius:12f64];
            let _: () = msg_send![&stroke,setBorderWidth:2f64];
            let _: () = msg_send![&stroke,setOpacity:0f32];
            let _: () = msg_send![layer,addSublayer:&*stroke];
            Self { panel, stroke }
        }
    }
    /// Re-track the stroke on top of any in-flight batch: the newest destination
    /// always wins, so a verification that lands inside an earlier window still
    /// produces its own outline instead of being dropped.
    #[allow(clippy::too_many_arguments)]
    unsafe fn show(
        &self,
        id: u32,
        panel_frame: NSRect,
        destination: Trace,
        origin: Option<Trace>,
        tint: *const CgColor,
        primary: f64,
        duration: f64,
    ) {
        unsafe {
            let _: () = msg_send![&self.panel,setFrame:appkit(panel_frame, primary), display:false];
            let _: () = msg_send![&self.stroke,setFrame:rect(destination.x,destination.y,destination.width,destination.height)];
            let _: () = msg_send![&self.stroke,setBorderColor:tint];
            let one: Obj = msg_send![class!(NSNumber),numberWithDouble:1f64];
            let from = origin.unwrap_or(destination);
            let (px, py) = destination.center();
            let (ox, oy) = from.center();
            let tracks = [
                (ns_string!("position.x"), ox, px),
                (ns_string!("position.y"), oy, py),
                (
                    ns_string!("transform.scale.x"),
                    from.width / destination.width,
                    1.,
                ),
                (
                    ns_string!("transform.scale.y"),
                    from.height / destination.height,
                    1.,
                ),
            ];
            for (path, start, end) in tracks {
                if (start - end).abs() < TRUST {
                    continue;
                }
                let spring: Obj = msg_send![class!(CASpringAnimation),animationWithKeyPath:path];
                let start_value: Obj = msg_send![class!(NSNumber),numberWithDouble:start];
                let end_value: Obj = msg_send![class!(NSNumber),numberWithDouble:end];
                let _: () = msg_send![spring,setFromValue:start_value];
                let _: () = msg_send![spring,setToValue:end_value];
                let _: () = msg_send![spring,setMass:SPRING_MASS];
                let _: () = msg_send![spring,setStiffness:SPRING_STIFFNESS];
                let _: () = msg_send![spring,setDamping:SPRING_DAMPING];
                let _: () = msg_send![spring,setDuration:duration];
                let _: () = msg_send![&self.stroke,addAnimation:spring,forKey:path];
            }
            let fade: Obj =
                msg_send![class!(CABasicAnimation),animationWithKeyPath:ns_string!("opacity")];
            let zero: Obj = msg_send![class!(NSNumber),numberWithDouble:0f64];
            let _: () = msg_send![fade,setFromValue:one];
            let _: () = msg_send![fade,setToValue:zero];
            let _: () = msg_send![fade,setDuration:duration];
            let _: () = msg_send![&self.stroke,addAnimation:fade,forKey:ns_string!("opacity")];
            let _: () = msg_send![&self.panel,orderWindow:1isize,relativeTo:id as isize];
        }
    }
}
impl Liquid {
    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }
    pub(super) fn configure(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.cancel();
            self.outline = None;
        }
    }
    pub(super) fn cancel(&mut self) {
        if self.until.take().is_none() {
            return;
        }
        if let Some(generation) = &self.generation {
            generation.set(generation.get().wrapping_add(1));
        }
        if let Some(outline) = &self.outline {
            unsafe {
                let _: () = msg_send![&*outline.panel,orderOut:ptr::null::<AnyObject>()];
                let _: () = msg_send![&*outline.stroke, removeAllAnimations];
            }
        }
    }
    pub(super) fn settle(
        &mut self,
        id: u32,
        frame: NSRect,
        area: NSRect,
        previous: impl FnOnce() -> Option<NSRect>,
    ) {
        if !self.enabled
            || id == 0
            || frame.size.width < 2. * EDGE
            || frame.size.height < 2. * EDGE
            || overlap(frame, area) < frame.size.width * frame.size.height - 0.01
            || crate::ui::input_boundary_pending()
        {
            return;
        }
        let before = previous();
        if before.is_some_and(|old| near(old, frame)) {
            return;
        }
        let primary = primary_height();
        if primary <= 0. {
            return;
        }
        // The panel covers both keyframes so the stroke travels inside it.
        let panel_frame = before.map_or(frame, |old| union(old, frame));
        let destination = Trace::new(frame, panel_frame);
        let origin = before.map(|old| Trace::new(old, panel_frame));
        let duration = unsafe { settle_time() };
        unsafe {
            let outline = self.outline.get_or_insert_with(|| Outline::new(primary));
            let accent: Obj = msg_send![class!(NSColor), controlAccentColor];
            let tint: *const CgColor = msg_send![accent, CGColor];
            let generation = self.generation.get_or_insert_with(Default::default).clone();
            let stamp = generation.get().wrapping_add(1);
            generation.set(stamp);
            // An interrupted batch must not hide a newer one using the same panel.
            let panel = outline.panel.clone();
            let completion = block2::RcBlock::new(move || {
                if generation.get() == stamp {
                    let _: () = msg_send![&panel,orderOut:ptr::null::<AnyObject>()];
                }
            });
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction),setDisableActions:true];
            let _: () = msg_send![class!(CATransaction),setCompletionBlock:&*completion];
            outline.show(
                id,
                panel_frame,
                destination,
                origin,
                tint,
                primary,
                duration,
            );
            let _: () = msg_send![class!(CATransaction), commit];
            self.until = Some(Instant::now() + Duration::from_secs_f64(duration));
        }
    }
}

impl Manager {
    /// Native smoke on an owned window; no foreign AX reads, writes or focus.
    /// It watches the presentation layer to prove the travelled trajectory, the
    /// single soft overshoot and the final rest.
    pub(crate) fn check_liquid_panel(target: &AnyObject) -> Result<(), String> {
        unsafe {
            let id: isize = msg_send![target, windowNumber];
            let original: NSRect = msg_send![target, frame];
            let first = appkit(original, primary_height());
            let second = rect(
                first.origin.x + 60.,
                first.origin.y + 40.,
                first.size.width + 100.,
                first.size.height + 40.,
            );
            let mut manager = Manager::default();
            manager.set_liquid_motion(true);
            let travel = union(first, second);
            manager.liquid.settle(id as u32, first, first, || None);
            let (panel, stroke) = {
                let outline = manager
                    .liquid
                    .outline
                    .as_ref()
                    .ok_or("El contorno no apareció.")?;
                (outline.panel.clone(), outline.stroke.clone())
            };
            let visible: bool = msg_send![&panel, isVisible];
            let passive: bool = msg_send![&panel, ignoresMouseEvents];
            let plate: NSRect = msg_send![&panel, frame];
            let fade: Obj = msg_send![&stroke,animationForKey:ns_string!("opacity")];
            if !visible || !passive || fade.is_null() {
                return Err("El contorno no es pasivo, acotado y animado.".into());
            }
            if plate.size.width != first.size.width || plate.size.height != first.size.height {
                return Err("El panel del contorno no cubre su marco de destino.".into());
            }
            // A second placement lands while the first is still in flight: the
            // late verification must re-track, not suppress, the effect.
            manager
                .liquid
                .settle(id as u32, second, second, || Some(first));
            let model: NSRect = msg_send![&stroke, frame];
            let held = Trace::new(second, travel);
            if (model.origin.x - held.x).abs() > 0.01
                || (model.origin.y - held.y).abs() > 0.01
                || (model.size.width - held.width).abs() > 0.01
                || (model.size.height - held.height).abs() > 0.01
            {
                return Err(
                    "La comprobación tardía no reencuadró el contorno en el destino.".into(),
                );
            }
            // Every property the stroke animates must be live at this instant.
            let keys: [(&str, &NSString); 5] = [
                ("position.x", ns_string!("position.x")),
                ("position.y", ns_string!("position.y")),
                ("transform.scale.x", ns_string!("transform.scale.x")),
                ("transform.scale.y", ns_string!("transform.scale.y")),
                ("opacity", ns_string!("opacity")),
            ];
            for (name, key) in keys {
                let running: Obj = msg_send![&stroke,animationForKey:key];
                if running.is_null() {
                    return Err(format!("Falta la animación {name} del contorno."));
                }
            }
            // Trajectory: read the presentation layer while the spring is mid
            // flight, then let the same batch come to rest.
            let from = Trace::new(first, travel);
            let mut samples = Vec::with_capacity(14);
            for step in 0..14 {
                crate::ui::diagnostics::pump(0.03);
                let presentation: Obj = msg_send![&stroke, presentationLayer];
                if presentation.is_null() {
                    break;
                }
                let current: NSRect = msg_send![presentation, frame];
                let opacity: f32 = msg_send![presentation, opacity];
                samples.push((current, f64::from(opacity)));
                if matches!(step, 0 | 6) {
                    let frame_path = format!(".cache/liquid-trace-{}.png", step / 6 + 1);
                    crate::ui::diagnostics::capture_window(&panel, &frame_path)?;
                }
            }
            let travelled = samples.len() > 1;
            if travelled {
                let middle = samples.iter().any(|(r, _)| {
                    r.size.height > from.height + 0.4 && r.size.height < held.height - 0.4
                });
                let overshoot = samples.iter().any(|(r, _)| {
                    r.size.height > held.height + 0.4 && r.size.width > held.width + 0.4
                });
                let fading = samples.iter().any(|(_, o)| *o > 0.02 && *o < 0.98);
                let advance = (samples[0].0.origin.x - from.x).abs() + 0.5
                    >= (samples[samples.len() - 1].0.origin.x - held.x).abs();
                if !(middle && overshoot && fading && advance) {
                    return Err(format!(
                        "La trayectoria no muestra muelle con rebote ({} muestras).",
                        samples.len()
                    ));
                }
            } else {
                return Err("El compositor no entregó muestras de la trayectoria.".into());
            }
            // Rest: the completion block owns the only teardown, no timer.
            crate::ui::diagnostics::pump(0.3);
            // An ordered-out panel has no visible pixels to capture.
            if msg_send![&panel, isVisible] {
                return Err("El contorno siguió visible después de la animación.".into());
            }
            let mut stale = false;
            for (_, key) in keys {
                let left: Obj = msg_send![&stroke,animationForKey:key];
                stale |= !left.is_null();
            }
            if stale {
                return Err("Quedó una animación del contorno sin terminar.".into());
            }
            if manager.liquid.until.is_none() {
                return Err("El contorno perdió su instante de reposo.".into());
            }
            manager.liquid.cancel();
            manager
                .liquid
                .settle(id as u32, second, second, || Some(first));
            manager.set_reduce_motion(true);
            manager.set_liquid_motion(true);
            manager
                .liquid
                .settle(id as u32, second, second, || Some(first));
            let final_frame: NSRect = msg_send![target, frame];
            if manager.liquid.outline.is_some() || final_frame != original {
                return Err(
                    "Reducir movimiento no canceló el efecto o el efecto movió la ventana.".into(),
                );
            }
            Ok(())
        }
    }
}
