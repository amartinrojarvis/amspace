//! Magnetic stops belong to a single native resize. Only a solved seam lights up.
use super::*;
use objc2_foundation::ns_string;

const GAP: f64 = 10.;
const ENTER: f64 = 16.;
const HOLD: f64 = 18.;
const LEAVE: f64 = 28.;
const LENGTH: f64 = 136.;
const WIDTH: f64 = 10.;
const TRAVEL: f64 = ENTER;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Stop {
    high: bool,
    sixth: u8,
}
impl Stop {
    fn center(self, base: f64, span: f64) -> f64 {
        base + span * f64::from(self.sixth) / 6.
    }
    fn seam(self, low: f64, span: f64) -> f64 {
        if self.high {
            low + span + GAP / 2.
        } else {
            low - GAP / 2.
        }
    }
}
#[derive(Clone, Copy)]
struct Pull {
    stop: Stop,
    move_high: bool,
    correction: f64,
    offset: f64,
    strength: f64,
}

impl Pull {
    fn division(self, base: f64, span: f64) -> f64 {
        self.stop.center(base, span) + self.offset * (1. - self.strength)
    }
}
fn axis(r: NSRect, i: usize) -> (f64, f64) {
    if i == 0 {
        (r.origin.x, r.size.width)
    } else {
        (r.origin.y, r.size.height)
    }
}
fn pull(
    old: (f64, f64),
    new: (f64, f64),
    area: (f64, f64),
    held: Option<Stop>,
    continuous: bool,
    last_handle: &mut Option<bool>,
) -> Option<Pull> {
    let (a, span) = old;
    let (b, len) = new;
    let (base, total) = area;
    if !b.is_finite() || !len.is_finite() || len <= 0. || total <= GAP {
        return None;
    }
    let (dlo, dhi) = (b - a, b + len - a - span);
    let move_high = if dlo.abs().max(dhi.abs()) < 0.01 {
        // Returning exactly to the original split is still part of the gesture.
        // A perpendicular axis that never moved must not light up.
        (*last_handle)?
    } else {
        let high = dhi.abs() > dlo.abs();
        *last_handle = Some(high);
        high
    };
    let delta = if move_high { dhi } else { dlo };
    // Desktop::resize maps a screen-edge handle onto its opposite interior split.
    let mirrored = if move_high {
        (a + span - base - total).abs() < 3.
    } else {
        (a - base).abs() < 3.
    };
    let high = move_high != mirrored;
    let edge = if high { a + span } else { a };
    if (edge - base).abs() < 3. || (edge - base - total).abs() < 3. {
        return None;
    }
    let raw =
        edge + if mirrored { -delta } else { delta } + if high { GAP / 2. } else { -GAP / 2. };
    let retained = held.filter(|s| s.high == high && (s.center(base, total) - raw).abs() < LEAVE);
    let stop = retained.or_else(|| {
        let sixth = ((raw - base) / total * 6.).round().clamp(2., 4.) as u8;
        let stop = Stop { high, sixth };
        ((stop.center(base, total) - raw).abs() <= ENTER).then_some(stop)
    })?;
    let offset = raw - stop.center(base, total);
    // Let the divider catch back up to the hand with zero slope at the
    // endpoints of the release blend. An explicit grid stays discrete.
    let strength = if retained.is_some() && continuous && offset.abs() > HOLD {
        let t = (LEAVE - offset.abs()) / (LEAVE - HOLD);
        t * t * (3. - 2. * t)
    } else {
        1.
    };
    Some(Pull {
        stop,
        move_high,
        correction: if mirrored { offset } else { -offset },
        offset,
        strength,
    })
}
fn apply(mut r: NSRect, pulls: [Option<Pull>; 2]) -> NSRect {
    for (i, p) in pulls.into_iter().enumerate() {
        if let Some(p) = p {
            let delta = p.correction * p.strength;
            let (origin, span) = if i == 0 {
                (&mut r.origin.x, &mut r.size.width)
            } else {
                (&mut r.origin.y, &mut r.size.height)
            };
            if p.move_high {
                *span += delta;
            } else {
                *origin += delta;
                *span -= delta;
            }
        }
    }
    r
}
#[derive(Clone, Default)]
pub(super) struct Capture {
    from: Option<NSRect>,
    last_handle: [Option<bool>; 2],
    held: [Option<Pull>; 2],
}
impl Capture {
    pub(super) fn clear(&mut self) {
        self.last_handle = [None; 2];
        self.held = [None; 2];
    }
}
impl Drag {
    pub(super) fn resize_proposal(
        &mut self,
        frame: NSRect,
        point: NSPoint,
        workspace: Option<Workspace>,
        near_only: bool,
        magnetic: bool,
    ) -> Option<(Desktop, TileFrames)> {
        self.observe(frame, point, workspace);
        if !self.resized || workspace != Some(self.space) {
            return None;
        }
        let from = match self.magnet.from {
            Some(r) => r,
            None => {
                let r = self
                    .baseline
                    .frames(self.area, GAP)
                    .into_iter()
                    .find(|&(id, _)| id == self.id)?
                    .1;
                self.magnet.from = Some(r);
                r
            }
        };
        let native = if self.baseline.order.first() == Some(&self.id) {
            self.baseline
                .layout
                .primary_center_axis()
                .map_or(frame, |axis| {
                    centered_resize_request(
                        self.baseline.window_frame(self.id, from),
                        self.start,
                        self.point,
                        point,
                        frame,
                        axis,
                    )
                })
        } else {
            frame
        };
        let requested = self.baseline.slot_frame(self.id, native);
        let mut pulls = if magnetic {
            std::array::from_fn(|i| {
                pull(
                    axis(from, i),
                    axis(requested, i),
                    axis(self.area, i),
                    self.magnet.held[i].map(|p| p.stop),
                    self.baseline.grid.is_none(),
                    &mut self.magnet.last_handle[i],
                )
            })
        } else {
            [None; 2]
        };
        self.magnet.held = [None; 2];
        if near_only && pulls.iter().all(Option::is_none) {
            return None;
        }
        // The layout (including window minimums and any explicit grid) is
        // authoritative. Reject a pull on one axis without dropping the other.
        loop {
            let mut layout = self.baseline.clone();
            layout.resize(self.id, from, apply(requested, pulls), self.area, GAP);
            let frames = layout.window_frames(self.area, GAP);
            if frames.len() != layout.order.len() {
                return None;
            }
            if pulls.iter().all(Option::is_none) {
                return Some((layout, frames));
            }
            let slot = layout.slot_frame(self.id, frames.iter().find(|(id, _)| *id == self.id)?.1);
            let mut rejected = false;
            for (i, option) in pulls.iter_mut().enumerate() {
                if let Some(p) = option {
                    let (lo, len) = axis(slot, i);
                    let (base, span) = axis(self.area, i);
                    if (p.stop.seam(lo, len) - p.division(base, span)).abs() > 0.51 {
                        *option = None;
                        rejected = true;
                    }
                }
            }
            if !rejected {
                self.magnet.held = pulls;
                return Some((layout, frames));
            }
            if near_only && pulls.iter().all(Option::is_none) {
                return None;
            }
        }
    }
}

