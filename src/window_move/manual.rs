//! Foreground-only title drag with the user's enabled Mission Control arrows.
//! No event is posted for automatic rules, scenes or hidden windows.
use super::*;
use objc2_foundation::{NSPoint, NSProcessInfo};

unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(src: ax::Cf, key: u16, down: bool) -> ax::Cf;
    fn CGEventCreateMouseEvent(source: ax::Cf, kind: u32, p: NSPoint, button: u32) -> ax::Cf;
    fn CGEventSetLocation(event: ax::Cf, p: NSPoint);
    fn CGEventSetIntegerValueField(event: ax::Cf, field: u32, value: i64);
    fn CGEventSetFlags(event: ax::Cf, flags: u64);
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventPost(tap: u32, event: ax::Cf);
    fn CGWarpMouseCursorPosition(p: NSPoint) -> i32;
    fn CGPreflightPostEventAccess() -> bool;
}
const ARROWS: &str = "Activa Control + ← y Control + → en los atajos de Mission Control.";
const STOP: &str = "Traslado interrumpido. Comprueba el escritorio de la ventana.";
const TITLE: &str = "No se encontró una zona libre en la barra de título.";
const STUCK: &str = "La ventana no siguió el arrastre. No se cambió de escritorio.";
const FLAGS: u64 = 0x840000; // Control + numeric pad (arrows)
pub(super) fn required() -> bool {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    (v.majorVersion, v.minorVersion) >= (27, 3)
}
fn arrows() -> bool {
    type Read = unsafe extern "C" fn(i32, *mut u16, *mut u16, *mut u32) -> i32;
    type On = unsafe extern "C" fn(i32) -> bool;
    static API: OnceLock<Option<(Read, On)>> = OnceLock::new();
    let Some((read, on)) = API.get_or_init(|| unsafe {
        let a = libc::dlsym(libc::RTLD_DEFAULT, c"CGSGetSymbolicHotKeyValue".as_ptr());
        let b = libc::dlsym(libc::RTLD_DEFAULT, c"CGSIsSymbolicHotKeyEnabled".as_ptr());
        if a.is_null() || b.is_null() {
            return None;
        }
        Some((
            std::mem::transmute::<*mut libc::c_void, Read>(a),
            std::mem::transmute::<*mut libc::c_void, On>(b),
        ))
    }) else {
        return false;
    };
    [(79, 123), (81, 124)].into_iter().all(|(id, code)| unsafe {
        let (mut ch, mut key, mut flags) = (0, 0, 0);
        on(id)
            && read(id, &mut ch, &mut key, &mut flags) == 0
            && key == code
            && u64::from(flags) == FLAGS
    })
}
fn mouse(kind: u32, p: NSPoint) -> Option<ax::Owned> {
    unsafe {
        let e = ax::Owned::new(CGEventCreateMouseEvent(std::ptr::null(), kind, p, 0))?;
        CGEventSetFlags(e.0, 0);
        Some(e)
    }
}
fn drag_event(from: NSPoint, to: NSPoint) -> Option<ax::Owned> {
    let event = mouse(6, to)?;
    // Custom title bars may use NSEvent.deltaX to distinguish motion from a click.
    unsafe {
        CGEventSetIntegerValueField(event.0, 4, (to.x - from.x).round() as i64);
    }
    Some(event)
}
fn arrow(right: bool) -> Result<(), &'static str> {
    if !arrows() {
        return Err(crate::i18n::tr(ARROWS));
    }
    let key = if right { 124 } else { 123 };
    unsafe {
        let make = |down| {
            ax::Owned::new(CGEventCreateKeyboardEvent(std::ptr::null(), key, down))
                .ok_or(crate::i18n::tr(STOP))
        };
        // Leaving Control on the synthetic key-up latches it in the session
        // after the last return hop. Preserve the flags preceding this pair.
        let prior = CGEventSourceFlagsState(0);
        let down = make(true)?;
        let up = make(false)?;
        CGEventSetFlags(down.0, FLAGS);
        CGEventSetFlags(up.0, prior);
        CGEventPost(0, down.0);
        CGEventPost(0, up.0);
    }
    Ok(())
}

fn close(a: NSPoint, b: NSPoint) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) <= 2.
}
fn route(ids: &[u64], from: u64, to: u64) -> Option<Vec<u64>> {
    let a = ids.iter().position(|&id| id == from)?;
    let b = ids.iter().position(|&id| id == to)?;
    if a == b || a.abs_diff(b) > 8 {
        return None;
    }
    let mut r = ids[a.min(b)..=a.max(b)].to_vec();
    if b < a {
        r.reverse();
    }
    if ids.contains(&0)
        || ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != ids.len()
    {
        return None;
    }
    Some(r)
}
fn path(display: u32, from: u64, to: u64) -> Option<(Vec<u64>, bool)> {
    let ids = spaces::desktop_ids_for_display(display);
    let steps = route(&ids, from, to)?;
    let right = ids.iter().position(|&i| i == to)? > ids.iter().position(|&i| i == from)?;
    steps
        .windows(2)
        .all(|p| spaces::neighbor(p[0], right) == Some(p[1]))
        .then_some((steps, right))
}

