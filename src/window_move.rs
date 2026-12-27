//! Bounded, verified native transfers. No model commit precedes native arrival.
use crate::{
    accessibility as ax,
    native::*,
    spaces,
    tile_manager::{self, KeyboardPlacement, KeyboardTransfer, Manager, Workspace, overlap},
    window_server as ws,
};
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject},
    sel,
};
use objc2_foundation::NSRect;
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
mod dock;
mod keys;
mod manual;
mod single;
pub(crate) mod veil;

pub(crate) fn interactive_moves() -> bool {
    manual::required()
}
pub(crate) fn manual_moves_available() -> bool {
    interactive_moves() || space_moves_available()
}

/// Distinguishes a no-op reselection from a real failure so the caller can
/// still confirm the desktop with the soft frame.
pub const SAME_DESTINATION: &str = "La ventana ya está en ese destino.";
fn operation_class() -> Option<&'static AnyClass> {
    static LOAD: OnceLock<bool> = OnceLock::new();
    if !*LOAD.get_or_init(|| unsafe {
        !libc::dlopen(
            c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(),
            libc::RTLD_LAZY,
        )
        .is_null()
    }) {
        return None;
    }
    AnyClass::get(c"SLSBridgedMoveWindowsToManagedSpaceOperation")
}
pub fn space_moves_available() -> bool {
    if interactive_moves() {
        return false;
    }
    operation_class().is_some_and(|class| unsafe {
        msg_send![class,instancesRespondToSelector:sel!(initWithWindows:spaceID:)]
    }) && crate::sky_bridge::asynchronous_operation().is_some()
}
pub(crate) fn request(id: u32, space: u64) -> bool {
    if id == 0 || space == 0 {
        return false;
    }
    let Some(class) = operation_class().filter(|_| space_moves_available()) else {
        return false;
    };
    unsafe {
        let number: Obj = msg_send![class!(NSNumber),numberWithUnsignedInt:id];
        let windows: Obj = msg_send![class!(NSArray),arrayWithObject:number];
        let operation: Allocated<AnyObject> = msg_send![class, alloc];
        let operation: Option<Retained<AnyObject>> =
            msg_send![operation,initWithWindows:windows,spaceID:space];
        let Some(operation) = operation else {
            return false;
        };
        let Some(perform) = crate::sky_bridge::asynchronous_operation() else {
            return false;
        };
        if crate::ui::geometry_barrier_pending() || crate::desktop_mode::active() {
            return false;
        }
        crate::interaction_trace::mark(crate::interaction_trace::Stage::NativeRequest);
        let _ = perform(Retained::as_ptr(&operation) as Obj);
        if std::env::var_os("AMSPACE_TRACE_TRANSFERS").is_some() {
            eprintln!("bridge window={id} destination={space} submitted");
        }
        true
    }
}

pub(crate) fn park_diagnostic_fixture(pid: i32, id: u32, destination: u64) -> bool {
    ws::owner_pid(id) == Some(pid) && request(id, destination)
}

#[derive(Clone, Copy)]
pub enum Destination {
    Space(usize),
    // Native id, never a volatile index. The caller supplies the new window.
    Background(u64),
    Monitor(bool),
}
#[derive(Default)]
struct Confirmation {
    stable: u8,
    frame: Option<NSRect>,
}
impl Confirmation {
    fn same_frame(&self, frame: NSRect) -> bool {
        self.frame.is_some_and(|last| frame_matches(last, frame))
    }
    fn track_frame(&mut self, frame: NSRect) {
        if !self.same_frame(frame) {
            self.stable = 0;
            self.frame = Some(frame);
        }
    }
    fn observe(&mut self, matching: bool) -> bool {
        if matching {
            self.stable = self.stable.saturating_add(1);
        } else {
            self.stable = 0;
        }
        self.stable >= 2
    }
}
fn geometry_retry_due(attempts: u8, elapsed: Option<Duration>) -> bool {
    attempts < 2
        && (elapsed.is_none()
            || (attempts == 1 && elapsed.is_some_and(|t| t >= Duration::from_millis(120))))
}
fn buttons_down() -> bool {
    let n: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
    n != 0
}
fn current_sender(pid: i32, id: u32, source: Workspace) -> Option<ws::VisibleWindow> {
    let front: i32 = unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Obj = msg_send![workspace, frontmostApplication];
        if app.is_null() {
            return None;
        }
        msg_send![app, processIdentifier]
    };
    if front != pid
        || !ax::trusted()
        || crate::focus::secure_input()
        || crate::desktop_mode::active()
        || crate::ui::geometry_barrier_pending()
        || ax::focused_id(pid) != Some(id)
    {
        return None;
    }
    let window = ws::owned_visible_window(pid, id)?;
    (spaces::window_space(id) == Some(source.1)
        && spaces::visible_desktops().contains(&source)
        && !crate::ui::geometry_barrier_pending()
        && !buttons_down())
    .then_some(window)
}
fn current_document(pid: i32, id: u32, source: Workspace) -> Option<NSRect> {
    current_sender(pid, id, source)
        .filter(|w| w.normal_level)
        .map(|w| w.frame)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    DockFixture,
    DragFixture,
}
enum Journey {
    Dock(dock::Carry),
    Diagnostic(manual::Slide),
}
pub struct Pending {
    pub pid: i32,
    pub id: u32,
    pub element: ax::Owned,
    pub original: NSRect,
    pub plan: KeyboardTransfer,
    pub follow: bool,
    pub automatic: bool,
    started: Instant,
    last_monitor_write: Option<(Instant, NSRect)>,
    attempts: u8,
    confirmation: Confirmation,
    monitor: bool,
    first_poll: bool,
    journey: Option<Journey>,
    instant: bool,
    cover: Option<veil::Veil>,
    revealed: bool,
    background: Option<BackgroundPlacement>,
    background_windows: Vec<KeyboardPlacement>,
    configuration: TransferDisplays,
    pub(crate) cause: crate::interaction_trace::Token,
}
#[derive(Default)]
struct BackgroundPlacement {
    started: Option<Instant>,
    last_write: Option<Instant>,
    attempts: u8,
}
fn frame_matches(actual: NSRect, target: NSRect) -> bool {
    (actual.origin.x - target.origin.x).abs() <= 2.
        && (actual.origin.y - target.origin.y).abs() <= 2.
        && (actual.size.width - target.size.width).abs() <= 2.
        && (actual.size.height - target.size.height).abs() <= 2.
}
#[derive(Debug, PartialEq)]
enum MonitorStep {
    Wait,
    Ineligible,
    Write { frame: NSRect, position_only: bool },
    FinishResize(NSRect),
    Confirm(NSRect),
}

fn ineligible(window: ax::Cf) -> bool {
    ax::flag(window, "AXFullScreen")
        || ax::flag(window, "AXMinimized")
        || ax::flag(window, "AXModal")
}

/// An app may ignore AXPosition after accepting AXSize. A later move or
/// resize to any other frame is fresh input, not a failed transaction.
fn retryable_monitor_frame(before: NSRect, observed: NSRect, target: NSRect) -> bool {
    observed.origin == before.origin
        && (observed.size == before.size || observed.size == ax::integral_frame(target).size)
}

/// AppKit can clamp an expanding AX window to the *previous* display's
/// edge even after setting the size twice. Only this precise truncation
/// warrants a second transaction on a confirmed destination display.
fn clipped_to_source(frame: NSRect, target: NSRect, source: NSRect) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() <= 2.;
    let axis = |start: f64, size: f64, goal: f64, length: f64, old: f64, span: f64| {
        size + 2. < length
            && ((goal + length > old + span + 2.
                && close(start, goal)
                && close(start + size, old + span))
                || (goal < old - 2. && close(start + size, goal + length) && close(start, old)))
    };
    (close(frame.origin.x, target.origin.x)
        && close(frame.size.width, target.size.width)
        && axis(
            frame.origin.y,
            frame.size.height,
            target.origin.y,
            target.size.height,
            source.origin.y,
            source.size.height,
        ))
        || (close(frame.origin.y, target.origin.y)
            && close(frame.size.height, target.size.height)
            && axis(
                frame.origin.x,
                frame.size.width,
                target.origin.x,
                target.size.width,
                source.origin.x,
                source.size.width,
            ))
}