fn glow_frame(i: usize, seam: f64, anchor: f64, slot: NSRect) -> NSRect {
    let (cross, size) = axis(slot, 1 - i);
    let len = LENGTH.min(size).max(1.);
    let along = (anchor - len / 2.).clamp(cross, cross + (size - len).max(0.));
    // Transparent room for the spring on both sides; no pixels outside the
    // span of the tile along the seam.
    let thickness = WIDTH + 2. * TRAVEL;
    let start = seam - thickness / 2.;
    if i == 0 {
        rect(start, along, thickness, len)
    } else {
        rect(along, start, len, thickness)
    }
}

fn elastic_offsets(i: usize, from: f64) -> [f64; 4] {
    // WindowServer is y-down; a layer's translation in AppKit is y-up.
    let from = (if i == 0 { from } else { -from }).clamp(-TRAVEL, TRAVEL);
    [from, -0.14 * from, 0.025 * from, 0.]
}

fn elastic_axis(i: usize) -> &'static NSString {
    if i == 0 {
        ns_string!("transform.translation.x")
    } else {
        ns_string!("transform.translation.y")
    }
}

// Along the line: transparent tips, long shoulders, a brighter spot near the grab.
// Across it: a tint, a dark keyline for light backgrounds and a 2-point core.
const BAND_WIDTHS: [f64; 4] = [WIDTH, 4.5, 2., 6.];
const FLASH: usize = 3;
const ELASTIC_SECONDS: f64 = 0.15;

