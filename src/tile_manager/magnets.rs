//! Magnetic stops belong to a single native resize. Only a solved seam lights up.
use super::*;
use objc2_foundation::ns_string;

const GAP: f64 = 10.;
const ENTER: f64 = 16.;
const HOLD: f64 = 18.;
const LEAVE: f64 = 28.;
const LENGTH: f64 = 136.;
const WIDTH: f64 = 7.;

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
fn coordinate(point: NSPoint, i: usize) -> f64 {
    if i == 0 { point.x } else { point.y }
}

fn edge(frame: NSRect, i: usize, high: bool) -> f64 {
    let (low, len) = axis(frame, i);
    if high { low + len } else { low }
}

fn set_edge(frame: &mut NSRect, i: usize, high: bool, value: f64) {
    let (low, len) = if i == 0 {
        (&mut frame.origin.x, &mut frame.size.width)
    } else {
        (&mut frame.origin.y, &mut frame.size.height)
    };
    if high {
        *len = value - *low;
    } else {
        *len += *low - value;
        *low = value;
    }
}

#[derive(Clone, Copy)]
struct EdgeSpring {
    start: Instant,
    offset: f64,
    passed_peak: bool,
}

#[derive(Clone, Copy)]
struct EdgeMotion {
    high: bool,
    hand_offset: f64,
    contact: Option<Stop>,
    settled: bool,
    spring: Option<EdgeSpring>,
}

impl EdgeMotion {
    fn sample(
        &mut self,
        current: f64,
        target: f64,
        pull: Option<Pull>,
        now: Instant,
        animate: bool,
    ) -> f64 {
        let contact = pull.map(|p| p.stop);
        let settled = pull.is_some_and(|p| p.strength == 1.);
        if self.contact != contact || self.settled != settled {
            self.spring = (animate && (current - target).abs() >= 0.5).then_some(EdgeSpring {
                start: now,
                offset: (current - target).clamp(-LEAVE, LEAVE),
                passed_peak: false,
            });
        }
        self.contact = contact;
        self.settled = settled;
        if let Some(spring) = self.spring.as_mut().filter(|_| animate) {
            let mut t = now.duration_since(spring.start).as_secs_f64() / ELASTIC_SECONDS;
            if t < 1. {
                // A slow frame can skip the entire outward peak. Sample it
                // once inside its lobe, never after the final return starts.
                if !spring.passed_peak && (0.37..0.68).contains(&t) {
                    t = 0.37;
                    spring.passed_peak = true;
                }
                let offset = spring.offset;
                let values = [1., -0.14, 0.025, 0.];
                let (index, u) = if t < 0.37 {
                    (0, t / 0.37)
                } else if t < 0.68 {
                    (1, (t - 0.37) / 0.31)
                } else {
                    (2, (t - 0.68) / 0.32)
                };
                let ease = if index == 0 {
                    1. - (1. - u).powi(3)
                } else {
                    u * u * (3. - 2. * u)
                };
                return target
                    + offset * (values[index] + (values[index + 1] - values[index]) * ease);
            }
        }
        self.spring = None;
        target
    }
}

#[derive(Clone, Default)]
pub(super) struct Capture {
    from: Option<NSRect>,
    last_handle: [Option<bool>; 2],
    held: [Option<Pull>; 2],
    edges: [Option<EdgeMotion>; 2],
    edge_refused: bool,
    retry_edge: bool,
}
impl Capture {
    pub(super) fn clear(&mut self) {
        self.retry_edge = false;
        self.last_handle = [None; 2];
        self.held = [None; 2];
        for edge in self.edges.iter_mut().flatten() {
            edge.contact = None;
            edge.settled = false;
            edge.spring = None;
        }
    }

    pub(super) fn stop_edge_animation(&mut self) {
        self.retry_edge = false;
        for edge in self.edges.iter_mut().flatten() {
            edge.spring = None;
        }
    }

    pub(super) fn animating_edge(&self) -> bool {
        self.retry_edge
            || self
                .edges
                .iter()
                .flatten()
                .any(|edge| edge.spring.is_some())
    }

    pub(super) fn edge_active(&self) -> bool {
        !self.edge_refused
            && (self.retry_edge
                || self
                    .edges
                    .iter()
                    .flatten()
                    .any(|edge| edge.contact.is_some() || edge.spring.is_some()))
    }

    fn driven(&self, i: usize) -> bool {
        !self.edge_refused && self.edges[i].is_some()
    }