/// A Space may be shared by two displays. Membership alone never proves
/// arrival. Neither source may trigger a retry while the other is catching up.
fn monitor_step(
    frame: Option<NSRect>,
    accessible: Option<NSRect>,
    target: NSRect,
    screen: NSRect,
    in_space: bool,
    attempts: u8,
    elapsed: Option<Duration>,
) -> MonitorStep {
    let (Some(frame), Some(accessible)) = (frame, accessible) else {
        return MonitorStep::Wait;
    };
    if !frame_matches(frame, accessible) {
        return MonitorStep::Wait;
    }
    let on_screen = |r: NSRect| overlap(r, screen) > r.size.width * r.size.height * 0.5;
    let at_target = frame_matches(frame, target) && frame_matches(accessible, target);
    if on_screen(frame) && on_screen(accessible) && (at_target || attempts > 0) {
        // A native size constraint can leave the window wider than requested.
        // Never repeat the resize while Space membership is still catching up.
        if in_space {
            MonitorStep::Confirm(frame)
        } else {
            MonitorStep::Wait
        }
    } else if !frame_matches(frame, target)
        && !frame_matches(accessible, target)
        && geometry_retry_due(attempts, elapsed)
    {
        MonitorStep::Write {
            frame,
            position_only: attempts == 0
                && frame.size == accessible.size
                && frame.size == ax::integral_frame(target).size,
        }
    } else {
        MonitorStep::Wait
    }
}

fn visible_pair(visible: &[Workspace], source: Workspace, destination: Workspace) -> bool {
    visible.contains(&source) && visible.contains(&destination)
}
fn hidden_destination(inventory: Option<spaces::DesktopInventory>, destination: Workspace) -> bool {
    inventory.is_some_and(|s| {
        s.is_hidden(destination.1)
            && s.normal
                .iter()
                .any(|&(display, _)| display == destination.0)
    })
}