unsafe fn objects(items: &[Obj]) -> Obj {
    unsafe {
        msg_send![class!(NSArray),arrayWithObjects:items.as_ptr() as *const *const AnyObject,count:items.len()]
    }
}

unsafe fn numbers<const N: usize>(values: [f64; N]) -> Obj {
    unsafe {
        objects(&values.map(|value| -> Obj { msg_send![class!(NSNumber), numberWithDouble:value] }))
    }
}

struct Glow {
    panel: Retained<AnyObject>,
    stroke: Retained<AnyObject>,
    bands: [Retained<AnyObject>; 4],
    frame: NSRect,
    anchor: f64,
    peak: f64,
    strength: f32,
}

impl Glow {
    fn new(i: usize, frame: NSRect, rgb: [f64; 3]) -> Self {
        unsafe {
            let panel = new_overlay(frame, primary_height());
            let _: () = msg_send![&panel,setLevel:0isize];
            let _: () = msg_send![&panel,setCollectionBehavior:((1usize<<3)|(1<<6))];
            let root = alloc_view(
                class!(NSView),
                rect(0., 0., frame.size.width, frame.size.height),
            );
            let _: () = msg_send![&root,setAccessibilityHidden:true];
            let _: () = msg_send![&root,setWantsLayer:true];
            let layer: Obj = msg_send![&root, layer];
            let stroke: Retained<AnyObject> = msg_send![class!(CALayer), layer];
            let _: () = msg_send![layer,addSublayer:&*stroke];
            let tint = rgb.map(|c| c * 0.83 + 0.17);
            let shadow = rgb.map(|c| c * 0.16 + 0.04);
            let white = rgb.map(|c| c * 0.08 + 0.92);
            let bands = [
                (tint, [0., 0.15, 0.40, 0.15, 0.]),
                (shadow, [0., 0.32, 0.69, 0.32, 0.]),
                (white, [0., 0.72, 1., 0.72, 0.]),
                (tint, [0., 0.16, 0.82, 0.16, 0.]),
            ]
            .map(|([r, g, b], alpha)| {
                let band: Retained<AnyObject> = msg_send![class!(CAGradientLayer), layer];
                let colors = alpha.map(|a| {
                    let cg: *const crate::native::CgColor = msg_send![color(r, g, b, a), CGColor];
                    cg as Obj
                });
                let (start, end) = if i == 0 {
                    (NSPoint::new(0.5, 1.), NSPoint::new(0.5, 0.))
                } else {
                    (NSPoint::new(0., 0.5), NSPoint::new(1., 0.5))
                };
                let _: () = msg_send![&band,setStartPoint:start];
                let _: () = msg_send![&band,setEndPoint:end];
                let _: () = msg_send![&band,setColors:objects(&colors)];
                let _: () = msg_send![&*stroke,addSublayer:&*band];
                band
            });
            let _: () = msg_send![&bands[FLASH],setOpacity:0f32];
            let _: () = msg_send![&panel,setContentView:&*root];
            Self {
                panel,
                stroke,
                bands,
                frame: NSRect::ZERO,
                anchor: 0.,
                peak: 0.,
                strength: 1.,
            }
        }
    }