fn crossing(visible: u64, from: u64, to: u64, seen: bool) -> Option<bool> {
    match visible {
        v if v == to => Some(true),
        v if v == from && !seen => Some(false),
        _ => None,
    }
}
// Keep the probes in the title strip and clear of traffic lights and edges.
// A narrow native title can lie entirely to the left of the central controls.
fn title_point(
    frame: NSRect,
    area: NSRect,
    mut hit: impl FnMut(NSPoint) -> bool,
) -> Option<NSPoint> {
    let width = frame.size.width;
    [0.5, 0.7, 0.35, 0.85, 0.55]
        .into_iter()
        .map(|f| width * f)
        .chain([110., width - 45., width - 32.])
        .map(|x| NSPoint::new((frame.origin.x + x).round(), frame.origin.y + 10.))
        .find(|p| {
            p.x >= frame.origin.x + 85.
                && p.x < frame.origin.x + width - 26.
                && p.x > area.origin.x + 25.
                && p.x < area.origin.x + area.size.width - 25.
                && p.y >= area.origin.y
                && p.y < area.origin.y + area.size.height - 20.
                && hit(*p)
        })
}

// A title label can accept a click without moving its window. Prefer
// empty chrome, then a confirmed strip above a wide label, then the
// native label for windows exposing no other safe target.
fn choose_title(
    frame: NSRect,
    area: NSRect,
    mut hit: impl FnMut(NSPoint) -> Option<ax::TitleHit>,
) -> Option<NSPoint> {
    let mut label = None;
    let clear = title_point(frame, area, |p| match hit(p) {
        Some(ax::TitleHit::Background) => true,
        Some(ax::TitleHit::Label) => {
            label.get_or_insert(p);
            false
        }
        None => false,
    });
    if clear.is_some() {
        return clear;
    }
    let label = label?;
    let above = NSPoint::new(label.x, frame.origin.y + 6.);
    if above.y >= area.origin.y && hit(above) == Some(ax::TitleHit::Background) {
        Some(above)
    } else {
        Some(label)
    }
}

// Keep the initial displacement below the mosaic gap, but clearly outside
// rounding tolerance. An unmoved window may need one further sample.
fn grip_path(point: NSPoint, left: bool) -> [NSPoint; 4] {
    let direction = if left { -1. } else { 1. };
    [0., 1., 2., 7.].map(|dx| NSPoint::new(point.x + direction * dx, point.y))
}
fn moved_frame(mut frame: NSRect, from: NSPoint, to: NSPoint) -> NSRect {
    frame.origin.x += to.x - from.x;
    frame
}

#[derive(Debug, PartialEq)]
enum GripAction {
    Wait,
    Extend(NSPoint),
    Held(NSPoint),
    Reject,
}

// Some custom bars start a native drag at the threshold instead of at
// mouse-down. Keep holding the same button and measure from that point.
fn observe_grip(
    frame: NSRect,
    actual: NSRect,
    start: NSPoint,
    threshold: NSPoint,
    cursor: NSPoint,
    elapsed: Duration,
) -> GripAction {
    if frame_matches(actual, moved_frame(frame, start, cursor)) {
        return GripAction::Held(start);
    }
    if cursor != threshold && frame_matches(actual, moved_frame(frame, threshold, cursor)) {
        return GripAction::Held(threshold);
    }
    if elapsed > Duration::from_millis(300) {
        return GripAction::Reject;
    }
    if cursor == threshold && actual == frame && elapsed >= Duration::from_millis(100) {
        return GripAction::Extend(NSPoint::new(cursor.x + threshold.x - start.x, cursor.y));
    }
    GripAction::Wait
}

fn take_arrival(
    placements: &mut Vec<KeyboardPlacement>,
    pid: i32,
    id: u32,
) -> Option<KeyboardPlacement> {
    let index = placements.iter().position(|p| p.pid == pid && p.id == id)?;
    Some(placements.remove(index))
}