fn same_transfer_screens(
    expected: &[ScreenGeometry],
    current: &[ScreenGeometry],
    source: u32,
    destination: u32,
) -> bool {
    fn unique(screens: &[ScreenGeometry], id: u32) -> Option<&ScreenGeometry> {
        let mut rows = screens.iter().filter(|s| s.id == id);
        let first = rows.next()?;
        (id != 0 && rows.next().is_none()).then_some(first)
    }
    let unchanged =
        |id| unique(expected, id).is_some_and(|before| unique(current, id) == Some(before));
    unchanged(source) && (source == destination || unchanged(destination))
}
impl BackgroundPlacement {
    /// No activation or Space selection: AX can resize normal hidden windows.
    /// Refusing apps fall back to ordinary reconciliation on entry.
    fn step(&mut self, destination: Workspace, frames: &[KeyboardPlacement]) -> bool {
        let now = Instant::now();
        let started = *self.started.get_or_insert(now);
        if frames.is_empty()
            || now.duration_since(started) >= Duration::from_millis(600)
            || !hidden_destination(spaces::desktop_inventory(), destination)
        {
            return true;
        }
        let write = geometry_retry_due(
            self.attempts,
            self.last_write.map(|last| now.duration_since(last)),
        );
        let mut settled = true;
        for placement in frames {
            let KeyboardPlacement {
                pid,
                id,
                element,
                target,
            } = placement;
            if started.elapsed() >= Duration::from_millis(600) {
                return true;
            }
            // Hidden apps may omit windows from AXWindows. Retain references
            // before moving, but revalidate native owner, ID and Space each time.
            if ws::transfer_owner_pid(*id) != Some(*pid) {
                continue;
            }
            if spaces::window_space(*id) != Some(destination.1) {
                continue;
            }
            if ax::window_id(element.0) != Some(*id) {
                continue;
            }
            let Some((p, s)) = ax::tileable_geometry(element.0) else {
                continue;
            };
            if !frame_matches(NSRect::new(p, s), *target) {
                settled = false;
                if write
                    && spaces::window_space(*id) == Some(destination.1)
                    && hidden_destination(spaces::desktop_inventory(), destination)
                    && ws::transfer_owner_pid(*id) == Some(*pid)
                {
                    crate::desktop_mode::refresh();
                    ax::set_frame_while(
                        element.0,
                        *target,
                        tile_manager::placement_guard(|| {
                            buttons_down()
                                || crate::focus::secure_input()
                                || started.elapsed() >= Duration::from_millis(600)
                        }),
                    );
                }
            }
        }
        if write {
            self.attempts += 1;
            self.last_write = Some(Instant::now());
        }
        settled
    }
}
#[derive(Debug, PartialEq)]
pub enum Progress {
    Waiting,
    Arrived,
    Failed(&'static str),
}
/// AppKit uses the primary display's bottom-left origin. Both AX areas
/// must come from the same observation, even if neither screen is primary.
struct TransferDisplays {
    rows: Vec<ScreenGeometry>,
    primary: u32,
}
impl TransferDisplays {
    fn read() -> Self {
        Self {
            rows: screen_configuration(),
            primary: spaces::primary_display(),
        }
    }
    fn height(&self) -> Option<f64> {
        let mut main = self.rows.iter().filter(|s| s.id == self.primary);
        let height = main.next()?.frame.size.height;
        (self.primary != 0 && main.next().is_none() && height.is_finite() && height > 0.)
            .then_some(height)
    }
    fn workspace(&self, key: Workspace) -> Option<(Workspace, NSRect)> {
        let screen = self.rows.iter().find(|s| s.id == key.0)?;
        Some((
            key,
            tile_manager::usable_area(screen.visible, self.height()?)?,
        ))
    }
    fn matches(&self, current: &Self, source: u32, destination: u32) -> bool {
        self.primary == current.primary
            && self.height().is_some_and(|h| current.height() == Some(h))
            && same_transfer_screens(&self.rows, &current.rows, source, destination)
    }
}
fn transfer_screens(configuration: &[ScreenGeometry], primary: u32) -> Option<Vec<(u32, NSRect)>> {
    let height = configuration
        .iter()
        .find(|s| s.id == primary)?
        .frame
        .size
        .height;
    let mut result = Vec::with_capacity(configuration.len());
    for screen in configuration {
        let r = crate::tiling::ax_screen_rect(screen.frame, height);
        if screen.id == 0
            || !screen.scale.is_finite()
            || screen.scale <= 0.
            || !r.origin.x.is_finite()
            || !r.origin.y.is_finite()
            || !(r.size.width > 0.
                && r.size.height > 0.
                && r.size.width.is_finite()
                && r.size.height.is_finite())
            || result.iter().any(|&(id, _)| id == screen.id)
        {
            return None;
        }
        result.push((screen.id, r));
    }
    Some(result)
}

fn source_workspace(
    native: u64,
    frame: NSRect,
    screens: &[(u32, NSRect)],
    visible: &[Workspace],
) -> Option<Workspace> {
    let active: Vec<_> = screens
        .iter()
        .filter_map(|&(display, area)| {
            let key = (display, native);
            visible.contains(&key).then_some((key, area))
        })
        .collect();
    tile_manager::workspace_at_frame(native, frame, &active)
}

pub fn neighbor(source: u32, right: bool, screens: &[(u32, NSRect)]) -> Option<u32> {
    let from = screens.iter().find(|(id, _)| *id == source)?.1;
    // Use physical edges. A narrower monitor directly above the source can
    // have a centre far to its left without being a horizontal neighbour.
    let rank = |r: NSRect| {
        let gap = if right {
            r.origin.x - (from.origin.x + from.size.width)
        } else {
            from.origin.x - (r.origin.x + r.size.width)
        };
        let vertical_overlap = (from.origin.y + from.size.height).min(r.origin.y + r.size.height)
            - from.origin.y.max(r.origin.y);
        let offset =
            (from.origin.y + from.size.height * 0.5 - r.origin.y - r.size.height * 0.5).abs();
        (gap >= 0.).then_some((vertical_overlap <= 0., gap, offset))
    };
    screens
        .iter()
        .filter(|(id, _)| *id != source)
        .filter_map(|&(id, r)| Some((id, rank(r)?)))
        .min_by(|(aid, a), (bid, b)| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| aid.cmp(bid))
        })
        .map(|(id, _)| id)
}
impl Pending {
    pub fn start(
        manager: &mut Manager,
        defaults: Obj,
        destination: Destination,
    ) -> Result<Self, &'static str> {
        Self::start_expected(manager, defaults, destination, None)
    }
    pub(crate) fn start_expected(
        manager: &mut Manager,
        defaults: Obj,
        destination: Destination,
        expected: Option<(i32, u32)>,
    ) -> Result<Self, &'static str> {
        Self::start_with(manager, defaults, destination, expected, Mode::Normal)
    }
    fn start_with(
        manager: &mut Manager,
        defaults: Obj,
        destination: Destination,
        expected: Option<(i32, u32)>,
        mode: Mode,
    ) -> Result<Self, &'static str> {
        if !ax::trusted() {
            return Err(crate::i18n::tr(
                "Concede Accesibilidad para usar los atajos de ventanas.",
            ));
        }
        if crate::focus::secure_input() || crate::desktop_mode::active() {
            return Err(crate::i18n::tr(
                "El traslado está en pausa en este contexto.",
            ));
        }
        let automatic = matches!(destination, Destination::Background(_));
        let (pid, id, element, (position, size)) = if automatic {
            let (pid, id) = expected.ok_or(SAME_DESTINATION)?;
            let buttons: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
            if buttons != 0
                || pid <= 0
                || pid == std::process::id() as i32
                || ws::owned_visible_frame(pid, id).is_none()
            {
                return Err(SAME_DESTINATION);
            }
            let element = ax::window_for_id(pid, id).ok_or(SAME_DESTINATION)?;
            let geometry = ax::tileable_geometry(element.0).ok_or(SAME_DESTINATION)?;
            (pid, id, element, geometry)
        } else {
            unsafe {
                let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
                if buttons != 0 {
                    return Err(crate::i18n::tr(
                        "Suelta el ratón antes de trasladar una ventana.",
                    ));
                }
                let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
                let app: Obj = msg_send![workspace, frontmostApplication];
                if app.is_null() {
                    return Err(crate::i18n::tr("No hay una ventana activa."));
                }
                let pid: i32 = msg_send![app, processIdentifier];
                if pid <= 0 || pid == std::process::id() as i32 || ax::focus_is_protected(pid) {
                    return Err(crate::i18n::tr(
                        "Selecciona una ventana normal de otra aplicación.",
                    ));
                }
                let element =
                    ax::focused_window(pid).ok_or(crate::i18n::tr("No hay una ventana activa."))?;
                let id = ax::window_id(element.0)
                    .ok_or(crate::i18n::tr("La ventana activa ya no está disponible."))?;
                if expected.is_some_and(|key| key != (pid, id)) {
                    return Err(crate::i18n::tr("Esta ventana no admite traslados."));
                }
                let geometry = ax::movable_geometry(element.0)
                    .ok_or(crate::i18n::tr("Esta ventana no admite traslados."))?;
                (pid, id, element, geometry)
            }
        };
        let fixed = !automatic && !ax::resizable(element.0);
        if fixed && matches!(destination, Destination::Monitor(_)) {
            return Err(crate::i18n::tr("Esta ventana no admite traslados."));
        }
        let ax_frame = NSRect::new(position, size);
        let visible_window = ws::owned_visible_window(pid, id).ok_or(crate::i18n::tr(
            "WindowServer no puede confirmar la ventana activa.",
        ))?;
        if matches!(destination, Destination::Space(_))
            && mode != Mode::DragFixture
            && interactive_moves()
            && !visible_window.normal_level
        {
            return Err(crate::i18n::tr(
                "Selecciona una ventana normal de otra aplicación.",
            ));
        }
        let original = visible_window.frame;
        if (ax_frame.origin.x - original.origin.x).abs() > 4.
            || (ax_frame.origin.y - original.origin.y).abs() > 4.
            || (ax_frame.size.width - original.size.width).abs() > 4.
            || (ax_frame.size.height - original.size.height).abs() > 4.
        {
            return Err(crate::i18n::tr(
                "Espera a que la ventana termine de moverse antes de trasladarla.",
            ));
        }
        let native = spaces::window_space(id).ok_or(crate::i18n::tr(
            "La ventana está fijada a varios escritorios o no tiene un destino inequívoco.",
        ))?;
        let configuration = TransferDisplays::read();
        let screens = transfer_screens(&configuration.rows, configuration.primary)
            .ok_or(crate::i18n::tr("La pantalla de origen no está disponible."))?;
        let visible = spaces::visible_desktops();
        let source = source_workspace(native, original, &screens, &visible).ok_or(
            crate::i18n::tr("La ubicación de la ventana está cambiando; espera un instante."),
        )?;
        let source_display = source.0;
        let (destination, monitor) = match destination {
            Destination::Background(target) => {
                if !spaces::desktop_ids_for_display(source_display).contains(&target)
                    || visible.iter().any(|&(_, s)| s == target)
                {
                    return Err(SAME_DESTINATION);
                }
                ((source_display, target), false)
            }
            Destination::Space(index) => {
                let target = *spaces::desktop_ids_for_display(source_display)
                    .get(index)
                    .ok_or(crate::i18n::tr(
                        "Ese escritorio no existe en la pantalla de la ventana activa.",
                    ))?;
                ((source_display, target), false)
            }
            Destination::Monitor(right) => {
                let target = neighbor(source_display, right, &screens)
                    .ok_or(crate::i18n::tr("No hay otra pantalla en esa dirección."))?;
                let space = visible
                    .iter()
                    .copied()
                    .find(|(id, _)| *id == target)
                    .ok_or(crate::i18n::tr(
                        "La pantalla de destino no muestra un escritorio normal.",
                    ))?
                    .1;
                ((target, space), true)
            }
        };
        if destination == source {
            return Err(crate::i18n::tr(SAME_DESTINATION));
        }
        let interactive = destination.1 != source.1 && interactive_moves() && !automatic;
        if destination.1 != source.1 && !interactive && !space_moves_available() {
            return Err(crate::i18n::tr(
                "Esta versión de macOS no ofrece el traslado seguro entre escritorios.",
            ));
        }
        let (plan, mut background_windows) = manager.prepare_keyboard_transfer(
            defaults,
            (pid, id, &element),
            configuration.workspace(source).ok_or(crate::i18n::tr(
                "La pantalla de origen ya no está disponible.",
            ))?,
            configuration.workspace(destination).ok_or(crate::i18n::tr(
                "La pantalla de destino ya no está disponible.",
            ))?,
            original,
            fixed,
        )?;
        if automatic
            && (spaces::window_space(id) != Some(source.1)
                || ws::owned_visible_frame(pid, id).is_none()
                || ax::window_id(element.0) != Some(id)
                || crate::focus::secure_input()
                || crate::desktop_mode::active()
                || !spaces::desktop_ids_for_display(source_display).contains(&destination.1)
                || !spaces::desktop_inventory().is_some_and(|inventory| {
                    inventory.is_hidden(destination.1) && inventory.normal.contains(&source)
                })
                || buttons_down())
        {
            return Err(SAME_DESTINATION);
        }
        if (monitor || !interactive) && !automatic && current_sender(pid, id, source).is_none() {
            return Err(crate::i18n::tr(manual::STOP));
        }
        if crate::ui::geometry_barrier_pending()
            || !configuration.matches(&TransferDisplays::read(), source.0, destination.0)
        {
            return Err(crate::i18n::tr("El destino ya no está disponible."));
        }
        let follow =
            !automatic && !monitor && tile_manager::pref_or(defaults, "shortcuts.stay", 1) == 0;
        let mut journey = None;
        let mut instant = false;
        if interactive && !monitor {
            let smooth = tile_manager::pref(defaults, veil::KEY) == 1;
            // Keep the old physical drag confined to its explicit regression
            // harness. A refused keyboard move must never take the pointer.
            if mode == Mode::DragFixture {
                journey = Some(Journey::Diagnostic(manual::Slide::begin(
                    pid,
                    id,
                    original,
                    source,
                    destination.1,
                    !follow,
                    smooth,
                )?));
            } else if mode == Mode::Normal
                && !follow
                && single::try_send(pid, id, source, destination.1)?
            {
                background_windows.clear();
                instant = true;
            } else {
                journey = Some(Journey::Dock(dock::Carry::begin(
                    pid,
                    id,
                    original,
                    source,
                    destination.1,
                    !follow,
                    smooth,
                )?));
            }
        }
        if destination.1 != source.1 && !interactive && !request(id, destination.1) {
            return Err("macOS no ha aceptado la solicitud de traslado.");
        }
        Ok(Self {
            pid,
            id,
            element,
            original,
            plan,
            automatic,
            follow: follow && journey.is_none(),
            journey,
            instant,
            cover: None,
            revealed: false,
            started: Instant::now(),
            last_monitor_write: None,
            attempts: 0,
            confirmation: Confirmation::default(),
            monitor,
            first_poll: true,
            background: None,
            background_windows,
            configuration,
            cause: crate::interaction_trace::Token::current(),
        })
    }
    fn configuration_matches(&self) -> bool {
        self.configuration.matches(
            &TransferDisplays::read(),
            self.plan.source.0,
            self.plan.destination.0,
        )
    }
    pub(crate) fn tick_interval(&self) -> f64 {
        // A temporary faster tick during a keyboard transfer only.
        match &self.journey {
            Some(Journey::Diagnostic(slide)) if slide.veil.is_none() => 0.050,
            Some(Journey::Dock(_)) => 0.012,
            None if self.cover.is_some() => 0.012,
            // Let AppKit finish dispatching the shortcut, without waiting a
            // full frame before the first move. Never spin on a missing read.
            None if self.monitor && self.first_poll => 0.001,
            None if self.monitor && self.started.elapsed() < Duration::from_millis(120) => 0.016,
            None if !self.instant => 0.050,
            _ => 0.020,
        }
    }
    fn diagnostic(&self) -> Option<&manual::Slide> {
        match &self.journey {
            Some(Journey::Diagnostic(slide)) => Some(slide),
            _ => None,
        }
    }
    pub(crate) fn covered(&self) -> bool {
        self.revealed || self.cover.is_some()
    }
    pub(crate) fn confirmed_monitor_frame(&self) -> Option<NSRect> {
        self.confirmation
            .frame
            .filter(|_| self.monitor && self.confirmation.stable >= 2)
    }
    fn monitor_step(&self, in_space: bool) -> MonitorStep {
        let Some(screen) = self
            .configuration
            .rows
            .iter()
            .find(|s| s.id == self.plan.destination.0)
        else {
            return MonitorStep::Wait;
        };
        let Some(height) = self.configuration.height() else {
            return MonitorStep::Wait;
        };
        let physical = crate::tiling::ax_screen_rect(screen.frame, height);
        // The successful snapshot already includes all three exclusion flags.
        // Preserve immediate cancellation on an explicit state change and
        // never chain individual attribute reads after a transport timeout.
        let accessible = match ax::standard_geometry(self.element.0) {
            Ok(Some((p, s))) => NSRect::new(p, s),
            Ok(None) if ineligible(self.element.0) => return MonitorStep::Ineligible,
            _ => return MonitorStep::Wait,
        };
        let step = monitor_step(
            ws::owned_visible_frame(self.pid, self.id),
            Some(accessible),
            self.plan.target,
            physical,
            in_space,
            self.attempts,
            self.last_monitor_write.map(|(t, _)| t.elapsed()),
        );
        if let MonitorStep::Confirm(frame) = step
            && self.attempts == 1
            && self.confirmation.stable == 1
            && self.confirmation.same_frame(frame)
            && !frame_matches(frame, self.plan.target)
            && let Some(source) = self
                .configuration
                .rows
                .iter()
                .find(|s| s.id == self.plan.source.0)
        {
            let old = crate::tiling::ax_screen_rect(source.frame, height);
            if clipped_to_source(frame, self.plan.target, old)
                && clipped_to_source(accessible, self.plan.target, old)
            {
                return MonitorStep::FinishResize(frame);
            }
        }
        step
    }
    pub fn arrived(&self) -> bool {
        self.confirmation.stable >= 2
            && self.configuration_matches()
            && ax::window_id(self.element.0) == Some(self.id)
            && spaces::window_space(self.id) == Some(self.plan.destination.1)
            && if self.monitor {
                matches!(self.monitor_step(true), MonitorStep::Confirm(frame) if self.confirmation.same_frame(frame))
                    && visible_pair(
                        &spaces::visible_desktops(),
                        self.plan.source,
                        self.plan.destination,
                    )
            } else {
                ws::transfer_owner_pid(self.id) == Some(self.pid)
            }
            && !crate::ui::geometry_barrier_pending()
            && !crate::desktop_mode::active()
            && !crate::focus::secure_input()
            && (self.instant || !buttons_down())
    }
    pub fn poll(&mut self) -> Progress {
        self.first_poll = false;
        let _scope = crate::interaction_trace::enter(self.cause);
        if !ax::trusted() {
            return Progress::Failed(crate::i18n::tr(
                "Se ha revocado Accesibilidad; el traslado queda cancelado.",
            ));
        }
        if !self.configuration_matches() {
            return Progress::Failed(crate::i18n::tr(
                "La configuración de pantallas cambió; se comprobará la ubicación real sin aplicar coordenadas antiguas.",
            ));
        }
        if let Some(journey) = &mut self.journey {
            if self.started.elapsed() > Duration::from_secs(18) {
                return Progress::Failed(crate::i18n::tr(
                    "El traslado ha superado el tiempo de espera.",
                ));
            }
            let (step, cover) = match journey {
                Journey::Dock(carry) => (carry.step(&mut self.background_windows), &mut carry.veil),
                Journey::Diagnostic(slide) => {
                    (slide.step(&mut self.background_windows), &mut slide.veil)
                }
            };
            match step {
                Ok(false) => return Progress::Waiting,
                Err(reason) => return Progress::Failed(reason),
                Ok(true) => {
                    self.cover = cover.take();
                    self.journey = None;
                    self.started = Instant::now();
                }
            }
        }
        if self
            .cover
            .as_mut()
            .is_some_and(|v| v.interrupted() || v.expired())
        {
            self.cover = None;
        }
        if self.started.elapsed() > Duration::from_secs(2) {
            return Progress::Failed(crate::i18n::tr(
                "macOS no confirmó el traslado a tiempo; se comprobará la ubicación real.",
            ));
        }
        if crate::focus::secure_input() || crate::desktop_mode::active() {
            self.cover = None;
            self.confirmation.observe(false);
            return Progress::Waiting;
        }
        let unavailable = || Progress::Failed(crate::i18n::tr("El destino ya no está disponible."));
        if buttons_down() && !self.instant {
            return Progress::Failed(crate::i18n::tr(
                "Traslado interrumpido por un gesto de ratón.",
            ));
        }
        let changed = || {
            Progress::Failed(crate::i18n::tr(
                "La ventana ha cambiado durante el traslado.",
            ))
        };
        if ax::window_id(self.element.0) != Some(self.id)
            || (!self.monitor && ineligible(self.element.0))
        {
            return changed();
        }
        let current = spaces::window_space(self.id);
        let in_space = current == Some(self.plan.destination.1);
        if self.monitor {
            if !visible_pair(
                &spaces::visible_desktops(),
                self.plan.source,
                self.plan.destination,
            ) {
                return unavailable();
            }
            if !in_space && !(interactive_moves() && current == Some(self.plan.source.1)) {
                self.confirmation.observe(false);
                return Progress::Waiting;
            }
            let step = self.monitor_step(in_space);
            match step {
                MonitorStep::Ineligible => return changed(),
                MonitorStep::Confirm(frame) => self.confirmation.track_frame(frame),
                MonitorStep::Wait => {
                    self.confirmation.observe(false);
                    return Progress::Waiting;
                }
                MonitorStep::Write { frame, .. } | MonitorStep::FinishResize(frame) => {
                    self.confirmation.observe(false);
                    crate::desktop_mode::refresh();
                    let at_source = current == Some(self.plan.source.1);
                    let workspace = if at_source {
                        self.plan.source
                    } else {
                        self.plan.destination
                    };
                    if matches!(step, MonitorStep::Write { .. }) {
                        if let Some((_, before)) = self.last_monitor_write {
                            if !retryable_monitor_frame(before, frame, self.plan.target) {
                                return changed();
                            }
                        } else if at_source && !frame_matches(self.original, frame) {
                            return changed();
                        }
                    }
                    // A retry can occur long after the shortcut. Never write
                    // to the old sender once a sibling has taken focus.
                    if (at_source || self.attempts > 0)
                        && current_sender(self.pid, self.id, workspace).is_none()
                    {
                        return changed();
                    }
                    if self.started.elapsed() >= Duration::from_secs(2)
                        || crate::ui::input_boundary_pending()
                        || !visible_pair(
                            &spaces::visible_desktops(),
                            self.plan.source,
                            self.plan.destination,
                        )
                        || spaces::window_space(self.id) != current
                        || ws::owned_visible_frame(self.pid, self.id) != Some(frame)
                    {
                        return unavailable();
                    }
                    let proceed = tile_manager::placement_guard(|| {
                        buttons_down() || crate::focus::secure_input()
                    });
                    if matches!(
                        step,
                        MonitorStep::Write {
                            position_only: true,
                            ..
                        }
                    ) {
                        ax::move_while(self.element.0, self.plan.target, proceed);
                    } else {
                        ax::set_frame_while(self.element.0, self.plan.target, proceed);
                    }
                    self.last_monitor_write = Some((Instant::now(), frame));
                    self.attempts += 1;
                    return Progress::Waiting;
                }
            }
        } else {
            if !spaces::desktop_ids_for_display(self.plan.destination.0)
                .contains(&self.plan.destination.1)
            {
                return unavailable();
            }
            // One exact compositor row suffices here. Full inventories are
            // reserved for sibling exclusion and multi-window placement.
            match ws::transfer_owner_pid(self.id) {
                Some(pid) if pid != self.pid => {
                    return Progress::Failed(crate::i18n::tr(
                        "La ventana se cerró o cambió de identidad durante el traslado.",
                    ));
                }
                Some(_) if in_space => {}
                _ => {
                    self.confirmation.observe(false);
                    return Progress::Waiting;
                }
            }
        }
        if crate::ui::geometry_barrier_pending() {
            self.confirmation.observe(false);
            return Progress::Waiting;
        }
        if !self.confirmation.observe(true) {
            return Progress::Waiting;
        }
        // Release the visual cover as soon as arrival is confirmed. Do not
        // wait on slow AX calls for unrelated hidden tiles.
        if let Some(mut cover) = self.cover.take() {
            cover.confirmed = true;
            self.revealed = true;
        }
        if !self
            .background
            .get_or_insert_with(BackgroundPlacement::default)
            .step(self.plan.destination, &self.background_windows)
        {
            return Progress::Waiting;
        }

        Progress::Arrived
    }
}
/// Read-only cold-cache planning against real native destination metadata.
pub fn check_transfer_preflight() -> Result<(), String> {
    if !ax::trusted() {
        return Err("Accessibility is required".into());
    }
    let configuration = TransferDisplays::read();
    let screens =
        transfer_screens(&configuration.rows, configuration.primary).ok_or("Missing screens")?;
    let visible = spaces::visible_desktops();
    let (pid, id, source, frame, element) = ws::tile_windows()
        .into_iter()
        .filter(|(pid, _, _)| *pid != std::process::id() as i32)
        .find_map(|(pid, id, frame)| {
            let space = spaces::window_space(id)?;
            let source = source_workspace(space, frame, &screens, &visible)?;
            let element = ax::window_for_id(pid, id)?;
            ax::tileable(element.0).then_some((pid, id, source, frame, element))
        })
        .ok_or("No normal visible window for read-only preflight")?;
    // Process-local defaults exercise tiling without changing user preferences.
    let defaults: Retained<AnyObject> = unsafe {
        let defaults: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![defaults,initWithSuiteName:&*objc2_foundation::NSString::from_str(&format!("amspace.preflight.{}",std::process::id()))];
        let values: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
        let enabled: Obj = msg_send![class!(NSNumber),numberWithInt:1i32];
        let _: () = msg_send![&values,setObject:enabled,forKey:&*objc2_foundation::NSString::from_str("tile.enabled")];
        let _: () = msg_send![&defaults,registerDefaults:&*values];
        defaults
    };
    let mut manager = Manager::default();
    let from = configuration
        .workspace(source)
        .ok_or("Missing source area")?;
    if tile_manager::area(source.0) != Some(from.1) {
        return Err("Source coordinate mismatch".into());
    }
    for right in [false, true] {
        let Some(display) = neighbor(source.0, right, &screens) else {
            continue;
        };
        let Some(&key) = visible.iter().find(|k| k.0 == display) else {
            continue;
        };
        let destination = configuration
            .workspace(key)
            .ok_or("Missing receiving area")?;
        let (plan, placements) = manager.prepare_keyboard_transfer(
            Retained::as_ptr(&defaults) as Obj,
            (pid, id, &element),
            from,
            destination,
            frame,
            false,
        )?;
        let physical = screens
            .iter()
            .find(|s| s.0 == display)
            .ok_or("Missing screen")?
            .1;
        if !placements.is_empty()
            || tile_manager::area(display) != Some(destination.1)
            || overlap(plan.target, physical)
                <= plan.target.size.width * plan.target.size.height * 0.5
            || !configuration.matches(&TransferDisplays::read(), source.0, display)
        {
            return Err("Inconsistent cross-display proposal".into());
        }
        println!(
            "Display {} -> {display}: verified planned AX areas, no move requested",
            source.0
        );
    }
    let desktops = spaces::desktop_ids_for_display(source.0);
    for (index, space) in desktops.into_iter().enumerate() {
        if space == source.1 {
            continue;
        }
        let (plan, placements) = manager
            .prepare_keyboard_transfer(
                Retained::as_ptr(&defaults) as Obj,
                (pid, id, &element),
                from,
                configuration
                    .workspace((source.0, space))
                    .ok_or("Missing target area")?,
                frame,
                false,
            )
            .map_err(|e| format!("Desktop {}: {e}", index + 1))?;
        if !placements
            .iter()
            .any(|p| p.pid == pid && p.id == id && p.target == plan.target)
        {
            return Err("Diagnostic did not exercise a tiled arrival".into());
        }
        println!(
            "Desktop {}: cold-cache preflight accepted, {} tiled frames; no move requested",
            index + 1,
            plan.background_frames().len()
        );
    }
    Ok(())
}
// A custom title can enable dragging only while the pointer is over it.
extern "C-unwind" fn fixture_hover(window: Obj, _: objc2::runtime::Sel, event: Obj) {
    unsafe {
        let p: objc2_foundation::NSPoint = msg_send![event, locationInWindow];
        let frame: NSRect = msg_send![window, frame];
        let _: () = msg_send![window, setMovable:p.y >= frame.size.height - 20.];
    }
}