    fn place(&mut self, i: usize, frame: NSRect, strength: f32) {
        let (along, len) = axis(frame, 1 - i);
        let peak = ((self.anchor - along) / len).clamp(0.16, 0.84);
        if self.frame == frame && self.peak == peak && self.strength == strength {
            return;
        }
        unsafe {
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions:true];
            if self.frame.size != frame.size {
                let (w, h) = if i == 0 { (WIDTH, len) } else { (len, WIDTH) };
                let _: () = msg_send![&*self.stroke,setBounds:rect(0., 0., w, h)];
                let center = NSPoint::new(frame.size.width / 2., frame.size.height / 2.);
                let _: () = msg_send![&*self.stroke,setPosition:center];
                for (band, width) in self.bands.iter().zip(BAND_WIDTHS) {
                    let inset = (WIDTH - width) / 2.;
                    let band_frame = if i == 0 {
                        rect(inset, 0., width, len)
                    } else {
                        rect(0., inset, len, width)
                    };
                    let _: () = msg_send![&**band,setFrame:band_frame];
                }
            }
            if self.peak != peak {
                let stops = numbers([0., peak * 0.58, peak, peak + (1. - peak) * 0.42, 1.]);
                for band in &self.bands {
                    let _: () = msg_send![&**band,setLocations:stops];
                }
            }
            if self.strength != strength {
                let _: () = msg_send![&*self.stroke,setOpacity:strength];
            }
            if self.frame != frame {
                let _: () =
                    msg_send![&*self.panel,setFrame:appkit(frame,primary_height()),display:false];
            }
            let _: () = msg_send![class!(CATransaction), commit];
        }
        self.frame = frame;
        self.peak = peak;
        self.strength = strength;
    }

    fn spring(&self, i: usize, from: f64) {
        if from.abs() < 0.5 {
            // Still flash once if the incoming sample landed exactly on the tick.
            self.flash();
            return;
        }
        unsafe {
            let animation: Retained<AnyObject> =
                msg_send![class!(CAKeyframeAnimation), animationWithKeyPath:elastic_axis(i)];
            let values = numbers(elastic_offsets(i, from));
            let times = numbers([0., 0.37, 0.68, 1.]);
            let ease_out: Obj =
                msg_send![class!(CAMediaTimingFunction), functionWithName:ns_string!("easeOut")];
            let ease: Obj = msg_send![class!(CAMediaTimingFunction), functionWithName:ns_string!("easeInEaseOut")];
            let functions = [ease_out, ease, ease];
            let _: () = msg_send![&animation,setValues:values];
            let _: () = msg_send![&animation,setKeyTimes:times];
            let _: () = msg_send![&animation,setTimingFunctions:objects(&functions)];
            let _: () = msg_send![&animation,setDuration:ELASTIC_SECONDS];
            let _: () = msg_send![&*self.stroke,addAnimation:&*animation,forKey:ns_string!("amspace.magnetic.capture")];
        }
        self.flash();
    }

    fn flash(&self) {
        unsafe {
            let flash: Retained<AnyObject> =
                msg_send![class!(CABasicAnimation), animationWithKeyPath:ns_string!("opacity")];
            let bright: Obj = msg_send![class!(NSNumber), numberWithFloat:1f32];
            let dark: Obj = msg_send![class!(NSNumber), numberWithFloat:0f32];
            let ease: Obj =
                msg_send![class!(CAMediaTimingFunction), functionWithName:ns_string!("easeOut")];
            let _: () = msg_send![&flash,setFromValue:bright];
            let _: () = msg_send![&flash,setToValue:dark];
            let _: () = msg_send![&flash,setTimingFunction:ease];
            let _: () = msg_send![&flash,setDuration:ELASTIC_SECONDS];
            let _: () = msg_send![&self.bands[FLASH],addAnimation:&*flash,forKey:ns_string!("amspace.magnetic.flash")];
        }
    }

    fn stop_elastic(&self) {
        unsafe {
            let _: () = msg_send![&*self.stroke,removeAnimationForKey:ns_string!("amspace.magnetic.capture")];
            let _: () = msg_send![&self.bands[FLASH],removeAnimationForKey:ns_string!("amspace.magnetic.flash")];
        }
    }

    fn hide(&self) {
        self.stop_elastic();
        unsafe {
            let _: () = msg_send![&*self.panel,orderOut:ptr::null::<AnyObject>()];
        }
    }
}

#[derive(Default)]
pub(super) struct Feedback {
    glows: [Option<Glow>; 2],
    shown: [Option<Stop>; 2],
}
impl Feedback {
    pub(super) fn hide(&mut self) {
        for (i, mark) in self.shown.iter_mut().enumerate() {
            if mark.take().is_some()
                && let Some(glow) = &self.glows[i]
            {
                glow.hide();
            }
        }
    }
    pub(super) fn stop_elastic(&self) {
        for (i, glow) in self.glows.iter().enumerate() {
            if self.shown[i].is_some()
                && let Some(glow) = glow
            {
                glow.stop_elastic();
            }
        }
    }

