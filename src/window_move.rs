//! Bounded, verified native transfers. No model commit precedes native arrival.
use crate::{
    accessibility as ax,
    native::*,
    spaces,
    tile_manager::{self, KeyboardPlacement, KeyboardTransfer, Manager, Workspace},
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
}
impl Confirmation {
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
fn current_sender(pid: i32, id: u32, source: Workspace) -> bool {
    let front: i32 = unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Obj = msg_send![workspace, frontmostApplication];
        if app.is_null() {
            return false;
        }
        msg_send![app, processIdentifier]
    };
    front == pid
        && ax::trusted()
        && !crate::focus::secure_input()
        && !crate::desktop_mode::active()
        && !crate::ui::geometry_barrier_pending()
        && ax::focused_id(pid) == Some(id)
        && ws::owned_visible_frame(pid, id).is_some()
        && spaces::window_space(id) == Some(source.1)
        && spaces::visible_desktops().contains(&source)
        && !buttons_down()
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
    geometry_started: Option<Instant>,
    attempts: u8,
    confirmation: Confirmation,
    monitor: bool,
    journey: Option<Journey>,
    instant: bool,
    cover: Option<veil::Veil>,
    revealed: bool,
    background: Option<BackgroundPlacement>,
    background_windows: Vec<KeyboardPlacement>,
    configuration: Vec<ScreenGeometry>,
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
fn same_transfer_screens(
    expected: &[ScreenGeometry],
    current: &[ScreenGeometry],
    source: u32,
    destination: u32,
) -> bool {
    [source, destination].into_iter().all(|id| {
        expected
            .iter()
            .find(|screen| screen.id == id)
            .is_some_and(|before| current.iter().any(|after| after == before))
    })
}
impl BackgroundPlacement {
    /// No activation or Space selection: AX can resize normal hidden windows.
    /// Refusing apps fall back to ordinary reconciliation on entry.
    fn step(&mut self, destination: Workspace, frames: &[KeyboardPlacement]) -> bool {
        let now = Instant::now();
        let started = *self.started.get_or_insert(now);
        if frames.is_empty()
            || now.duration_since(started) >= Duration::from_millis(600)
            || spaces::visible_desktops().contains(&destination)
        {
            return true;
        }
        let Some(identities) = ws::all_window_ids() else {
            return false;
        };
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
            if !identities.contains(&(*pid, *id)) {
                continue;
            }
            if spaces::window_space(*id) != Some(destination.1) {
                continue;
            }
            if ax::window_id(element.0) != Some(*id)
                || !ax::tileable(element.0)
                || ax::flag(element.0, "AXMinimized")
                || ax::flag(element.0, "AXFullScreen")
            {
                continue;
            }
            let matches = ax::geometry(element.0)
                .is_some_and(|(p, s)| frame_matches(NSRect::new(p, s), *target));
            if !matches {
                settled = false;
                if write
                    && spaces::window_space(*id) == Some(destination.1)
                    && !spaces::visible_desktops().contains(&destination)
                {
                    ax::set_frame(element.0, *target);
                }
            }
        }
        if write {
            self.attempts += 1;
            self.last_write = Some(now);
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
fn overlap(a: NSRect, b: NSRect) -> f64 {
    ((a.origin.x + a.size.width).min(b.origin.x + b.size.width) - a.origin.x.max(b.origin.x))
        .max(0.)
        * ((a.origin.y + a.size.height).min(b.origin.y + b.size.height)
            - a.origin.y.max(b.origin.y))
        .max(0.)
}
pub fn neighbor(source: u32, right: bool, screens: &[(u32, NSRect)]) -> Option<u32> {
    let from = screens.iter().find(|(id, _)| *id == source)?.1;
    let center = |r: NSRect| {
        (
            r.origin.x + r.size.width / 2.,
            r.origin.y + r.size.height / 2.,
        )
    };
    let (x, y) = center(from);
    screens
        .iter()
        .filter(|(id, r)| {
            *id != source
                && if right {
                    center(*r).0 > x + 1.
                } else {
                    center(*r).0 < x - 1.
                }
        })
        .min_by(|(aid, a), (bid, b)| {
            let metric = |r: NSRect| {
                let (cx, cy) = center(r);
                (cx - x).abs() + 0.25 * (cy - y).abs()
            };
            metric(*a).total_cmp(&metric(*b)).then_with(|| aid.cmp(bid))
        })
        .map(|(id, _)| *id)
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
        let (pid, id, element) = if automatic {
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
            if !ax::tileable(element.0)
                || ax::flag(element.0, "AXFullScreen")
                || ax::flag(element.0, "AXMinimized")
            {
                return Err(SAME_DESTINATION);
            }
            (pid, id, element)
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
                let pid: i32 = msg_send![app, processIdentifier];
                if pid == std::process::id() as i32 || ax::focus_is_protected(pid) {
                    return Err(crate::i18n::tr(
                        "Selecciona una ventana normal de otra aplicación.",
                    ));
                }
                let element = ax::application(pid)
                    .and_then(|app| ax::attr(app.0, "AXFocusedWindow"))
                    .ok_or(crate::i18n::tr("No hay una ventana activa."))?;
                let id = ax::window_id(element.0)
                    .ok_or(crate::i18n::tr("La ventana activa ya no está disponible."))?;
                if expected.is_some_and(|key| key != (pid, id))
                    || !ax::movable_standard(element.0)
                    || ax::flag(element.0, "AXFullScreen")
                    || ax::flag(element.0, "AXMinimized")
                {
                    return Err(crate::i18n::tr("Esta ventana no admite traslados."));
                }
                (pid, id, element)
            }
        };
        let fixed = !ax::resizable(element.0);
        if fixed && matches!(destination, Destination::Monitor(_)) {
            return Err(crate::i18n::tr("Esta ventana no admite traslados."));
        }
        let (position, size) = ax::geometry(element.0).ok_or(crate::i18n::tr(
            "No se puede leer la geometría de la ventana activa.",
        ))?;
        let ax_frame = NSRect::new(position, size);
        let original = ws::bounds(id).ok_or(crate::i18n::tr(
            "WindowServer no puede confirmar la ventana activa.",
        ))?;
        if (ax_frame.origin.x - original.origin.x).abs() > 4.
            || (ax_frame.origin.y - original.origin.y).abs() > 4.
        {
            return Err(crate::i18n::tr(
                "Espera a que la ventana termine de moverse antes de trasladarla.",
            ));
        }
        let native = spaces::window_space(id).ok_or(crate::i18n::tr(
            "La ventana está fijada a varios escritorios o no tiene un destino inequívoco.",
        ))?;
        let configuration = screen_configuration();
        let screens: Vec<_> = configuration
            .iter()
            .filter_map(|s| tile_manager::area(s.id).map(|area| (s.id, area)))
            .collect();
        let source_display = screens
            .iter()
            .max_by(|(_, a), (_, b)| overlap(original, *a).total_cmp(&overlap(original, *b)))
            .filter(|(_, r)| overlap(original, *r) > 0.)
            .map(|(id, _)| *id)
            .ok_or(crate::i18n::tr("La pantalla de origen no está disponible."))?;
        let source: Workspace = (source_display, native);
        if !spaces::visible_desktops().contains(&source) {
            return Err(crate::i18n::tr(
                "La ubicación de la ventana está cambiando; espera un instante.",
            ));
        }
        let (destination, monitor) = match destination {
            Destination::Background(target) => {
                if !spaces::desktop_ids_for_display(source_display).contains(&target)
                    || spaces::visible_desktops().iter().any(|&(_, s)| s == target)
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
                let space = spaces::visible_desktops()
                    .into_iter()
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
        let plan = manager.prepare_keyboard_transfer(
            defaults,
            (pid, id),
            source,
            destination,
            original,
            fixed,
        )?;

        // Keep AX inventory before the final guard on automatic transfers.
        // On keyboard sends defer it until capture has started, and skip it
        // entirely for a single window that reconciles on entry.
        let defer_tiles = interactive && !monitor && mode != Mode::DragFixture;
        let mut background_windows = if defer_tiles {
            Vec::new()
        } else {
            manager.keyboard_transfer_windows(&plan)
        };
        if automatic
            && (spaces::window_space(id) != Some(source.1)
                || ws::owned_visible_frame(pid, id).is_none()
                || ax::window_id(element.0) != Some(id)
                || crate::focus::secure_input()
                || crate::desktop_mode::active()
                || !spaces::visible_desktops().contains(&source)
                || !spaces::desktop_ids_for_display(source_display).contains(&destination.1)
                || spaces::visible_desktops()
                    .iter()
                    .any(|&(_, s)| s == destination.1)
                || unsafe {
                    let n: usize = msg_send![class!(NSEvent), pressedMouseButtons];
                    n
                } != 0)
        {
            return Err(SAME_DESTINATION);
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
        if defer_tiles && !instant {
            background_windows = manager.keyboard_transfer_windows(&plan);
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
            geometry_started: None,
            attempts: 0,
            confirmation: Confirmation::default(),
            monitor,
            background: None,
            background_windows,
            configuration,
            cause: crate::interaction_trace::Token::current(),
        })
    }
    fn configuration_matches(&self) -> bool {
        same_transfer_screens(
            &self.configuration,
            &screen_configuration(),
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
    pub fn arrived(&self) -> bool {
        self.configuration_matches()
            && ws::all_window_ids().is_some_and(|ids| ids.contains(&(self.pid, self.id)))
            && ax::window_id(self.element.0) == Some(self.id)
            && spaces::window_space(self.id) == Some(self.plan.destination.1)
    }
    pub fn poll(&mut self) -> Progress {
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
        let Some(identities) = ws::all_window_ids() else {
            self.confirmation.observe(false);
            return Progress::Waiting;
        };
        if !identities.contains(&(self.pid, self.id)) {
            return Progress::Failed(crate::i18n::tr(
                "La ventana se cerró o cambió de identidad durante el traslado.",
            ));
        }
        let buttons: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        if buttons != 0 && !self.instant {
            return Progress::Failed(crate::i18n::tr(
                "Traslado interrumpido por un gesto de ratón.",
            ));
        }
        let Some(area) = tile_manager::area(self.plan.destination.0) else {
            return Progress::Failed(crate::i18n::tr("El destino ya no está disponible."));
        };
        if spaces::destination(self.plan.destination.1).is_none() {
            return Progress::Failed(crate::i18n::tr("El destino ya no está disponible."));
        }
        if ax::window_id(self.element.0) != Some(self.id)
            || ax::flag(self.element.0, "AXFullScreen")
            || ax::flag(self.element.0, "AXMinimized")
        {
            return Progress::Failed(crate::i18n::tr(
                "La ventana ha cambiado durante el traslado.",
            ));
        }
        let current = spaces::window_space(self.id);
        let visible_move = self.monitor
            && interactive_moves()
            && current == Some(self.plan.source.1)
            && spaces::visible_desktops().contains(&self.plan.source)
            && spaces::visible_desktops().contains(&self.plan.destination);
        if current != Some(self.plan.destination.1) && !visible_move {
            self.confirmation.observe(false);
            return Progress::Waiting;
        }
        if self.monitor {
            let now = Instant::now();
            let retry_due = geometry_retry_due(
                self.attempts,
                self.geometry_started.map(|t| now.duration_since(t)),
            );
            if retry_due && self.attempts < 2 {
                ax::set_frame(self.element.0, self.plan.target);
                self.geometry_started = Some(now);
                self.attempts += 1;
                self.confirmation.observe(false);
                return Progress::Waiting;
            }
            let Some(frame) = ws::bounds(self.id) else {
                self.confirmation.observe(false);
                return Progress::Waiting;
            };
            if current != Some(self.plan.destination.1)
                || overlap(frame, area) < frame.size.width * frame.size.height * 0.5
            {
                self.confirmation.observe(false);
                return if self.started.elapsed() > Duration::from_secs(2) {
                    Progress::Failed(crate::i18n::tr(
                        "La aplicación no confirmó el cambio de pantalla.",
                    ))
                } else {
                    Progress::Waiting
                };
            }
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
    let visible = spaces::visible_desktops();
    let (pid, id, source, frame) = ws::tile_windows()
        .into_iter()
        .filter(|(pid, _, _)| *pid != std::process::id() as i32)
        .find_map(|(pid, id, frame)| {
            let space = spaces::window_space(id)?;
            let source = *visible.iter().find(|(_, native)| *native == space)?;
            let element = ax::window_for_id(pid, id)?;
            ax::tileable(element.0).then_some((pid, id, source, frame))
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
    let desktops = spaces::desktop_ids_for_display(source.0);
    for (index, space) in desktops.into_iter().enumerate() {
        if space == source.1 {
            continue;
        }
        let plan = manager
            .prepare_keyboard_transfer(
                Retained::as_ptr(&defaults) as Obj,
                (pid, id),
                source,
                (source.0, space),
                frame,
                false,
            )
            .map_err(|e| format!("Desktop {}: {e}", index + 1))?;
        if !plan
            .background_frames()
            .iter()
            .any(|(window, _)| *window == id)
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
            } else {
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
pub fn check_native_bridge() -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    if !space_moves_available() && !std::env::args().any(|a| a == "--check-manual-transfer") {
        return Err("Native Space transfer is unavailable".into());
    }
    let manual = std::env::args().any(|a| a == "--check-manual-transfer");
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
    if destinations.is_empty() {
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
                        "--corner-fixture" | "--custom-title-fixture" | "--stationary-fixture"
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