    fn departure(&self, i: usize) -> Option<f32> {
        let start = self.edges[i]?.spring?.start;
        Some((1. - start.elapsed().as_secs_f64() / ELASTIC_SECONDS).clamp(0., 1.) as f32)
    }

    pub(super) fn follows_pointer(&self) -> bool {
        self.edges.iter().any(Option::is_some)
    }

    fn hand_frame(&self, mut frame: NSRect, point: NSPoint) -> NSRect {
        for (i, state) in self.edges.iter().enumerate() {
            if let Some(state) = state {
                set_edge(
                    &mut frame,
                    i,
                    state.high,
                    coordinate(point, i) + state.hand_offset,
                );
            }
        }
        frame
    }

    pub(super) fn relinquish_edge(&mut self) {
        self.edge_refused = true;
        self.stop_edge_animation();
    }

    pub(super) fn missed_edge_step(&mut self, retrying: bool) {
        // The last spring sample (or a reduced-motion step) has no future
        // frame. Recompute from the current hand once on the display clock.
        if retrying {
            self.relinquish_edge();
        } else {
            self.retry_edge = true;
        }
    }

    pub(super) fn edge_frame(
        &mut self,
        start: (NSRect, NSPoint),
        native: NSRect,
        candidate: NSRect,
        pointer: NSPoint,
        now: Instant,
        animate: bool,
    ) -> Option<(NSRect, bool)> {
        let retrying = std::mem::take(&mut self.retry_edge);
        if self.edge_refused {
            return None;
        }
        let (start, origin) = start;
        let mut frame = native;
        for (i, held) in self.held.into_iter().enumerate() {
            // Only take a handle whose physical edge is the solved divider.
            // Mirrored outer handles and centred panes keep native ownership.
            let pull = held.filter(|p| p.move_high == p.stop.high);
            if self.edges[i].is_none()
                && let Some(p) = pull
            {
                let high = p.move_high;
                let hand_offset = edge(start, i, high) - coordinate(origin, i);
                if (hand_offset + coordinate(pointer, i) - edge(native, i, high)).abs() <= 3.
                    && (edge(candidate, i, !high) - edge(native, i, !high)).abs() <= 1.
                {
                    self.edges[i] = Some(EdgeMotion {
                        high,
                        hand_offset,
                        contact: None,
                        settled: false,
                        spring: None,
                    });
                }
            }
            if let Some(state) = &mut self.edges[i] {
                let pull = pull.filter(|p| p.move_high == state.high);
                let hand = coordinate(pointer, i) + state.hand_offset;
                let goal = pull.map_or(hand, |_| edge(candidate, i, state.high));
                let current = edge(native, i, state.high);
                if !retrying && pull.is_none() && state.contact.is_none() && state.spring.is_none()
                {
                    continue;
                }
                let value = state.sample(current, goal, pull, now, animate);
                set_edge(&mut frame, i, state.high, value);
            }
        }
        (frame.size.width >= 80. && frame.size.height >= 60.)
            .then_some((ax::integral_frame(frame), retrying))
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
        let frame = self.magnet.hand_frame(frame, point);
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
    let thickness = WIDTH;
    // AppKit quantizes panel origins. Pick the closest whole-point origin
    // so fractional thirds don't shift the filament by almost a point.
    let start = (seam - thickness / 2.).round();
    if i == 0 {
        rect(start, along, thickness, len)
    } else {
        rect(along, start, len, thickness)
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
    peak: f64,
    strength: f32,
    exit_level: Option<f32>,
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
                peak: 0.,
                strength: 1.,
                exit_level: None,
            }
        }
    }

    fn update(&mut self, i: usize, placement: Option<(NSRect, f64)>, strength: f32) {
        let (frame, peak) = placement.map_or((self.frame, self.peak), |(frame, anchor)| {
            let (along, len) = axis(frame, 1 - i);
            (frame, ((anchor - along) / len).clamp(0.16, 0.84))
        });
        if self.frame == frame && self.peak == peak && self.strength == strength {
            return;
        }
        unsafe {
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions:true];
            if self.frame.size != frame.size {
                let (_, len) = axis(frame, 1 - i);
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
        point: NSPoint,
        native: NSRect,
        rgb: [f64; 3],
        animated: bool,
    ) {
        // A stop owns a fixed guide. Only the edge follows the spring; when it
        // crosses the guide, the window occludes it rather than moving it.
        let mut tick = false;
        for (i, current) in drag.magnet.held.into_iter().enumerate() {
            let old = self.shown[i];
            let driven = drag.magnet.driven(i);
            let departure = if driven && current.is_none() {
                drag.magnet.departure(i)
            } else {
                None
            };
            if let Some(stop) = current
                .map(|p| p.stop)
                .or(old.filter(|_| departure.is_some()))
            {
                let entered = current.is_some()
                    && (old != Some(stop)
                        || self.glows[i]
                            .as_ref()
                            .is_some_and(|g| g.exit_level.is_some()));
                let placement = (old != Some(stop)).then(|| {
                    let (base, span) = axis(drag.area, i);
                    let anchor = coordinate(point, 1 - i);
                    (
                        glow_frame(i, stop.center(base, span), anchor, native),
                        anchor,
                    )
                });
                let glow = match (&mut self.glows[i], placement) {
                    (glow, Some((frame, _))) => {
                        glow.get_or_insert_with(|| Glow::new(i, frame, rgb))
                    }
                    (Some(glow), None) => glow,
                    (None, None) => continue,
                };
                let strength = if let Some(pull) = current {
                    glow.exit_level = None;
                    pull.strength as f32
                } else {
                    *glow.exit_level.get_or_insert(glow.strength) * departure.unwrap_or_default()
                };
                glow.update(i, placement, strength);
                self.shown[i] = Some(stop);
                if entered {
                    if old.is_some() {
                        glow.stop_elastic();
                    }
                    if animated {
                        glow.flash();
                    }
                    unsafe {
                        let _: () = msg_send![&*glow.panel,orderWindow:-1isize,relativeTo:isize::try_from(drag.id).unwrap()];
                    }
                    tick = true;
                }
            } else if old.is_some()
                && let Some(glow) = &mut self.glows[i]
            {
                glow.hide();
                glow.exit_level = None;
                self.shown[i] = None;
            }
        }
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
            let flash: Obj =
                msg_send![&g.bands[FLASH],animationForKey:ns_string!("amspace.magnetic.flash")];
            !flash.is_null()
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_edge_sample_keeps_one_peak_only_inside_the_release_interval() {
        let start = Instant::now();
        for offset in [-20., 20.] {
            let at = |ms| start + Duration::from_millis(ms);
            let mut edge = EdgeMotion {
                high: true,
                hand_offset: 0.,
                contact: Some(Stop {
                    high: true,
                    sixth: 3,
                }),
                settled: false,
                spring: None,
            };
            let target = 888.;
            let current = target + offset;
            assert_eq!(edge.sample(current, target, None, start, true), current);
            let mut expired = edge;
            let mut reduced = edge;
            let early = edge.sample(current, target, None, at(20), true);
            let peak = edge.sample(early, target, None, at(90), true);
            assert!((peak - target + offset * 0.14).abs() < 0.01);
            assert!((edge.sample(peak, target, None, at(100), true) - target).abs() < 1.);
            assert_eq!(edge.sample(peak, target, None, at(150), true), target);
            assert_eq!(expired.sample(current, target, None, at(200), true), target);
            assert_eq!(reduced.sample(current, target, None, at(90), false), target);
            assert!(edge.spring.is_none() && reduced.spring.is_none() && expired.spring.is_none());
        }
    }

    #[test]
    fn lost_last_edge_sample_gets_one_fresh_frame_and_cancels_cleanly() {
        let mut c = Capture::default();
        c.edges[0] = Some(EdgeMotion {
            high: true,
            hand_offset: 0.,
            contact: None,
            settled: false,
            spring: None,
        });
        let native = rect(0., 0., 500., 300.);
        let point = NSPoint::new(519., 100.);
        c.missed_edge_step(false);
        assert!(c.animating_edge() && c.edge_active());
        let mut cancelled = c.clone();
        cancelled.clear();
        assert!(!cancelled.animating_edge());
        let (next, retry) = c
            .edge_frame(
                (native, point),
                native,
                native,
                point,
                Instant::now(),
                false,
            )
            .unwrap();
        assert_eq!(next.size.width, 519.);
        assert!(retry && !c.animating_edge());
        c.missed_edge_step(retry);
        assert!(!c.animating_edge() && !c.edge_active());
        assert!(
            c.edge_frame(
                (native, point),
                native,
                native,
                point,
                Instant::now(),
                false
            )
            .is_none()
        );
    }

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