/// A disposable foreign AppKit window, never a user's document.
pub fn run_transfer_fixture() {
    use std::io::Write;
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(15));
        unsafe {
            libc::_exit(0);
        }
    });
    unsafe {
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app,setActivationPolicy:1isize];
        let _: () = msg_send![app, finishLaunching];
        let manual = std::env::args().any(|a| a == "--manual-fixture");
        let custom = manual && std::env::args().any(|a| a == "--custom-title-fixture");
        let window_class = if custom {
            let mut builder =
                objc2::runtime::ClassBuilder::new(c"AMSpaceFixtureWindow", class!(NSWindow))
                    .unwrap();
            builder.add_method(
                sel!(mouseMoved:),
                fixture_hover as extern "C-unwind" fn(Obj, objc2::runtime::Sel, Obj),
            );
            builder.register()
        } else {
            class!(NSWindow)
        };
        let window: Allocated<AnyObject> = msg_send![window_class, alloc];
        let window: Retained<AnyObject> = msg_send![window,initWithContentRect:rect(200.,200.,320.,180.),styleMask:15usize,backing:2usize,defer:false];
        let _: () = msg_send![&window,setReleasedWhenClosed:false];
        let _: () = msg_send![&window,setCollectionBehavior:0usize];
        if manual {
            if std::env::args().any(|a| a == "--stationary-fixture") {
                let _: () = msg_send![&window,setMovable:false];
            } else if custom {
                let _: () = msg_send![&window,setMovable:false];
                let _: () = msg_send![&window,setAcceptsMouseMovedEvents:true];
            }
            if custom || std::env::args().any(|a| a == "--corner-fixture") {
                let screens: Obj = msg_send![class!(NSScreen), screens];
                let main: Obj = msg_send![screens, firstObject];
                let area: NSRect = msg_send![main, visibleFrame];
                let width = ((area.size.width - 30.) / 2.).floor();
                let height = ((area.size.height - 30.) / 2.).floor();
                let corner = rect(
                    area.origin.x + area.size.width - width - 10.,
                    area.origin.y + area.size.height - height - 10.,
                    width,
                    height,
                );
                let _: () = msg_send![&window,setFrame:corner, display:false];
            } else if !std::env::args()
                .any(|a| a == "--dock-fixture" || a == "--check-monitor-transfer")
            {
                let _: () = msg_send![&window,setLevel:3isize];
            }
        } else {
            let _: () = msg_send![&window,setIgnoresMouseEvents:true];
        }
        let _: () = msg_send![&window,setTitle:&*objc2_foundation::NSString::from_str("AMSpace · prueba temporal")];
        let _: () = msg_send![&window, orderFrontRegardless];
        if manual {
            let _: () = msg_send![app,activateIgnoringOtherApps:true];
            let _: () = msg_send![&window,makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
        }
        let id: isize = msg_send![&window, windowNumber];
        println!("{id}");
        let _ = std::io::stdout().flush();
        let _: () = msg_send![app, run];
    }
}
/// Exercise the production keyboard coordinator exclusively on the child.
/// No hotkey injection, changes to other windows or persistent defaults.
fn check_monitor_round_trip(pid: i32, id: u32, space: u64) -> Result<(), String> {
    let wait = |seconds: f64| unsafe {
        let until: Obj = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow:seconds];
        let run: Obj = msg_send![class!(NSRunLoop), currentRunLoop];
        let _: () = msg_send![run,runUntilDate:until];
    };
    wait(0.35);
    let primary = spaces::primary_display();
    let screens = transfer_screens(&screen_configuration(), primary).ok_or("Missing screens")?;
    let visible = spaces::visible_desktops();
    let original = ws::owned_visible_frame(pid, id).ok_or("Missing fixture")?;
    if source_workspace(space, original, &screens, &visible) != Some((primary, space)) {
        return Err("Unexpected fixture display".into());
    }
    let (right, other) = [true, false]
        .into_iter()
        .find_map(|right| {
            let other = neighbor(primary, right, &screens)?;
            (neighbor(other, !right, &screens) == Some(primary)
                && visible.iter().any(|k| k.0 == other))
            .then_some((right, other))
        })
        .ok_or("Two adjacent displays required")?;
    let wide = std::env::args().any(|arg| arg == "--wide-fixture");
    let original = if wide {
        let from = tile_manager::area(primary).ok_or("Missing source area")?;
        let to = tile_manager::area(other).ok_or("Missing destination area")?;
        if from.size.width <= to.size.width + 120. {
            return Err("The wide fixture needs a narrower adjacent display.".into());
        }
        let target = ax::integral_frame(rect(
            from.origin.x + 43.,
            from.origin.y + 53.,
            (to.size.width + 490.).min(from.size.width - 80.),
            710_f64
                .min(from.size.height - 100.)
                .min(to.size.height - 100.),
        ));
        let element = ax::window_for_id(pid, id).ok_or("Missing test window")?;
        if current_sender(pid, id, (primary, space)).is_none() || !ax::set_frame(element.0, target)
        {
            return Err("Could not set the initial width.".into());
        }
        wait(0.15);
        if ws::owned_visible_frame(pid, id) != Some(target) {
            return Err("The initial width was not confirmed.".into());
        }
        target
    } else {
        original
    };
    let defaults: Retained<AnyObject> = unsafe {
        let d: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let suite = objc2_foundation::NSString::from_str(&format!(
            "amspace.monitor.{}",
            std::process::id()
        ));
        msg_send![d,initWithSuiteName:&*suite]
    };
    let d = Retained::as_ptr(&defaults) as Obj;
    if tile_manager::pref(d, "tile.enabled") != 0 {
        return Err("Fixture requires isolated, disabled tiling".into());
    }
    let mut manager = Manager::default();
    for (direction, source, destination) in [(right, primary, other), (!right, other, primary)] {
        let start = Instant::now();
        let mut pending = Pending::start_expected(
            &mut manager,
            d,
            Destination::Monitor(direction),
            Some((pid, id)),
        )?;
        if pending.plan.source.0 != source
            || pending.plan.destination.0 != destination
            || !pending.background_windows.is_empty()
            || pending.journey.is_some()
        {
            return Err("Unexpected monitor plan".into());
        }
        loop {
            wait(pending.tick_interval());
            match pending.poll() {
                Progress::Waiting => continue,
                Progress::Arrived if pending.arrived() => break,
                other => return Err(format!("Monitor transfer failed: {other:?}")),
            }
        }
        let target = pending.plan.target;
        let actual = ws::owned_visible_frame(pid, id).ok_or("Missing fixture at destination")?;
        if !frame_matches(actual, target)
            || spaces::visible_desktops() != visible
            || !ax::geometry(pending.element.0)
                .is_some_and(|(p, s)| frame_matches(NSRect::new(p, s), target))
        {
            return Err("Inconsistent transfer geometry or visible Spaces".into());
        }
        if wide
            && ((source == primary && actual.size.width >= original.size.width)
                || (destination == primary && actual != original))
        {
            return Err(format!(
                "Lossy round trip: original {original:?}, result {actual:?}."
            ));
        }
        println!(
            "monitor {source} -> {destination} attempts={} confirmed_ms={}",
            pending.attempts,
            start.elapsed().as_millis()
        );
        manager.commit_keyboard_transfer(pending);
    }
    Ok(())
}

