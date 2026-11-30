//! Compositor-only elastic corners. Four small transparent surfaces, regardless
//! of display resolution; never snapshot a document or resize another process.
use super::*;
use crate::native::CgColor;
use objc2_foundation::ns_string;

const EDGE: f64 = 36.;
const DURATION: f64 = 0.24;

#[derive(Default)]
pub(super) struct Liquid {
    enabled: bool,
    generation: Option<std::rc::Rc<std::cell::Cell<u64>>>,
    until: Option<Instant>,
    corners: Option<[Corner; 4]>,
}
struct Corner {
    panel: Retained<AnyObject>,
    stroke: Retained<AnyObject>,
}
impl Corner {
    unsafe fn new(index: usize, primary: f64) -> Self {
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
            let x = if index & 1 == 0 { 1. } else { -EDGE - 1. };
            let y = if index & 2 == 0 { -EDGE - 1. } else { 1. };
            let _: () = msg_send![&stroke,setFrame:rect(x,y,2.*EDGE,2.*EDGE)];
            let _: () = msg_send![&stroke,setCornerRadius:12f64];
            let _: () = msg_send![&stroke,setBorderWidth:2f64];
            let _: () = msg_send![&stroke,setOpacity:0f32];
            let _: () = msg_send![layer,addSublayer:&*stroke];
            Self { panel, stroke }
        }
    }
    unsafe fn show(
        &self,
        id: u32,
        frame: NSRect,
        primary: f64,
        stretch: [f64; 2],
        tint: *const CgColor,
    ) {
        unsafe {
            let _: () = msg_send![&self.panel,setFrame:appkit(frame,primary), display:false];
            let _: () = msg_send![&self.stroke,setBorderColor:tint];
            let axes = [
                (ns_string!("transform.scale.x"), ns_string!("elastic.x")),
                (ns_string!("transform.scale.y"), ns_string!("elastic.y")),
            ];
            let one: Obj = msg_send![class!(NSNumber),numberWithDouble:1f64];
            for ((path, key), factor) in axes.into_iter().zip(stretch) {
                if (factor - 1.).abs() < 0.002 {
                    continue;
                }
                let scale: Obj = msg_send![class!(CASpringAnimation),animationWithKeyPath:path];
                let start: Obj = msg_send![class!(NSNumber),numberWithDouble:factor];
                let _: () = msg_send![scale,setFromValue:start];
                let _: () = msg_send![scale,setToValue:one];
                let _: () = msg_send![scale,setMass:1f64];
                let _: () = msg_send![scale,setStiffness:540f64];
                let _: () = msg_send![scale,setDamping:24f64];
                let _: () = msg_send![scale,setDuration:DURATION];
                let _: () = msg_send![&self.stroke,addAnimation:scale,forKey:key];
            }
            let fade: Obj =
                msg_send![class!(CABasicAnimation),animationWithKeyPath:ns_string!("opacity")];
            let zero: Obj = msg_send![class!(NSNumber),numberWithDouble:0f64];
            let _: () = msg_send![fade,setFromValue:one];
            let _: () = msg_send![fade,setToValue:zero];
            let _: () = msg_send![fade,setDuration:DURATION];
            let _: () = msg_send![&self.stroke,addAnimation:fade,forKey:ns_string!("fade")];
            let _: () = msg_send![&self.panel,orderWindow:1isize,relativeTo:id as isize];
        }
    }
}
impl Liquid {
    pub(super) fn configure(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.cancel();
            self.corners = None;
        }
    }
    pub(super) fn cancel(&mut self) {
        if self.until.take().is_none() {
            return;
        }
        if let Some(generation) = &self.generation {
            generation.set(generation.get().wrapping_add(1));
        }
        if let Some(corners) = &self.corners {
            unsafe {
                for c in corners {
                    let _: () = msg_send![&*c.panel,orderOut:ptr::null::<AnyObject>()];
                    let _: () = msg_send![&*c.stroke, removeAllAnimations];
                }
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
            || self.until.is_some_and(|until| until > Instant::now())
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
        unsafe {
            let corners = self
                .corners
                .get_or_insert_with(|| std::array::from_fn(|i| Corner::new(i, primary)));
            let accent: Obj = msg_send![class!(NSColor), controlAccentColor];
            let tint: *const CgColor = msg_send![accent, CGColor];
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction),setDisableActions:true];
            let generation = self.generation.get_or_insert_with(Default::default).clone();
            let stamp = generation.get().wrapping_add(1);
            generation.set(stamp);
            // The compositor finishes without a display link or a polling timer.
            // An interrupted batch must not hide a newer one using the same panels.
            let panels = corners.each_ref().map(|c| c.panel.clone());
            let completion = block2::RcBlock::new(move || {
                if generation.get() == stamp {
                    for panel in &panels {
                        let _: () = msg_send![panel,orderOut:ptr::null::<AnyObject>()];
                    }
                }
            });
            let _: () = msg_send![class!(CATransaction),setCompletionBlock:&*completion];
            // Signed movement of each individual edge: resizing one side
            // doesn't kick the opposite edge. A new window settles uniformly.
            let impulse = |delta: f64| (delta / 300.).clamp(-0.18, 0.18);
            let [left, top, right, bottom] = before.map_or([0.10; 4], |old| {
                [
                    impulse(old.origin.x - frame.origin.x),
                    impulse(old.origin.y - frame.origin.y),
                    impulse(frame.origin.x + frame.size.width - old.origin.x - old.size.width),
                    impulse(frame.origin.y + frame.size.height - old.origin.y - old.size.height),
                ]
            });
            for (index, corner) in corners.iter().enumerate() {
                let x = frame.origin.x
                    + if index & 1 == 0 {
                        0.
                    } else {
                        frame.size.width - EDGE
                    };
                let y = frame.origin.y
                    + if index & 2 == 0 {
                        0.
                    } else {
                        frame.size.height - EDGE
                    };
                corner.show(
                    id,
                    rect(x, y, EDGE, EDGE),
                    primary,
                    [
                        1. + if index & 1 == 0 { left } else { right },
                        1. + if index & 2 == 0 { top } else { bottom },
                    ],
                    tint,
                );
            }
            let _: () = msg_send![class!(CATransaction), commit];
            self.until = Some(Instant::now() + Duration::from_secs_f64(DURATION));
        }
    }
}