#[derive(Debug)]
enum Phase {
    Preparing,
    Hovering,
    Gripping(usize),
    Extended(NSPoint),
    Crossing,
    Aligning,
    Released,
    Returning,
}
pub(super) struct Slide {
    pid: i32,
    id: u32,
    display: u32,
    steps: Vec<u64>,
    right: bool,
    stay: bool,
    original: NSPoint,
    restored: bool,
    grip: [NSPoint; 4],
    frame: NSRect,
    up: Option<ax::Owned>,
    phase: Phase,
    index: usize,
    since: Instant,
    settled: Option<Instant>,
    pub(super) veil: Option<veil::Veil>,
}
impl Drop for Slide {
    fn drop(&mut self) {
        // Quartz posts asynchronously. If cancelled in the very tick that
        // extended the drag, don't release at the previous sample. Never
        // wait on another position or restore a pointer the user took over.
        if matches!(self.phase, Phase::Extended(_)) {
            while self.since.elapsed() < Duration::from_millis(8)
                && tile_manager::pointer().is_some_and(|p| close(p, self.grip[3]))
            {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        self.release();
        if !self.restored && !matches!(self.phase, Phase::Preparing) {
            self.restore_cursor();
        }
    }
}
impl Slide {
    fn release(&mut self) {
        if let Some(e) = self.up.take() {
            unsafe {
                if let Some(p) = tile_manager::pointer() {
                    CGEventSetLocation(e.0, p);
                }
                CGEventPost(0, e.0)
            }
        }
    }
    fn expected_cursor(&self) -> NSPoint {
        if self.restored {
            return self.original;
        }
        match self.phase {
            Phase::Preparing => self.original,
            Phase::Gripping(i) => self.grip[i],
            Phase::Extended(p) => p,
            Phase::Crossing => self.grip[3],
            Phase::Hovering | Phase::Aligning | Phase::Released | Phase::Returning => self.grip[0],
        }
    }
    fn restore_cursor(&self) {
        if tile_manager::pointer().is_some_and(|p| close(p, self.expected_cursor())) {
            unsafe {
                CGWarpMouseCursorPosition(self.original);
            }
        }
    }
    pub(super) fn begin(
        pid: i32,
        id: u32,
        frame: NSRect,
        source: Workspace,
        to: u64,
        stay: bool,
        smooth: bool,
    ) -> Result<Self, &'static str> {
        let stop = crate::i18n::tr(STOP);
        let title = crate::i18n::tr(TITLE);
        if !arrows() {
            return Err(crate::i18n::tr(ARROWS));
        }
        let (steps, right) = path(source.0, source.1, to).ok_or(crate::i18n::tr(
            "El trayecto incluye una pantalla completa o ha cambiado el orden de los escritorios.",
        ))?;
        let area = tile_manager::area(source.0).ok_or(stop)?;
        let original = tile_manager::pointer().ok_or(stop)?;
        let point = choose_title(frame, area, |p| ax::title_hit(p, pid, id)).ok_or(title)?;
        let grip = grip_path(point, frame.origin.x > area.origin.x + 20.);
        Self::validate_press(pid, id, frame, source, point, original)?;
        let veil = if smooth {
            veil::Veil::begin(source.0, pid, id)
        } else {
            None
        };
        let mut slide = Self {
            veil,
            pid,
            id,
            display: source.0,
            steps,
            right,
            stay,
            original,
            restored: false,
            grip,
            frame,
            up: None,
            phase: Phase::Preparing,
            index: 0,
            since: Instant::now(),
            settled: None,
        };
        if slide.veil.is_none() {
            slide.hover()?;
        }
        Ok(slide)
    }
    fn hover(&mut self) -> Result<(), &'static str> {
        let hover = mouse(5, self.grip[0]).ok_or(crate::i18n::tr(STOP))?;
        if let Some(veil) = &self.veil {
            veil.hide_cursor();
        }
        unsafe {
            CGEventPost(0, hover.0);
        }
        self.phase = Phase::Hovering;
        self.since = Instant::now();
        // Keep the panel fully transparent and mouse-ignoring while the
        // app updates its hover controls. Fade only after the second AX test.
        if self.veil.as_ref().is_some_and(|v| !v.show()) {
            self.veil = None;
        }
        Ok(())
    }
    fn validate_press(
        pid: i32,
        id: u32,
        frame: NSRect,
        source: Workspace,
        point: NSPoint,
        original: NSPoint,
    ) -> Result<(), &'static str> {
        let stop = crate::i18n::tr(STOP);
        let front: i32 = unsafe {
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let app: Obj = msg_send![workspace, frontmostApplication];
            msg_send![app, processIdentifier]
        };
        if front != pid || ax::focused_id(pid) != Some(id) {
            return Err(crate::i18n::tr(
                "El foco cambió antes de enviar la ventana.",
            ));
        }
        if !ax::trusted() || !unsafe { CGPreflightPostEventAccess() } {
            return Err(crate::i18n::tr(
                "Concede Accesibilidad para usar los atajos de ventanas.",
            ));
        }
        if ws::owner_pid(id) != Some(pid)
            || spaces::window_space(id) != Some(source.1)
            || !spaces::visible_desktops().contains(&source)
            || ws::bounds(id) != Some(frame)
        {
            return Err(stop);
        }
        if ax::title_hit(point, pid, id).is_none() {
            return Err(crate::i18n::tr(TITLE));
        }
        if crate::focus::secure_input()
            || crate::desktop_mode::active()
            || crate::ui::geometry_barrier_pending()
        {
            return Err(stop);
        }
        if unsafe {
            let n: usize = msg_send![class!(NSEvent), pressedMouseButtons];
            n
        } != 0
            || !tile_manager::pointer().is_some_and(|p| close(p, original))
        {
            return Err(crate::i18n::tr(
                "Deja el ratón quieto y vuelve a pulsar el atajo.",
            ));
        }
        Ok(())
    }
    fn hop(&mut self, back: bool) -> Result<(), &'static str> {
        let next = if back { self.index - 1 } else { self.index + 1 };
        let right = self.right != back;
        if spaces::neighbor(self.steps[self.index], right) != Some(self.steps[next])
            || crate::ui::geometry_barrier_pending()
        {
            return Err(crate::i18n::tr(STOP));
        }
        // After release a navigation swipe can target the display without
        // another Control key pair. Never send a second request for a hop.
        if back && self.veil.is_some() {
            // The navigation gesture addresses the display explicitly. Once
            // the drag is over there is no reason to keep the cursor on the
            // title or to warp it a second time on return.
            if !self.restored {
                if !tile_manager::pointer().is_some_and(|p| close(p, self.grip[0])) {
                    return Err(crate::i18n::tr(STOP));
                }
                self.restored = unsafe { CGWarpMouseCursorPosition(self.original) } == 0;
                if self.restored
                    && let Some(v) = &self.veil
                {
                    v.show_cursor();
                }
            }
            crate::space_switch::swipe(right, self.display).ok_or(crate::i18n::tr(STOP))?;
        } else {
            arrow(right)?;
            if let Some(veil) = &mut self.veil {
                veil.posted_arrow();
            }
        }
        self.phase = if back {
            Phase::Returning
        } else {
            Phase::Crossing
        };
        self.since = Instant::now();
        self.settled = None;
        Ok(())
    }
    pub(super) fn step(
        &mut self,
        placements: &mut Vec<KeyboardPlacement>,
    ) -> Result<bool, &'static str> {
        let stop = crate::i18n::tr(STOP);
        let elapsed = self.since.elapsed();
        if self.veil.as_mut().is_some_and(veil::Veil::interrupted) {
            return Err(stop);
        }
        if self.veil.as_ref().is_some_and(veil::Veil::expired) {
            self.veil = None;
        }
        let target = *self.steps.last().unwrap();
        let visible = spaces::destination(target)
            .filter(|d| d.display == self.display)
            .ok_or(stop)?
            .current;
        if matches!(
            self.phase,
            Phase::Hovering
                | Phase::Gripping(_)
                | Phase::Extended(_)
                | Phase::Released
                | Phase::Aligning
        ) && elapsed < Duration::from_millis(35)
        {
            return Ok(false);
        }
        let cursor = tile_manager::pointer().ok_or(stop)?;
        let pressed: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        if std::env::var_os("AMSPACE_TRACE_TRANSFERS").is_some() {
            eprintln!(
                "phase {:?} visible {visible} membership {:?}",
                self.phase,
                spaces::window_space(self.id)
            );
        }
        let expected = self.expected_cursor();
        if elapsed > Duration::from_secs(2)
            || !ax::trusted()
            || crate::focus::secure_input()
            || crate::desktop_mode::active()
            || ws::owner_pid(self.id) != Some(self.pid)
            || !close(cursor, expected)
            || pressed != usize::from(self.up.is_some())
        {
            return Err(stop);
        }
        match self.phase {
            Phase::Preparing => {
                let capture = self.veil.as_ref().ok_or(stop)?.capture(elapsed);
                if capture == veil::Capture::Waiting {
                    return Ok(false);
                }
                if capture == veil::Capture::Unavailable {
                    self.veil = None;
                }
                // The user may have changed focus, window, layout or desktop
                // while ScreenCaptureKit was preparing the image.
                Self::validate_press(
                    self.pid,
                    self.id,
                    self.frame,
                    (self.display, self.steps[0]),
                    self.grip[0],
                    self.original,
                )?;
                self.hover()?;
            }
            Phase::Hovering => {
                // Some custom bars enable dragging on pointer entry. Hover can
                // also reveal controls, so repeat the hit test before pressing.
                let down = mouse(1, expected).ok_or(stop)?;
                let up = mouse(2, expected).ok_or(stop)?;
                Self::validate_press(
                    self.pid,
                    self.id,
                    self.frame,
                    (self.display, self.steps[0]),
                    expected,
                    expected,
                )?;
                self.up = Some(up);
                unsafe {
                    CGEventPost(0, down.0);
                }
                if self.veil.as_ref().is_some_and(|v| !v.pin()) {
                    self.veil = None;
                }
                self.phase = Phase::Gripping(0);
                self.since = Instant::now();
            }
            Phase::Gripping(_) | Phase::Extended(_) => {
                if visible != self.steps[0]
                    || spaces::window_space(self.id) != Some(visible)
                    || crate::ui::geometry_barrier_pending()
                {
                    return Err(stop);
                }
                let actual = ws::bounds(self.id).ok_or(stop)?;
                let (next, phase) = match self.phase {
                    Phase::Gripping(i) if i + 1 < self.grip.len() => {
                        if !frame_matches(actual, self.frame) {
                            return Err(stop);
                        }
                        (self.grip[i + 1], Phase::Gripping(i + 1))
                    }
                    _ => match observe_grip(
                        self.frame,
                        actual,
                        self.grip[0],
                        self.grip[3],
                        expected,
                        elapsed,
                    ) {
                        GripAction::Wait => return Ok(false),
                        GripAction::Reject => {
                            if std::env::var_os("AMSPACE_TRACE_TRANSFERS").is_some() {
                                eprintln!(
                                    "drag origin={:?} cursor={expected:?} actual={actual:?}",
                                    self.frame
                                );
                            }
                            return Err(crate::i18n::tr(STUCK));
                        }
                        GripAction::Extend(next) => (next, Phase::Extended(next)),
                        GripAction::Held(anchor) => {
                            // Align with the actual grab point after crossing.
                            self.grip[0] = anchor;
                            self.grip[3] = expected;
                            self.hop(false)?;
                            return Ok(false);
                        }
                    },
                };
                let drag = drag_event(expected, next).ok_or(stop)?;
                unsafe {
                    CGEventPost(0, drag.0);
                }
                self.phase = phase;
                self.since = Instant::now();
            }
            Phase::Crossing | Phase::Returning => {
                let back = matches!(self.phase, Phase::Returning);
                let next = if back { self.index - 1 } else { self.index + 1 };
                if !crossing(
                    visible,
                    self.steps[self.index],
                    self.steps[next],
                    self.settled.is_some(),
                )
                .ok_or(stop)?
                {
                    return Ok(false);
                }
                if back && spaces::window_space(self.id) != Some(target) {
                    return Err(stop);
                }
                if self.settled.get_or_insert_with(Instant::now).elapsed()
                    < Duration::from_millis(if self.veil.is_some() { 120 } else { 350 })
                {
                    return Ok(false);
                }
                self.index = next;
                if back && next == 0 {
                    return Ok(true);
                }
                if !back && visible == target {
                    let align = drag_event(expected, self.grip[0]).ok_or(stop)?;
                    unsafe {
                        CGEventPost(0, align.0);
                    }
                    self.phase = Phase::Aligning;
                    self.since = Instant::now();
                } else {
                    self.hop(back)?;
                }
            }
            Phase::Aligning => {
                if visible != target {
                    return Err(stop);
                }
                if elapsed < Duration::from_millis(80) {
                    return Ok(false);
                }
                self.release();
                self.phase = Phase::Released;
                self.since = Instant::now();
            }
            Phase::Released => {
                if visible != target {
                    return Err(stop);
                }
                if spaces::window_space(self.id) != Some(target)
                    || elapsed < Duration::from_millis(120)
                {
                    return Ok(false);
                }
                if !self.stay {
                    return Ok(true);
                }
                // Resize only this tile before returning. A hidden AX
                // write can pull the window back to the active Space.
                if let Some(tile) = take_arrival(placements, self.pid, self.id) {
                    let valid = || {
                        !crate::focus::secure_input()
                            && !crate::desktop_mode::active()
                            && !crate::ui::geometry_barrier_pending()
                            && !crate::tile_mouse::primary_button_down()
                            && ws::owner_pid(self.id) == Some(self.pid)
                            && ax::window_id(tile.element.0) == Some(self.id)
                            && spaces::window_space(self.id) == Some(target)
                            && spaces::visible_desktops().contains(&(self.display, target))
                    };
                    if !valid() || !ax::tileable(tile.element.0) {
                        return Err(stop);
                    }
                    if !ws::bounds(self.id).is_some_and(|r| frame_matches(r, tile.target)) {
                        ax::set_frame_while(tile.element.0, tile.target, valid);
                    }
                    self.since = Instant::now();
                    return Ok(false);
                }
                self.hop(true)?;
            }
        }
        Ok(false)
    }
}
fn wait(t: f64) {
    unsafe {
        let until: Obj = msg_send![class!(NSDate),dateWithTimeIntervalSinceNow:t];
        let run: Obj = msg_send![class!(NSRunLoop), currentRunLoop];
        let _: () = msg_send![run,runUntilDate:until];
    }
}
pub(super) fn check(pid: i32, id: u32, source: u64) -> Result<(), String> {
    wait(0.35);
    let display = spaces::destination(source).ok_or("missing source")?.display;
    let ids = spaces::desktop_ids_for_display(display);
    let target = if std::env::args().any(|a| a == "--left-fixture") {
        spaces::neighbor(source, false).ok_or("no left")?
    } else {
        ids.iter()
            .copied()
            .filter(|&v| v != source)
            .max_by_key(|&v| route(&ids, source, v).map_or(0, |r| r.len()))
            .ok_or("no target")?
    };
    eprintln!("Source {source} target {target} ids {ids:?}");
    let before = ws::bounds(id).ok_or("Sin marco inicial")?;
    let pointer = tile_manager::pointer().ok_or("Sin puntero")?;
    let control = || unsafe {
        CGEventSourceFlagsState(0) & 0x40000 != 0
            || CGEventSourceKeyState(0, 59)
            || CGEventSourceKeyState(0, 62)
    };
    if control() {
        return Err("Suelta Control antes de iniciar el diagnóstico.".into());
    }
    let stationary = std::env::args().any(|a| a == "--stationary-fixture");
    let cancel = std::env::args().any(|a| a == "--cancel-fixture");
    let suite =
        objc2_foundation::NSString::from_str(&format!("amspace.manual.{}", std::process::id()));
    let defaults: Retained<AnyObject> = unsafe {
        let d: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        msg_send![d,initWithSuiteName:&*suite]
    };
    let d = Retained::as_ptr(&defaults) as Obj;
    tile_manager::save(d, "tile.enabled", 0);
    let smooth = std::env::args().any(|a| a == "--smooth-fixture");
    tile_manager::save(d, veil::KEY, smooth as isize);
    let stay = !std::env::args().any(|a| a == "--follow-fixture");
    tile_manager::save(d, "shortcuts.stay", stay as isize);
    let result = (|| -> Result<(), String> {
        let index = ids
            .iter()
            .position(|&i| i == target)
            .ok_or("Destino no disponible")?;
        let mut pending = Pending::start_expected(
            &mut Manager::default(),
            d,
            Destination::Space(index),
            Some((pid, id)),
        )?;
        if !pending.background_windows.is_empty() {
            return Err("El diagnóstico no admite escrituras de fondo.".into());
        }
        if smooth {
            let start = Instant::now();
            while pending
                .slide
                .as_ref()
                .is_some_and(|s| matches!(s.phase, Phase::Preparing))
            {
                wait(0.05);
                if !matches!(pending.poll(), Progress::Waiting) {
                    return Err("Se interrumpió la preparación.".into());
                }
            }
            if !pending.slide.as_ref().is_some_and(|s| s.veil.is_some()) {
                return Err("Falta captura. Comprueba Grabación de pantalla.".into());
            }
            eprintln!("Capture ready {:?}", start.elapsed());
            wait(0.06);
            if !matches!(pending.poll(), Progress::Waiting)
                || !pending
                    .slide
                    .as_ref()
                    .is_some_and(|s| s.veil.is_some() && matches!(s.phase, Phase::Gripping(0)))
            {
                return Err("No se mostró la transición.".into());
            }
            eprintln!("Cover displayed");
        }
        if stationary {
            let mut extended = false;
            loop {
                wait(0.05);
                match pending.poll() {
                    Progress::Waiting => {
                        let slide = pending.slide.as_ref().ok_or("Falta el arrastre manual.")?;
                        match slide.phase {
                            Phase::Hovering | Phase::Gripping(_) => (),
                            Phase::Extended(_) => {
                                extended = true;
                                if cancel {
                                    return Ok(());
                                }
                            }
                            _ => return Err("Se ordenó un salto con la ventana inmóvil.".into()),
                        }
                    }
                    Progress::Failed(reason) if extended && reason == crate::i18n::tr(STUCK) => {
                        return Ok(());
                    }
                    other => return Err(format!("Ventana inmóvil: {other:?}")),
                }
            }
        }
        if cancel {
            wait(0.06);
            if !smooth
                && (crate::tile_mouse::primary_button_down()
                    || !matches!(pending.poll(), Progress::Waiting))
            {
                return Err("No se pudo validar la barra antes de pulsar.".into());
            }
            wait(0.06);
            if !crate::tile_mouse::primary_button_down() {
                return Err("No se observó la pulsación inicial.".into());
            }
            drop(pending);
            return Ok(());
        }
        loop {
            wait(pending.tick_interval());
            match pending.poll() {
                Progress::Waiting => (),
                Progress::Arrived if pending.arrived() => {
                    if smooth && !pending.covered() {
                        return Err("La transición no cubrió todo el recorrido.".into());
                    }
                    return Ok(());
                }
                other => return Err(format!("pending: {other:?}")),
            }
        }
    })();
    unsafe {
        let _: () = msg_send![&*defaults,removePersistentDomainForName:&*suite];
    }
    wait(0.3);
    let after = spaces::window_space(id);
    let back = spaces::visible_desktops().contains(&(display, source));
    eprintln!("Slide {result:?} original visible {back}, window {after:?}");
    if !back {
        let mut s = crate::space_switch::Switch::start(source)?;
        while matches!(s.step()?, crate::space_switch::Progress::Waiting) {
            wait(0.05)
        }
    }
    if control() {
        return Err("Control quedó pulsado al terminar el traslado.".into());
    }
    result?;
    let expected = if cancel || stationary { source } else { target };
    if after == Some(expected)
        && back == (stay || cancel || stationary)
        && ws::bounds(id).is_some_and(|r| frame_matches(r, before))
        && tile_manager::pointer().is_some_and(|p| close(p, pointer))
        && !crate::tile_mouse::primary_button_down()
        && spaces::window_space(id) == Some(expected)
        && spaces::visible_desktops().contains(&(display, source))
    {
        Ok(())
    } else {
        Err(format!(
            "Estado final inesperado. Space {after:?}, marco {:?}, botón pulsado {}",
            ws::bounds(id),
            crate::tile_mouse::primary_button_down()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn title_point_finds_narrow_native_regions_without_hitting_controls() {
        let area = rect(10., 41., 2540., 1334.);
        let frame = rect(1285., 41., 1265., 662.);
        assert_eq!(
            title_point(frame, area, |_| true),
            Some(NSPoint::new(1918., 51.))
        );
        assert_eq!(
            title_point(frame, area, |p| p.x < 1440.),
            Some(NSPoint::new(1395., 51.))
        );
        assert_eq!(
            title_point(frame, area, |p| p.x >= 2513.),
            Some(NSPoint::new(2518., 51.))
        );
        assert!(title_point(frame, area, |_| false).is_none());
        assert!(title_point(rect(10., 41., 100., 210.), area, |_| panic!()).is_none());
        assert!(title_point(rect(10., 29., 600., 300.), area, |_| panic!()).is_none());
        assert!(title_point(rect(10., 31., 600., 300.), area, |_| true).is_some());
    }

    #[test]
    fn free_title_area_takes_priority_over_text_without_guessing_on_controls() {
        use ax::TitleHit::{Background, Label};
        let area = rect(10., 41., 2540., 1334.);
        let frame = rect(1285., 41., 1265., 1334.);
        assert_eq!(
            choose_title(frame, area, |p| Some(if p.x < 2000. {
                Label
            } else {
                Background
            })),
            Some(NSPoint::new(2171., 51.))
        );
        assert_eq!(
            choose_title(frame, area, |p| Some(if p.y == 51. {
                Label
            } else {
                Background
            })),
            Some(NSPoint::new(1918., 47.))
        );
        assert_eq!(
            choose_title(frame, area, |p| (p.y == 51.).then_some(Label)),
            Some(NSPoint::new(1918., 51.))
        );
        assert_eq!(choose_title(frame, area, |_| None), None);
    }

    #[test]
    fn visible_arrival_consumes_only_the_transferred_tile_once() {
        let placement = |pid, id| KeyboardPlacement {
            pid,
            id,
            element: ax::application(std::process::id() as i32).unwrap(),
            target: rect(10., 41., 1265., 662.),
        };
        let mut frames = vec![placement(12, 5), placement(34, 5), placement(34, 6)];
        assert!(take_arrival(&mut frames, 12, 6).is_none());
        let target = take_arrival(&mut frames, 34, 5).unwrap();
        assert_eq!((target.pid, target.id), (34, 5));
        assert!(take_arrival(&mut frames, 34, 5).is_none());
        assert_eq!(
            frames.iter().map(|p| (p.pid, p.id)).collect::<Vec<_>>(),
            vec![(12, 5), (34, 6)]
        );
    }

    #[test]
    fn grip_requires_real_translation_in_the_requested_direction_and_same_size() {
        let frame = rect(1285., 41., 1265., 662.);
        let start = NSPoint::new(1918., 51.);
        for left in [false, true] {
            let path = grip_path(start, left);
            let sign = if left { -1. } else { 1. };
            assert_eq!(
                path.map(|p| p.x - start.x),
                [0., sign, 2. * sign, 7. * sign]
            );
            let target = moved_frame(frame, start, path[3]);
            for &p in &path[..3] {
                let partial = moved_frame(frame, start, p);
                assert!(frame_matches(partial, frame));
                assert!(!frame_matches(partial, target));
            }
            assert_eq!(moved_frame(target, path[3], start), frame);
            let mut resized = target;
            resized.size.width += 5.;
            assert!(!frame_matches(resized, target));
            assert!(!frame_matches(moved_frame(frame, path[3], start), target));
        }
    }

    #[test]
    fn delayed_title_drag_uses_the_threshold_as_its_anchor_in_both_directions() {
        let frame = rect(1285., 713., 1265., 662.);
        let start = NSPoint::new(1918., 723.);
        for left in [true, false] {
            let threshold = grip_path(start, left)[3];
            let observe = |actual, cursor, ms| {
                observe_grip(
                    frame,
                    actual,
                    start,
                    threshold,
                    cursor,
                    Duration::from_millis(ms),
                )
            };
            let moved = moved_frame(frame, start, threshold);
            assert_eq!(observe(moved, threshold, 55), GripAction::Held(start));
            assert_eq!(observe(frame, threshold, 55), GripAction::Wait);
            let GripAction::Extend(next) = observe(frame, threshold, 110) else {
                panic!("a stationary window should get one additional drag sample");
            };
            assert_eq!(next.x - threshold.x, threshold.x - start.x);
            assert_eq!(next.y, start.y);
            // A custom title can start moving after the first seven points.
            assert_eq!(observe(moved, next, 55), GripAction::Held(threshold));
            assert_eq!(moved_frame(moved, next, threshold), frame);
            // An ordinary window with delayed compositor feedback can also
            // report the full displacement. Its original anchor still applies.
            let full = moved_frame(frame, start, next);
            assert_eq!(observe(full, next, 55), GripAction::Held(start));
            assert_eq!(moved_frame(full, next, start), frame);
        }
    }

    #[test]
    fn stationary_or_unexpected_motion_never_authorizes_a_hop_or_repeated_extension() {
        let frame = rect(10., 41., 1265., 662.);
        let start = NSPoint::new(643., 51.);
        let first = grip_path(start, false)[3];
        let last = NSPoint::new(657., 51.);
        let observe = |actual, cursor, ms| {
            observe_grip(
                frame,
                actual,
                start,
                first,
                cursor,
                Duration::from_millis(ms),
            )
        };
        assert_eq!(observe(frame, first, 301), GripAction::Reject);
        assert_eq!(observe(frame, last, 110), GripAction::Wait);
        assert_eq!(observe(frame, last, 301), GripAction::Reject);
        for changed in [
            rect(9., 41., 1265., 662.),
            rect(10., 41., 1264., 662.),
            rect(17., 48., 1265., 662.),
            rect(17., 41., 1258., 662.),
        ] {
            for cursor in [first, last] {
                assert_eq!(observe(changed, cursor, 110), GripAction::Wait);
                assert_eq!(observe(changed, cursor, 301), GripAction::Reject);
            }
        }
    }

    #[test]
    fn routes_use_native_order_in_both_directions() {
        let ids = [95, 7, 48, 3];
        assert_eq!(route(&ids, 7, 3), Some(vec![7, 48, 3]));
        assert_eq!(route(&ids, 48, 95), Some(vec![48, 7, 95]));
        for (from, to) in [(7, 7), (1, 3), (7, 1)] {
            assert_eq!(route(&ids, from, to), None);
        }
        assert_eq!(route(&[1, 2, 1], 1, 2), None);
        assert_eq!(route(&[1, 0, 2], 1, 2), None);
        assert_eq!(route(&(1..=10).collect::<Vec<_>>(), 1, 10), None);
    }
    #[test]
    fn pending_hop_never_reposts_or_accepts_an_external_switch() {
        assert_eq!(crossing(3, 3, 7, false), Some(false));
        assert_eq!(crossing(7, 3, 7, false), Some(true));
        assert_eq!(crossing(3, 3, 7, true), None);
        for seen in [true, false] {
            assert_eq!(crossing(8, 3, 7, seen), None);
        }
    }
    #[test]
    fn pointer_drift_cancels_beyond_rounding_tolerance() {
        let start = NSPoint::new(-200., 55.);
        assert!(close(start, NSPoint::new(-201., 55.5)));
        assert!(!close(start, NSPoint::new(-197., 55.)));
        assert!(!close(start, NSPoint::new(-200., 52.)));
    }
}