pub fn check_native_bridge() -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    let monitor = std::env::args().any(|a| a == "--check-monitor-transfer");
    let manual = monitor || std::env::args().any(|a| a == "--check-manual-transfer");
    if !space_moves_available() && !manual {
        return Err("Native Space transfer is unavailable".into());
    }
    // The test window is created on the primary display, even if the
    // pointer (and thus the menu bar snapshot) is on another display.
    let (source, desktops) = if manual {
        let main = spaces::shortcut_desktop(0)
            .and_then(spaces::destination)
            .ok_or("No primary desktop")?;
        (main.current, spaces::desktop_ids_for_display(main.display))
    } else {
        let snapshot = spaces::snapshot();
        let source = snapshot
            .active
            .and_then(|i| snapshot.desktops.get(i))
            .copied()
            .ok_or("No active normal desktop")?;
        (source, snapshot.desktops)
    };
    let destinations: Vec<_> = desktops
        .iter()
        .copied()
        .filter(|id| *id != source)
        .collect();
    if !monitor && destinations.is_empty() {
        return Err("A second desktop is required".into());
    }
    struct Fixture(std::process::Child);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut fixture = Fixture(
        std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--space-transfer-fixture")
            .args(manual.then_some("--manual-fixture"))
            .args(std::env::args().filter(|a| {
                manual
                    && matches!(
                        a.as_str(),
                        "--corner-fixture"
                            | "--custom-title-fixture"
                            | "--stationary-fixture"
                            | "--dock-fixture"
                            | "--check-monitor-transfer"
                    )
            }))
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    let pid = fixture.0.id() as i32;
    let stdout = fixture
        .0
        .stdout
        .take()
        .ok_or("Fixture stdout is unavailable")?;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let line = BufReader::new(stdout).lines().next().and_then(Result::ok);
        let _ = sender.send(line);
    });
    let id: u32 = receiver
        .recv_timeout(Duration::from_secs(3))
        .map_err(|e| e.to_string())?
        .ok_or("No test window ID")?
        .parse()
        .map_err(|_| "Invalid test window ID")?;
    let wait = |space: u64| unsafe {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if spaces::window_space(id) == Some(space) {
                return true;
            }
            let until: Obj = msg_send![class!(NSDate),dateWithTimeIntervalSinceNow:0.025f64];
            let run: Obj = msg_send![class!(NSRunLoop), currentRunLoop];
            let _: () = msg_send![run,runUntilDate:until];
        }
        eprintln!(
            "Test window {id}: requested={space}, actual={:?}, onscreen={:?}",
            spaces::window_space(id),
            ws::visible_normal_window_ids().map(|ids| ids.contains(&(pid, id)))
        );
        false
    };
    if !wait(source) {
        return Err("Test window did not appear at origin".into());
    }
    let element = ax::window_for_id(pid, id).ok_or("No AX test window before transfer")?;
    if monitor {
        return check_monitor_round_trip(pid, id, source);
    }
    if manual {
        return manual::check(pid, id, source);
    }
    for target in destinations
        .into_iter()
        .flat_map(|destination| [destination, source])
    {
        if !request(id, target) || !wait(target) {
            return Err(format!(
                "Native arrival was not confirmed for desktop {target}"
            ));
        }
        println!("Verified disposable foreign window {id} on desktop {target}");
        if target != source {
            let destination = target;
            let display = spaces::destination(destination)
                .ok_or("Destination disappeared")?
                .display;
            let area = tile_manager::area(display).ok_or("No destination display area")?;
            let frame = rect(
                area.origin.x + 30.,
                area.origin.y + 30.,
                area.size.width * 0.6,
                area.size.height * 0.6,
            );
            let mut placement = BackgroundPlacement::default();
            let frames = [KeyboardPlacement {
                pid,
                id,
                element: element.clone(),
                target: frame,
            }];
            while !placement.step((display, destination), &frames) {
                unsafe {
                    let until: Obj =
                        msg_send![class!(NSDate),dateWithTimeIntervalSinceNow:0.025f64];
                    let run: Obj = msg_send![class!(NSRunLoop), currentRunLoop];
                    let _: () = msg_send![run,runUntilDate:until];
                }
            }
            if !ax::geometry(element.0)
                .is_some_and(|(p, s)| frame_matches(NSRect::new(p, s), frame))
            {
                eprintln!(
                    "Hidden fixture: id={:?}, tileable={}, actual={:?}, target={frame:?}, visible={:?}, attempts={}",
                    ax::window_id(element.0),
                    ax::tileable(element.0),
                    ax::geometry(element.0),
                    spaces::visible_desktops(),
                    placement.attempts
                );
                return Err("Hidden window did not accept background geometry".into());
            }
            println!("Verified hidden window geometry without selecting its desktop");
        }
    }
    let after = spaces::snapshot();
    if after.active.and_then(|i| after.desktops.get(i)).copied() != Some(source) {
        return Err("Active desktop changed unexpectedly".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSSize;
    #[test]
    fn topology_permutations_cancel_only_when_a_participant_changes() {
        let permutations = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let mut checked = 0;
        for portrait in [false, true] {
            for scale in [1., 1.5, 2.] {
                let screens = [
                    ScreenGeometry {
                        id: 1,
                        frame: rect(0., 0., 2560., 1440.),
                        visible: rect(10., 41., 2540., 1327.),
                        scale: 2.,
                    },
                    ScreenGeometry {
                        id: 2,
                        frame: rect(
                            -1080.,
                            -300.,
                            if portrait { 1080. } else { 1920. },
                            if portrait { 1920. } else { 1080. },
                        ),
                        visible: rect(
                            -1070.,
                            -259.,
                            if portrait { 1060. } else { 1900. },
                            if portrait { 1870. } else { 1030. },
                        ),
                        scale,
                    },
                    ScreenGeometry {
                        id: 3,
                        frame: rect(0., -1080., 1920., 1080.),
                        visible: rect(0., -1055., 1920., 1055.),
                        scale: 1.,
                    },
                ];
                for source in 1..=3 {
                    for destination in 1..=3 {
                        for permutation in permutations {
                            let current = permutation.map(|i| screens[i]);
                            assert!(same_transfer_screens(
                                &screens,
                                &current,
                                source,
                                destination
                            ));
                            for changed in 0..3 {
                                for field in 0..5 {
                                    let mut altered = current;
                                    match field {
                                        0 => altered[changed].scale += 0.25,
                                        1 => altered[changed].frame.origin.x += 10.,
                                        2 => {
                                            altered[changed].frame.size = NSSize::new(
                                                altered[changed].frame.size.height,
                                                altered[changed].frame.size.width,
                                            )
                                        }
                                        3 => altered[changed].visible.size.height -= 25.,
                                        _ => altered[changed].id += 100,
                                    }
                                    let participant = current[changed].id == source
                                        || current[changed].id == destination;
                                    assert_eq!(
                                        same_transfer_screens(
                                            &screens,
                                            &altered,
                                            source,
                                            destination
                                        ),
                                        !participant
                                    );
                                    checked += 1;
                                }
                                let retained: Vec<_> = current
                                    .iter()
                                    .copied()
                                    .enumerate()
                                    .filter(|(i, _)| *i != changed)
                                    .map(|(_, screen)| screen)
                                    .collect();
                                let participant = current[changed].id == source
                                    || current[changed].id == destination;
                                assert_eq!(
                                    same_transfer_screens(&screens, &retained, source, destination),
                                    !participant
                                );
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
        eprintln!("TOPOLOGY_MATRIX changes_and_disconnects={checked}");
    }
    #[test]
    fn primary_origin_changes_cancel_even_a_transfer_between_secondary_displays() {
        let main = ScreenGeometry {
            id: 8,
            frame: rect(0., 0., 2560., 1440.),
            visible: rect(0., 30., 2560., 1390.),
            scale: 2.,
        };
        let left = ScreenGeometry {
            id: 2,
            frame: rect(-1080., -400., 1080., 1920.),
            visible: rect(-1080., -375., 1080., 1895.),
            scale: 1.,
        };
        let right = ScreenGeometry {
            id: 6,
            frame: rect(2560., 100., 1600., 900.),
            visible: rect(2560., 100., 1600., 880.),
            scale: 1.,
        };
        let before = TransferDisplays {
            rows: vec![left, main, right],
            primary: 8,
        };
        let mut current = TransferDisplays {
            rows: vec![main, right, left],
            primary: 8,
        };
        assert_eq!(
            before.workspace((2, 55)),
            Some(((2, 55), rect(-1070., -70., 1060., 1875.)))
        );
        assert!(before.matches(&current, 2, 6));
        current.rows[0].visible.size.height -= 24.;
        assert!(before.matches(&current, 2, 6));
        current.rows[0].frame.size.height += 240.;
        assert!(!before.matches(&current, 2, 6));
        assert_ne!(before.workspace((2, 55)), current.workspace((2, 55)));
        current.rows[0] = main;
        current.primary = 6;
        assert!(!before.matches(&current, 2, 6));
        current.rows[1].visible.origin.y = f64::NAN;
        assert!(current.workspace((6, 55)).is_none());
        current.rows[1].scale = 0.;
        assert!(transfer_screens(&current.rows, 6).is_none());
    }
    #[test]
    fn repeated_screen_ids_abort_a_pending_transfer() {
        let first = ScreenGeometry {
            id: 5,
            frame: rect(0., 0., 1920., 1080.),
            visible: rect(0., 0., 1920., 1060.),
            scale: 1.,
        };
        let other = ScreenGeometry { id: 6, ..first };
        let replaced = ScreenGeometry { scale: 2., ..other };
        let initial = [first, other];
        for ambiguous in [
            [first, other, other],
            [first, other, replaced],
            [first, first, other],
        ] {
            assert!(!same_transfer_screens(&initial, &ambiguous, 5, 6));
            assert!(!same_transfer_screens(&ambiguous, &initial, 5, 6));
        }
    }
    #[test]
    fn transfer_topology_checks_both_participants_not_enumeration_order() {
        let source = ScreenGeometry {
            id: 1,
            frame: rect(0., 0., 1680., 1050.),
            visible: rect(0., 25., 1680., 1025.),
            scale: 2.,
        };
        let destination = ScreenGeometry {
            id: 2,
            frame: rect(-1080., -400., 1080., 1920.),
            visible: rect(-1080., -375., 1080., 1895.),
            scale: 1.,
        };
        let other = ScreenGeometry {
            id: 3,
            frame: rect(1680., 0., 1920., 1080.),
            visible: rect(1680., 25., 1920., 1055.),
            scale: 1.,
        };
        let before = [source, destination, other];
        assert!(same_transfer_screens(
            &before,
            &[other, destination, source],
            1,
            2
        ));
        assert!(same_transfer_screens(&before, &[source, destination], 1, 2));
        assert!(!same_transfer_screens(&before, &[source, other], 1, 2));
        assert!(!same_transfer_screens(&before, &[destination, other], 1, 2));
        for changed in [
            ScreenGeometry {
                frame: rect(-1920., -400., 1920., 1080.),
                ..destination
            },
            ScreenGeometry {
                scale: 2.,
                ..destination
            },
            ScreenGeometry {
                visible: rect(-1080., -350., 1080., 1870.),
                ..destination
            },
            ScreenGeometry {
                frame: rect(0., -400., 1080., 1920.),
                ..destination
            },
        ] {
            assert!(!same_transfer_screens(
                &before,
                &[source, changed, other],
                1,
                2
            ));
        }
        assert!(same_transfer_screens(&before, &before, 1, 1));
        assert!(!same_transfer_screens(&before, &[destination, other], 1, 1));
    }
    #[test]
    fn equally_near_monitors_have_stable_selection_after_enumeration_changes() {
        let screens = [
            (1, rect(0., 0., 1600., 900.)),
            (3, rect(1600., -900., 900., 1600.)),
            (2, rect(1600., 200., 900., 1600.)),
        ];
        let mut reordered = screens;
        reordered.reverse();
        assert_eq!(neighbor(1, true, &screens), neighbor(1, true, &reordered));
        let tied = [
            (1, rect(0., 0., 1600., 900.)),
            (3, rect(1600., 0., 1200., 900.)),
            (2, rect(1600., 0., 1200., 900.)),
        ];
        assert_eq!(neighbor(1, true, &tied), Some(2));
    }
    #[test]
    fn arrival_requires_two_consecutive_confirmations_and_resets_after_uncertainty() {
        let mut c = Confirmation::default();
        assert!(!c.observe(true));
        assert!(!c.observe(false));
        assert!(!c.observe(true));
        assert!(c.observe(true));
        assert!(!c.observe(false));
        assert!(!c.observe(true));
        assert!(c.observe(true));
    }
    #[test]
    fn geometry_retries_are_delayed_and_strictly_bounded() {
        assert!(geometry_retry_due(0, None));
        assert!(!geometry_retry_due(1, Some(Duration::from_millis(119))));
        assert!(geometry_retry_due(1, Some(Duration::from_millis(120))));
        assert!(!geometry_retry_due(2, None));
        assert!(!geometry_retry_due(2, Some(Duration::from_secs(5))));
    }
    #[test]
    fn vertical_only_and_disconnected_monitors_are_not_left_or_right_targets() {
        let screens = [
            (1, rect(0., 0., 1600., 900.)),
            (2, rect(0., 900., 1600., 900.)),
        ];
        assert_eq!(neighbor(1, false, &screens), None);
        assert_eq!(neighbor(1, true, &screens), None);
        assert_eq!(neighbor(8, true, &screens), None);
        assert_eq!(neighbor(1, true, &[]), None);
    }
    #[test]
    fn transfer_uses_native_space_and_rejects_an_ambiguous_shared_edge() {
        let display = |id, frame| ScreenGeometry {
            id,
            frame,
            visible: frame,
            scale: 2.,
        };
        let main = display(9, rect(0., 0., 1200., 900.));
        let other = display(1, rect(-900., -200., 900., 1600.));
        for rows in [[main, other], [other, main]] {
            let screens = transfer_screens(&rows, 9).unwrap();
            assert!(screens.contains(&(1, rect(-900., -500., 900., 1600.))));
            let frame = rect(-300., 0., 600., 500.);
            assert_eq!(
                source_workspace(10, frame, &screens, &[(1, 10), (9, 10)]),
                None
            );
            assert_eq!(
                source_workspace(10, frame, &screens, &[(1, 11), (9, 10)]),
                Some((9, 10))
            );
            assert_eq!(
                source_workspace(11, frame, &screens, &[(1, 11), (9, 10)]),
                Some((1, 11))
            );
            assert_eq!(
                source_workspace(12, frame, &screens, &[(1, 11), (9, 10)]),
                None
            );
        }
        assert!(transfer_screens(&[main, main], 9).is_none());
        assert!(transfer_screens(&[other], 9).is_none());
    }
    #[test]
    fn only_a_short_edge_exactly_at_the_old_screen_can_finish_a_resize() {
        let source = rect(0., 0., 2560., 1440.);
        let target = rect(2570., 752.5, 1060., 929.5);
        let clipped = rect(2570., 753., 1060., 687.);
        assert!(clipped_to_source(clipped, target, source));
        for other in [
            target,
            rect(2570., 753., 1060., 620.), // native maximum, unrelated boundary
            rect(2570., 753., 1060., 1024.), // native minimum
            rect(2570., 753., 1100., 687.),
            rect(2560., 753., 1060., 687.),
            rect(2570., 783., 1060., 657.),
        ] {
            assert!(!clipped_to_source(other, target, source));
        }
        for (frame, requested) in [
            (rect(-920., 0., 900., 440.), rect(-920., -300., 900., 740.)),
            (rect(0., -710., 410., 690.), rect(-220., -710., 630., 690.)),
            (
                rect(2030., 1450., 530., 650.),
                rect(2030., 1450., 720., 650.),
            ),
        ] {
            assert!(clipped_to_source(frame, requested, source));
        }
        assert!(!clipped_to_source(
            clipped,
            target,
            rect(0., -720., 1920., 1920.)
        ));
    }

    #[test]
    fn monitor_moves_skip_only_redundant_size_writes_on_the_first_attempt() {
        let screen = rect(-1920., -400., 1920., 1080.);
        let from = rect(40., 100., 800., 500.);
        let to = rect(-1700.2, -200.1, 800., 500.);
        for (ax, target, attempts, position_only) in [
            (from, to, 0, true),
            (from, to, 1, false),
            (from, rect(-1700., -200., 799., 500.), 0, false),
            (from, rect(-1700., -200., 800., 580.), 0, false),
            (rect(40., 100., 799., 500.), to, 0, false),
            (rect(40., 100., 800., 501.), to, 0, false),
        ] {
            assert_eq!(
                monitor_step(
                    Some(from),
                    Some(ax),
                    target,
                    screen,
                    false,
                    attempts,
                    (attempts == 1).then_some(Duration::from_millis(120))
                ),
                MonitorStep::Write {
                    frame: from,
                    position_only
                }
            );
        }
    }

    #[test]
    fn a_monitor_retry_respects_an_intervening_move_or_resize() {
        let before = rect(260., 683., 690., 467.);
        let target = rect(2620., 846., 690., 467.);
        assert!(retryable_monitor_frame(before, before, target));
        for edited in [
            rect(260., 639., 690., 467.),
            rect(261., 683., 690., 467.),
            rect(260., 683., 689., 467.),
            rect(260., 683., 690., 465.),
        ] {
            assert!(!retryable_monitor_frame(before, edited, target));
        }
        let narrower = rect(2620., 846., 560., 456.);
        assert!(retryable_monitor_frame(
            before,
            rect(260., 683., 560., 456.),
            narrower
        ));
        assert!(!retryable_monitor_frame(
            before,
            rect(260., 682., 560., 456.),
            narrower
        ));
    }

    #[test]
    fn monitor_retries_require_agreement_and_never_rewrite_an_arrival() {
        let left = rect(-1920., -400., 1920., 1080.);
        let from = rect(40., 100., 800., 500.);
        let to = rect(-1700., -200., 800., 500.);
        let decide = |ws, ax, arrived, attempts, ms| {
            monitor_step(
                ws,
                ax,
                to,
                left,
                arrived,
                attempts,
                (attempts > 0).then_some(Duration::from_millis(ms)),
            )
        };
        for elapsed in [0, 50, 119, 120, 190, 1010, 1999] {
            for in_space in [true, false] {
                for (ws, ax) in [
                    (Some(to), Some(from)),
                    (Some(from), Some(to)),
                    (None, Some(to)),
                    (Some(from), None),
                    (None, None),
                ] {
                    assert_eq!(decide(ws, ax, in_space, 1, elapsed), MonitorStep::Wait);
                }
                assert_eq!(
                    decide(Some(to), Some(to), in_space, 1, elapsed),
                    if in_space {
                        MonitorStep::Confirm(to)
                    } else {
                        MonitorStep::Wait
                    }
                );
                assert_eq!(
                    decide(Some(from), Some(from), in_space, 1, elapsed),
                    if elapsed >= 120 {
                        MonitorStep::Write {
                            frame: from,
                            position_only: false,
                        }
                    } else {
                        MonitorStep::Wait
                    }
                );
                assert_eq!(
                    decide(Some(from), Some(from), in_space, 2, elapsed),
                    MonitorStep::Wait
                );
            }
        }
        let constrained = rect(-1700., -200., 940., 500.);
        assert_eq!(
            decide(Some(constrained), Some(constrained), true, 1, 200),
            MonitorStep::Confirm(constrained)
        );
        // A constrained frame may arrive before Space membership catches up.
        assert_eq!(
            decide(Some(constrained), Some(constrained), false, 1, 200),
            MonitorStep::Wait
        );
        let split = rect(-400., 0., 800., 500.);
        assert_ne!(
            decide(Some(split), Some(split), true, 1, 200),
            MonitorStep::Confirm(split)
        );
    }

    #[test]
    fn cross_display_confirmation_requires_two_settled_frames() {
        let mut c = Confirmation::default();
        for x in [-1200., -1250., -1400., -1600.] {
            c.track_frame(rect(x, -150., 800., 500.));
            assert!(!c.observe(true));
        }
        let final_frame = rect(-1599., -151., 800., 500.);
        c.track_frame(final_frame);
        assert!(c.observe(true));
        assert!(c.same_frame(final_frame));
        assert!(!c.same_frame(rect(-1570., -151., 800., 500.)));
        assert!(!c.observe(false));
        c.track_frame(final_frame);
        assert!(!c.observe(true));
    }

    #[test]
    fn missing_inventory_never_grants_hidden_or_cross_display_writes() {
        let visible = [(1, 10), (2, 20)];
        assert!(visible_pair(&visible, (1, 10), (2, 20)));
        assert!(!visible_pair(&visible, (1, 10), (2, 21)));
        assert!(!visible_pair(&visible[..1], (1, 10), (2, 20)));
        assert!(!hidden_destination(None, (2, 21)));
        let sample = |complete| {
            Some(spaces::DesktopInventory {
                normal: visible.to_vec(),
                complete,
            })
        };
        assert!(!hidden_destination(sample(false), (2, 21)));
        assert!(!hidden_destination(sample(true), (2, 20)));
        assert!(!hidden_destination(sample(true), (1, 20)));
        assert!(!hidden_destination(sample(true), (3, 21)));
        assert!(hidden_destination(sample(true), (2, 21)));
    }

    #[test]
    fn horizontal_neighbor_prefers_a_facing_edge_over_a_stacked_monitor() {
        let main = (1, rect(-500., 0., 1800., 1100.));
        let above = (2, rect(-500., -1080., 1440., 1080.));
        let left = (3, rect(-4100., 0., 3600., 1800.));
        let below = (4, rect(700., 1100., 600., 900.));
        assert_eq!(neighbor(1, false, &[main, above]), None);
        assert_eq!(neighbor(1, true, &[main, below]), None);
        assert_eq!(neighbor(1, false, &[main, above, left]), Some(3));
        assert_eq!(neighbor(3, true, &[left, above, main]), Some(1));
    }

    #[test]
    fn directional_monitor_selection_uses_geometry_and_does_not_wrap() {
        let screens = [
            (1, rect(0., 0., 1600., 900.)),
            (2, rect(-900., -200., 900., 1600.)),
            (3, rect(1600., 200., 1200., 800.)),
            (4, rect(1600., 1800., 1200., 800.)),
        ];
        assert_eq!(neighbor(1, false, &screens), Some(2));
        assert_eq!(neighbor(1, true, &screens), Some(3));
        assert_eq!(neighbor(2, false, &screens), None);
        assert_eq!(neighbor(3, false, &screens), Some(1));
    }
}