    pub(super) fn update(
        &mut self,
        drag: &Drag,
        frames: &[(u32, NSRect)],
        point: NSPoint,
        rgb: [f64; 3],
        animated: bool,
    ) {
        let marks = drag.magnet.held.map(|p| p.map(|p| p.stop));
        if marks == [None; 2] {
            self.hide();
            return;
        }
        let Some((_, window)) = frames.iter().find(|(id, _)| *id == drag.id) else {
            self.hide();
            return;
        };
        let slot = drag.baseline.slot_frame(drag.id, *window);
        let mut tick = false;
        for (i, (old, current)) in self.shown.into_iter().zip(drag.magnet.held).enumerate() {
            if let Some(pull) = current {
                let stop = pull.stop;
                let (base, span) = axis(drag.area, i);
                let entered = old != Some(stop);
                let cursor = if i == 0 { point.y } else { point.x };
                let anchor = if entered {
                    cursor
                } else {
                    self.glows[i].as_ref().map_or(cursor, |g| g.anchor)
                };
                let frame = glow_frame(i, stop.center(base, span), anchor, slot);
                let glow = self.glows[i].get_or_insert_with(|| Glow::new(i, frame, rgb));
                glow.anchor = anchor;
                glow.place(i, frame, pull.strength as f32);
                if entered {
                    if old.is_some() {
                        glow.stop_elastic();
                    }
                    if animated {
                        glow.spring(i, pull.offset);
                    }
                    unsafe {
                        let _: () = msg_send![&*glow.panel,orderWindow:1isize,relativeTo:isize::try_from(drag.id).unwrap()];
                    }
                    tick = true;
                }
            } else if old.is_some()
                && let Some(glow) = &self.glows[i]
            {
                glow.hide();
            }
        }
        self.shown = marks;
        if tick {
            unsafe {
                // NSHapticFeedbackPatternAlignment / DrawCompleted. AppKit observes
                // user settings and may suppress the request on unsupported devices.
                let performer: Obj = msg_send![class!(NSHapticFeedbackManager), defaultPerformer];
                let _: () =
                    msg_send![performer,performFeedbackPattern:1isize,performanceTime:2usize];
            }
        }
    }
    pub(super) fn visible(&self, i: usize) -> bool {
        self.glows[i]
            .as_ref()
            .is_some_and(|g| unsafe { msg_send![&*g.panel, isVisible] })
    }

    pub(super) fn has_elastic(&self, i: usize) -> bool {
        self.glows[i].as_ref().is_some_and(|g| unsafe {
            let translation: Obj =
                msg_send![&*g.stroke,animationForKey:ns_string!("amspace.magnetic.capture")];
            let flash: Obj =
                msg_send![&g.bands[FLASH],animationForKey:ns_string!("amspace.magnetic.flash")];
            !translation.is_null() || !flash.is_null()
        })
    }

    pub(super) fn presented_flash(&self, i: usize) -> Option<f32> {
        let glow = self.glows[i].as_ref()?;
        unsafe {
            let layer: Obj = msg_send![&glow.bands[FLASH], presentationLayer];
            (!layer.is_null()).then(|| msg_send![layer, opacity])
        }
    }

    pub(super) fn panel(&self, i: usize) -> Option<&AnyObject> {
        self.glows[i].as_ref().map(|g| &*g.panel)
    }