impl Manager {
    /// Native smoke on an owned window; no foreign AX reads, writes or focus.
    pub(crate) fn check_liquid_panel(target: &AnyObject) -> Result<(), String> {
        unsafe {
            let id: isize = msg_send![target, windowNumber];
            let original: NSRect = msg_send![target, frame];
            let frame = appkit(original, primary_height());
            let mut manager = Manager::default();
            manager.set_liquid_motion(true);
            manager.liquid.settle(id as u32, frame, frame, || None);
            let corners = manager
                .liquid
                .corners
                .as_ref()
                .ok_or("El efecto no creó sus esquinas.")?;
            for corner in corners {
                let visible: bool = msg_send![&corner.panel, isVisible];
                let passive: bool = msg_send![&corner.panel, ignoresMouseEvents];
                let anim: Obj = msg_send![&corner.stroke,animationForKey:ns_string!("elastic.y")];
                let size: NSRect = msg_send![&corner.panel, frame];
                if !visible
                    || !passive
                    || anim.is_null()
                    || size.size.width != EDGE
                    || size.size.height != EDGE
                {
                    return Err("La esquina elástica no es pasiva, acotada y animada.".into());
                }
            }
            crate::ui::diagnostics::pump(0.48);
            if corners
                .iter()
                .any(|corner| msg_send![&corner.panel, isVisible])
            {
                return Err("Una esquina siguió visible después de la animación.".into());
            }
            manager.liquid.settle(id as u32, frame, frame, || None);
            manager.set_reduce_motion(true);
            manager.set_liquid_motion(true);
            manager.liquid.settle(id as u32, frame, frame, || None);
            let final_frame: NSRect = msg_send![target, frame];
            if manager.liquid.corners.is_some() || final_frame != original {
                return Err(
                    "Reducir movimiento no canceló el efecto o el efecto movió la ventana.".into(),
                );
            }
            Ok(())
        }
    }
}