    pub(super) fn presented_offset(&self, i: usize) -> Option<f64> {
        let glow = self.glows[i].as_ref()?;
        unsafe {
            let layer: Obj = msg_send![&*glow.stroke, presentationLayer];
            if layer.is_null() {
                return None;
            }
            let value: Obj = msg_send![layer,valueForKeyPath:elastic_axis(i)];
            let offset: f64 = msg_send![value, doubleValue];
            Some(if i == 0 { offset } else { -offset })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirds_and_half_pull_from_either_side_then_let_go() {
        let area = (-1400., 1200.);
        for high in [false, true] {
            for sixth in [2, 3, 4] {
                let stop = Stop { high, sixth };
                let seam = stop.center(area.0, area.1);
                let old = if high {
                    (area.0, 290.)
                } else {
                    (area.0 + 890., 310.)
                };
                let shape = |offset| {
                    if high {
                        (old.0, seam + offset - GAP / 2. - old.0)
                    } else {
                        let lo = seam + offset + GAP / 2.;
                        (lo, old.0 + old.1 - lo)
                    }
                };
                for sign in [-1., 1.] {
                    let raw = shape(15. * sign);
                    let caught = pull(old, raw, area, None).unwrap();
                    assert_eq!(caught.stop, stop);
                    let corrected = apply(rect(raw.0, 0., raw.1, 100.), [Some(caught), None]);
                    assert!(
                        (stop.seam(corrected.origin.x, corrected.size.width) - seam).abs() < 0.001
                    );
                    let retained = pull(old, shape(18. * sign), area, Some(stop)).unwrap();
                    assert_eq!(retained.division(area.0, area.1), seam);
                    let mut previous = 0.;
                    for distance in [20., 23., 26., 27.9] {
                        let raw = shape(distance * sign);
                        let p = pull(old, raw, area, Some(stop)).unwrap();
                        let r = apply(rect(raw.0, 0., raw.1, 100.), [Some(p), None]);
                        let eased = (stop.seam(r.origin.x, r.size.width) - seam) * sign;
                        assert!(eased > previous && eased < distance);
                        previous = eased;
                    }
                    assert!((previous - 28.).abs() < 0.12);
                    assert!(pull(old, shape(28. * sign), area, Some(stop)).is_none());
                    assert!(pull(old, shape(17. * sign), area, None).is_none());
                }
            }
        }
    }

    fn pull(
        old: (f64, f64),
        new: (f64, f64),
        area: (f64, f64),
        held: Option<Stop>,
    ) -> Option<Pull> {
        super::pull(old, new, area, held, true, &mut None)
    }

    #[test]
    fn exact_return_to_initial_half_magnetizes_only_the_axis_previously_moved() {
        let area = (0., 1200.);
        let from = (0., 595.);
        let mut handle = None;
        assert!(super::pull(from, from, area, None, true, &mut handle).is_none());
        assert!(super::pull(from, (0., 530.), area, None, true, &mut handle).is_none());
        let center = super::pull(from, from, area, None, true, &mut handle).unwrap();
        assert_eq!(
            center.stop,
            Stop {
                high: true,
                sixth: 3
            }
        );
        assert_eq!(center.correction, 0.);
    }

    #[test]
    fn outside_handle_reflects_to_inner_divider_and_corner_axes_are_independent() {
        let a = (-1200., 1200.);
        // Moving the left edge of the left tile right by 197 shrinks its right
        // edge by 197. A 3-point correction seats the opposite divider at 1/3.
        let outer = pull((a.0, 595.), (a.0 + 197., 398.), a, None).unwrap();
        assert!(outer.stop.high && !outer.move_high);
        assert_eq!(outer.correction, 3.);
        let y = pull((30., 445.), (30., 598.), (30., 900.), None).unwrap();
        assert_eq!(y.stop.sixth, 4);
        let corner = apply(rect(a.0 + 197., 30., 398., 598.), [Some(outer), Some(y)]);
        assert_eq!(corner, rect(a.0 + 200., 30., 395., 595.));
        assert!(pull((30., 900.), (30., 860.), (30., 900.), None).is_none());
    }

    #[test]
    fn actual_grid_and_window_minimum_decide_whether_to_signal() {
        use super::super::tests::test_drag;
        let area = rect(-900., 40., 1200., 900.);
        for (grid, minimum, expected) in [
            (None, 0., true),
            (Some((5, 8)), 0., false),
            (Some((12, 8)), 0., true),
            (None, 510., false),
        ] {
            let mut d = test_drag();
            d.baseline = Desktop::configured(Layout::Spiral, grid);
            d.baseline.reconcile_at(&[1, 2], area, GAP, None);
            if minimum > 0. {
                d.baseline.set_minimum_sizes(&HashMap::from([(
                    1,
                    objc2_foundation::NSSize::new(minimum, 90.),
                )]));
            }
            d.area = area;
            d.start = d
                .baseline
                .window_frames(area, GAP)
                .into_iter()
                .find(|(id, _)| *id == 1)
                .unwrap()
                .1;
            d.point = NSPoint::new(
                d.start.origin.x + d.start.size.width,
                d.start.origin.y + 120.,
            );
            let mut raw = d.start;
            raw.size.width = area.size.width / 3. - GAP / 2. + 4.;
            let point = NSPoint::new(raw.origin.x + raw.size.width, d.point.y);
            let (_, frames) = d
                .resize_proposal(raw, point, Some(d.space), false, true)
                .unwrap();
            let frame = frames.into_iter().find(|(id, _)| *id == 1).unwrap().1;
            assert_eq!(d.magnet.held[0].is_some(), expected, "{grid:?} {minimum}");
            if expected {
                assert!(
                    (frame.origin.x + frame.size.width + GAP / 2.
                        - (area.origin.x + area.size.width / 3.))
                        .abs()
                        < 0.51
                );
            }
            assert!(frame.size.width >= minimum);
        }
    }
}
