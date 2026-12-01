//! Explicit work scenes. The regular tiler is never ticked to construct a review.
use super::*;
use crate::i18n::tr;
use std::rc::Rc;
use std::time::Duration;

mod transaction;

#[derive(Clone)]
pub(crate) struct SceneDisplay {
    pub uuid: String,
    pub name: String,
    pub desktop_uuid: Option<String>,
    pub distribution: String,
    pub bundles: Vec<String>,
    pub geometry: Option<SceneGeometry>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SceneGeometry {
    pub area: NSRect,
    pub frames: Vec<NSRect>,
    pub titles: Vec<String>,
    pub tiled: usize,
    pub groups: Vec<Vec<usize>>,
}

impl SceneDisplay {
    fn tiled(&self) -> usize {
        self.geometry
            .as_ref()
            .map_or(self.bundles.len(), |g| g.tiled)
    }

    fn floating(&self, slot: usize) -> bool {
        slot >= self.tiled()
            && self
                .geometry
                .as_ref()
                .is_some_and(|g| !g.groups.iter().any(|group| group.contains(&slot)))
    }
}

/// A live match for one ordinal slot; never written to preferences.
pub(crate) struct SceneWindow {
    pub(crate) id: u32,
    pid: i32,
    element: ax::Owned,
}

impl SceneWindow {
    pub(crate) fn matches(&self, candidate: &SceneCandidate) -> bool {
        self.id == candidate.id
            && self.pid == candidate.pid
            && unsafe { ax::CFEqual(self.element.0, candidate.element.0) }
    }
}

pub(crate) struct SceneCapture {
    pub profile: crate::scene_library::Profile,
    pub displays: Vec<SceneDisplay>,
    pub windows: Vec<SceneWindow>,
}

pub(crate) struct SceneCandidate {
    pub id: u32,
    pub label: String,
    pub title: String,
    pub app_name: Option<String>,
    pub frame: NSRect,
    pid: i32,
    source: Workspace,
    element: ax::Owned,
}

impl SceneCandidate {
    pub(crate) fn live_identity(&self) -> SceneWindow {
        SceneWindow {
            id: self.id,
            pid: self.pid,
            element: self.element.clone(),
        }
    }
}
pub(crate) struct SceneRow {
    pub display: String,
    pub slot: usize,
    pub bundle: String,
    pub title: Option<String>,
    pub frame: Option<NSRect>,
    pub available: bool,
    pub local_candidates: usize,
    pub candidates: Vec<Rc<SceneCandidate>>,
}
pub(crate) struct SceneReview {
    pub rows: Vec<SceneRow>,
    pub(crate) displays: Vec<SceneDisplay>,
    destinations: Vec<Option<(Workspace, NSRect)>>,
    inventory: Vec<InventoryWindow>,
    context: SceneContext,
    areas: Vec<(Workspace, NSRect)>,
}

impl SceneReview {
    pub(crate) fn same_destinations(&self, other: &Self) -> bool {
        self.context == other.context && self.destinations == other.destinations
    }

    pub(crate) fn context(&self) -> &SceneContext {
        &self.context
    }

    fn participating<'a>(
        &'a self,
        choices: &'a [Option<u32>],
    ) -> impl Iterator<Item = Workspace> + 'a {
        let mut offset = 0;
        self.displays
            .iter()
            .zip(&self.destinations)
            .filter_map(move |(display, destination)| {
                let slots = &choices[offset..offset + display.bundles.len()];
                offset += slots.len();
                destination
                    .filter(|_| slots.is_empty() || slots.iter().any(Option::is_some))
                    .map(|(key, _)| key)
            })
    }

    pub(crate) fn has_empty_destination(&self) -> bool {
        self.displays
            .iter()
            .zip(&self.destinations)
            .any(|(d, dest)| d.bundles.is_empty() && dest.is_some())
    }

    pub(crate) fn has_unavailable_destinations(&self) -> bool {
        self.destinations.contains(&None)
    }

    fn extras<'a>(
        &'a self,
        choices: &'a [Option<u32>],
    ) -> impl Iterator<Item = &'a InventoryWindow> {
        let destinations: HashSet<_> = self.participating(choices).collect();
        let selected: HashSet<_> = choices.iter().flatten().copied().collect();
        self.inventory
            .iter()
            .filter(move |w| destinations.contains(&w.source) && !selected.contains(&w.id))
    }

    pub(crate) fn extra_count(&self, choices: &[Option<u32>]) -> usize {
        self.extras(choices).count()
    }

    pub(crate) fn adds_extras(
        &self,
        choices: &[Option<u32>],
        confirmed: &Self,
        previous: &[Option<u32>],
    ) -> bool {
        let allowed: HashMap<_, _> = confirmed.extras(previous).map(|w| (w.id, w)).collect();
        self.extras(choices).any(|now| {
            !allowed.get(&now.id).is_some_and(|old| {
                old.pid == now.pid
                    && old.source == now.source
                    && unsafe { ax::CFEqual(old.element.0, now.element.0) }
            })
        })
    }
}

// Distinct from NSScreen.mainScreen, which follows the key window.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
}

fn main_display_id() -> u32 {
    unsafe { CGMainDisplayID() }
}

#[derive(PartialEq)]
pub(crate) struct SceneContext {
    /// Every physical screen, in display-id order.
    screens: Vec<crate::native::ScreenGeometry>,
    /// Every normal desktop of every physical screen, in display-id order.
    desktops: Vec<Workspace>,
    main: u32,
    main_uuid: String,
}

impl SceneContext {
    pub(crate) fn read() -> Result<Self, String> {
        // Full inventory first: window membership is classified against every
        // physical area, so a window that crosses a display limit or a shared
        // Space is resolved by real overlap instead of by elimination.
        let inventory = spaces::desktop_inventory()
            .filter(|inventory| inventory.complete)
            .ok_or_else(stale)?;
        let main = main_display_id();
        let screens = crate::native::screen_configuration();
        let main_uuid = spaces::display_uuid(main).ok_or_else(stale)?;
        let desktops = inventory.normal;
        // The scene owns the main display alone: it must be present exactly
        // once and expose exactly one normal desktop.
        if screens.iter().filter(|screen| screen.id == main).count() != 1
            || desktops
                .iter()
                .filter(|(display, _)| *display == main)
                .count()
                != 1
        {
            return Err(stale());
        }
        Ok(Self {
            screens,
            desktops,
            main,
            main_uuid,
        })
    }

    /// Physical screens observed with this context, main included.
    pub(crate) fn physical_screens(&self) -> usize {
        self.screens.len()
    }

    /// UUID of the display that was main for this context.
    pub(crate) fn main_uuid(&self) -> &str {
        &self.main_uuid
    }

    pub(crate) fn is_current(&self) -> bool {
        !crate::ui::geometry_barrier_pending() && self.matches_native()
    }

    fn matches_native(&self) -> bool {
        Self::read().is_ok_and(|context| context == *self)
    }

    /// A shared native Space or a minimized AX window alone cannot authorize
    /// an app-wide unhide. Require a unique physical owner in Quartz coordinates.
    pub(crate) fn owns_frame(&self, id: u32, frame: NSRect) -> bool {
        spaces::window_space(id).is_some_and(|s| self.contains_space(s))
            && self.main_owns_rect(frame)
    }
    fn main_owns_rect(&self, frame: NSRect) -> bool {
        let Some(main) = self.screens.iter().find(|s| s.id == self.main) else {
            return false;
        };
        let height = main.frame.size.height;
        let coverage = overlap(frame, appkit(main.frame, height));
        coverage > 0.
            && self
                .screens
                .iter()
                .filter(|s| s.id != self.main)
                .all(|s| overlap(frame, appkit(s.frame, height)) < coverage)
    }
    pub(crate) fn owns_element(&self, id: u32, window: ax::Cf) -> bool {
        scene_element_frame(id, window).is_some_and(|frame| self.owns_frame(id, frame))
    }

    pub(crate) fn contains_space(&self, space: u64) -> bool {
        self.desktops.contains(&(self.main, space))
    }
}

// A minimized window has no writable geometry. Ask for the restore rectangle
// of the exact retained element if its window no longer has compositor bounds.
fn scene_element_frame(id: u32, window: ax::Cf) -> Option<NSRect> {
    if ax::window_id(window) != Some(id) {
        return None;
    }
    ax::geometry(window)
        .map(|(p, s)| NSRect::new(p, s))
        .or_else(|| {
            ax::flag(window, "AXMinimized")
                .then(|| {
                    ws::bounds(id).or_else(|| {
                        ax::reported_position_size(window).map(|(p, s)| NSRect::new(p, s))
                    })
                })
                .flatten()
        })
}

struct Screen {
    uuid: String,
    name: String,
    visible: Option<(Workspace, NSRect)>,
    tiling: bool,
}
fn screens(defaults: Obj, context: &SceneContext) -> Result<Vec<Screen>, String> {
    let mut result = Vec::new();
    unsafe {
        let all: Obj = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![all, count];
        for i in 0..count {
            let screen: Obj = msg_send![all,objectAtIndex:i];
            let desc: Obj = msg_send![screen, deviceDescription];
            let number: Obj =
                msg_send![desc,objectForKey:objc2_foundation::ns_string!("NSScreenNumber")];
            let id: u32 = msg_send![number, unsignedIntValue];
            let uuid = spaces::display_uuid(id).ok_or_else(stale)?;
            if result.iter().any(|s: &Screen| s.uuid == uuid) {
                return Err(stale());
            }
            let name: Retained<NSString> = msg_send![screen, localizedName];
            let visible = match context.desktops.iter().copied().find(|w| w.0 == id) {
                Some(key) => Some((key, area(id).ok_or_else(stale)?)),
                None => None, // A full-screen app is not a normal desktop.
            };
            let tiling =
                visible.is_some_and(|(w, _)| pref(defaults, &format!("tile.off.{}", w.1)) == 0);
            result.push(Screen {
                uuid,
                name: name.to_string(),
                visible,
                tiling,
            });
        }
    }
    if result
        .iter()
        .filter(|screen| screen.visible.is_some())
        .count()
        != context.desktops.len()
    {
        return Err(stale());
    }
    Ok(result)
}
fn stale() -> String {
    tr("La pantalla o sus ventanas han cambiado. Pulsa Revisar.").into()
}
fn bundle(pid: i32) -> Option<String> {
    unsafe {
        let app: Obj =
            msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier:pid];
        if app.is_null() || msg_send![app, isHidden] {
            return None;
        }
    }
    crate::tile_rules::application_id(pid).filter(|id| !ax::transient_system_bundle(id))
}

pub(crate) fn scene_title(element: ax::Cf) -> String {
    ax::attr(element, "AXTitle")
        .and_then(owned_title)
        .filter(|s| s.len() <= 1024 && !s.chars().any(char::is_control))
        .unwrap_or_default()
}

fn scene_live_frame(
    id: u32,
    element: ax::Cf,
    areas: &[(Workspace, NSRect)],
) -> Option<(Workspace, NSRect)> {
    if ax::window_id(element) != Some(id) || ws::ordered_in(id) == Some(false) {
        return None;
    }
    let (p, s) = ax::geometry(element)?;
    let frame = NSRect::new(p, s);
    let space = workspace_at_frame(spaces::window_space(id)?, frame, areas)?;
    Some((space, frame))
}
pub(super) fn configured_grid(defaults: Obj) -> Grid {
    (pref(defaults, "tile.grid.enabled") != 0).then(|| {
        (
            grid_count(defaults, "tile.grid.columns", 120, 240),
            grid_count(defaults, "tile.grid.rows", 6, 60),
        )
    })
}

pub(super) type Grid = Option<(u32, u32)>;

#[derive(Clone)]
pub(super) struct SceneLayout {
    pub configured: Grid,
    pub grid: Grid,
    pub area: NSRect,
    pub model: Desktop,
    pub frames: HashMap<u32, NSRect>,
    pub unchanged_focus: Option<u32>,
}

fn focused_window() -> Option<u32> {
    unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Obj = msg_send![workspace, frontmostApplication];
        (!app.is_null())
            .then(|| msg_send![app, processIdentifier])
            .and_then(ax::focused_id)
    }
}

#[derive(Clone)]
struct InventoryWindow {
    id: u32,
    pid: i32,
    application: String,
    source: Workspace,
    frame: NSRect,
    element: ax::Owned,
    resizable: bool,
}

#[derive(Clone, Copy)]
struct Placement {
    id: u32,
    before: NSRect,
    after: NSRect,
    destination: Workspace,
    floating: bool,
}

type SceneFrames = HashMap<Workspace, (NSRect, HashMap<u32, NSRect>)>;
type SceneWindows = HashMap<u32, (Rc<SceneCandidate>, Workspace)>;

struct SceneGroup {
    active: u32,
    members: Vec<u32>,
    previous: Option<u32>,
    requested: bool,
}

const TRANSACTION_LIMIT: Duration = Duration::from_secs(30);

enum ApplyPhase {
    Place(usize),
    Frames(usize, Instant),
    Minimize(usize),
    Minimized(usize, Instant),
    Order,
    VerifyOrder(Instant),
    Verify(Instant),
    Drain(Instant),
    Undo,
    RestoreExtras {
        remaining: usize,
        requested: bool,
        until: Instant,
    },
    UndoOrder(Instant),
    VerifyUndo(Instant),
}

pub(crate) struct SceneApply {
    phase: ApplyPhase,
    deadline: Instant,
    areas: Vec<(Workspace, NSRect)>,
    context: SceneContext,
    destinations: HashSet<Workspace>,
    chosen: SceneWindows,
    writes: Vec<Placement>,
    touched: Vec<(usize, Option<(Workspace, NSRect)>)>,
    extras: Vec<InventoryWindow>,
    minimizes: usize,
    groups: Vec<SceneGroup>,
    proposals: HashMap<Workspace, Desktop>,
    layouts: SceneFrames,
    base_grid: Grid,
    failure: Option<String>,
    pub(super) previous: Option<organization::Previous>,
    pub(crate) reverting: bool,
}

fn translated_frame(frame: NSRect, from: NSRect, to: NSRect) -> NSRect {
    rect(
        frame.origin.x - from.origin.x + to.origin.x,
        frame.origin.y - from.origin.y + to.origin.y,
        frame.size.width,
        frame.size.height,
    )
}

pub(crate) fn planned_groups(
    g: &SceneGeometry,
    slots: &mut [Option<u32>],
) -> Vec<crate::tiling::Group> {
    let mut groups = Vec::with_capacity(g.groups.len());
    for group in &g.groups {
        let leaf = *group.iter().find(|&&slot| slot < g.tiled).unwrap();
        let members: Vec<_> = group.iter().filter_map(|&slot| slots[slot]).collect();
        let Some(active) = slots[leaf].or_else(|| members.first().copied()) else {
            continue;
        };
        slots[leaf] = Some(active);
        if members.len() > 1 {
            groups.push(crate::tiling::Group {
                active: members.iter().position(|&id| id == active).unwrap(),
                members,
            });
        }
    }
    groups
}

fn group_front(stack: &[(i32, u32)], members: &[u32]) -> Option<u32> {
    let mut group = stack
        .iter()
        .map(|&(_, id)| id)
        .filter(|id| members.contains(id));
    let front = group.next()?;
    (group.count() == members.len() - 1).then_some(front)
}

fn extra_error(window: &InventoryWindow) -> String {
    crate::tr_format!(
        "{}: macOS no permitió minimizar una ventana que sobra. Revisa la escena.",
        "{}: macOS would not minimize an extra window. Review the scene.",
        window.application
    )
}

fn placement_error(window: &SceneCandidate) -> String {
    crate::tr_format!(
        "{}: macOS no confirmó el marco o el escritorio de destino.",
        "{}: macOS did not confirm the frame or destination desktop.",
        window.app_name.as_deref().unwrap_or(tr("Ventana"))
    )
}
impl Manager {
    pub(crate) fn scene_waiting_for_space(&mut self) -> bool {
        self.waiting_for_space(Instant::now())
            || self.space_reentry.is_some()
            || self.settling_space()
    }

    fn scene_guard(&mut self, defaults: Obj) -> Result<(), String> {
        if pref(defaults, "tile.enabled") == 0 {
            return Err(tr("Activa Mosaico en Ajustes para usar escenas de trabajo.").into());
        }
        if !ax::trusted() {
            return Err(tr("Concede Accesibilidad para usar escenas de trabajo.").into());
        }
        crate::desktop_mode::refresh();
        let now = Instant::now();
        if self.presentation_blocks_input() || self.waiting_for_space(now) {
            return Err(tr("Espera a que termine el cambio de escritorio.").into());
        }
        if self.drag.is_some()
            || self.tab_drag.is_some()
            || self
                .pending_drop
                .as_ref()
                .is_some_and(|drop| now < drop.expires)
            || self.handoffs.values().any(|handoff| now < handoff.expires)
        {
            return Err(tr("Termina el gesto de mosaico antes de continuar.").into());
        }
        if crate::focus::secure_input() {
            return Err(tr("Hay una entrada segura activa; termina ese cuadro de diálogo.").into());
        }
        Ok(())
    }

    pub(crate) fn restrict_scene_fixture(&mut self) {
        self.scene_fixture_only = true;
    }

    fn scene_inventory(
        &self,
        areas: &[(Workspace, NSRect)],
    ) -> Result<Vec<InventoryWindow>, String> {
        // One compositor snapshot proves identity for retained group members
        // and discovers ordinary and floating windows not yet in the model.
        let own_pid = std::process::id() as i32;
        let mut visible = ws::transition_windows().ok_or_else(stale)?;
        visible.retain(|w| {
            w.pid > 0
                && w.pid != own_pid
                && !self.inactive_tabs.contains(&w.id)
                && (self
                    .windows
                    .get(&w.id)
                    .is_some_and(|known| known.pid == w.pid)
                    || (!self.scene_fixture_only
                        && w.onscreen
                        && matches!(w.layer, 0 | 3)
                        && w.frame.is_some()))
        });
        visible.sort_unstable_by_key(|w| (w.pid, w.id));
        let mut windows = Vec::new();
        for rows in visible.chunk_by(|a, b| a.pid == b.pid) {
            let pid = rows[0].pid;
            let Some(app) = bundle(pid) else { continue };
            let inventory = std::cell::OnceCell::new();
            for row in rows {
                let id = row.id;
                let Some(element) = self
                    .windows
                    .get(&id)
                    .filter(|w| w.pid == pid)
                    .map(|w| &w.element)
                    .or_else(|| {
                        inventory
                            .get_or_init(|| ax::window_inventory(pid))
                            .as_ref()?
                            .windows
                            .get(&id)
                    })
                else {
                    continue;
                };
                let Some((source, frame)) = scene_live_frame(id, element.0, areas) else {
                    continue;
                };
                if !ax::movable_standard(element.0) {
                    continue;
                }
                windows.push(InventoryWindow {
                    id,
                    pid,
                    application: app.clone(),
                    source,
                    frame,
                    resizable: ax::resizable(element.0),
                    element: element.clone(),
                });
            }
        }
        Ok(windows)
    }

    pub(crate) fn capture_scene_group_fixture(
        &mut self,
        defaults: Obj,
        ids: &[u32],
    ) -> Result<SceneCapture, String> {
        let key = self.windows[&ids[0]].space;
        let area = area(key.0).ok_or_else(stale)?;
        let mut desktop = self.desktops[&key].clone();
        let mut selected = ids[0];
        for &id in &ids[1..] {
            desktop = desktop
                .proposed_drop(id, DropIntent::Group(selected), area, 10.)
                .ok_or_else(|| {
                    format!(
                        "Fixture: no se pudo agrupar {id} sobre {selected} ({:?}).",
                        desktop.order
                    )
                })?;
            selected = id;
        }
        if let [first, _, last] = ids {
            if !desktop.reorder_tab(*last, 0) || desktop.select_tab(*first).is_none() {
                return Err(
                    "Fixture: no se pudo ordenar o seleccionar la pestaña del grupo.".into(),
                );
            }
        }
        let frames = desktop.window_frames(area, 10.);
        for (id, frame) in hidden_tab_frames(&desktop, &frames)
            .into_iter()
            .chain(frames)
        {
            if !ax::set_frame(self.windows[&id].element.0, frame) {
                return Err(format!("Fixture: AX rechazó el marco de la pestaña {id}."));
            }
        }
        self.desktops.insert(key, desktop);
        self.capture_scene(defaults)
            .map_err(|why| format!("Fixture de grupo: {why}"))
    }

    pub(crate) fn capture_scene(&mut self, defaults: Obj) -> Result<SceneCapture, String> {
        // Saving reads the committed layout; it does not place windows. Verify
        // every member live instead of waiting for the global placement barrier.
        self.scene_guard(defaults)?;
        let context = SceneContext::read()?;
        let screens = screens(defaults, &context)?;
        let areas: Vec<_> = screens.iter().filter_map(|s| s.visible).collect();
        let inventory = self.scene_inventory(&areas)?;
        let desktops = spaces::settings_desktops();
        let by_id: HashMap<_, _> = inventory.iter().map(|w| (w.id, w)).collect();
        let mut capture = SceneCapture {
            profile: crate::scene_library::Profile::for_count(context.physical_screens())
                .ok_or_else(stale)?,
            displays: Vec::new(),
            windows: Vec::new(),
        };
        for s in screens {
            let Some((key, area)) = s.visible else {
                continue;
            };
            // The scene owns the main display alone; other physical screens
            // keep their own windows and are never written from here.
            if s.uuid != context.main_uuid() {
                continue;
            }
            let desktop = s.tiling.then(|| self.desktops.get(&key)).flatten();
            let mut projection = None;
            if let Some(model) = desktop {
                // Model membership can lag a native minimize, move, or close.
                // Project only confirmed withdrawals onto a copy; a failed
                // AX lookup must not silently delete a still-visible tab.
                let missing = model
                    .order
                    .iter()
                    .chain(model.groups().iter().flat_map(|g| &g.members))
                    .copied()
                    .filter(|id| by_id.get(id).is_none_or(|w| w.source != key));
                for id in missing {
                    if !by_id.contains_key(&id)
                        && !self.inactive_tabs.contains(&id)
                        && !self.windows.get(&id).is_some_and(|w| {
                            ax::flag(w.element.0, "AXMinimized")
                                || ws::ordered_in(id) == Some(false)
                                || if ws::owner_pid(id) == Some(w.pid) {
                                    spaces::window_space(id).is_some_and(|space| space != key.1)
                                        || crate::tile_rules::application_id(w.pid)
                                            .as_deref()
                                            .is_some_and(ax::transient_system_bundle)
                                } else {
                                    ax::destroyed(w.element.0)
                                }
                        })
                    {
                        return Err(stale());
                    }
                    projection.get_or_insert_with(|| model.clone()).remove(id);
                }
            }
            let desktop = projection.as_ref().or(desktop);
            let mut order = desktop.map_or_else(Vec::new, |d| d.order.clone());
            let tiled = order.len();
            let mut groups = Vec::new();
            if let Some(d) = desktop {
                for group in d.groups().iter().filter(|group| group.members.len() > 1) {
                    let active = group.leaf().ok_or_else(stale)?;
                    let leaf = order
                        .iter()
                        .position(|id| *id == active)
                        .ok_or_else(stale)?;
                    let mut slots = Vec::with_capacity(group.members.len());
                    for &id in &group.members {
                        slots.push(if id == active {
                            leaf
                        } else {
                            order.push(id);
                            order.len() - 1
                        });
                    }
                    groups.push(slots);
                }
            }
            let mut included: HashSet<_> = order.iter().copied().collect();
            order.extend(inventory.iter().filter_map(|w| {
                (w.source == key && context.main_owns_rect(w.frame) && included.insert(w.id))
                    .then_some(w.id)
            }));
            if order.is_empty() && self.scene_fixture_only {
                continue;
            }
            let mut bundles = Vec::with_capacity(order.len());
            let mut frames = Vec::with_capacity(order.len());
            let mut titles = Vec::with_capacity(order.len());
            for id in order {
                let w = by_id
                    .get(&id)
                    .filter(|w| w.source == key && context.main_owns_rect(w.frame))
                    .ok_or_else(stale)?;
                bundles.push(w.application.clone());
                frames.push(w.frame);
                titles.push(scene_title(w.element.0));
                capture.windows.push(SceneWindow {
                    id,
                    pid: w.pid,
                    element: w.element.clone(),
                });
            }
            capture.displays.push(SceneDisplay {
                uuid: s.uuid,
                name: s.name,
                desktop_uuid: desktops
                    .iter()
                    .find(|d| d.display_id == Some(key.0) && d.id == key.1)
                    .and_then(|d| d.uuid.clone()),
                distribution: if tiled == 0 {
                    String::new()
                } else {
                    desktop
                        .and_then(|d| d.save_scene_distribution(area))
                        .ok_or_else(stale)?
                },
                bundles,
                geometry: Some(SceneGeometry {
                    area,
                    frames,
                    titles,
                    tiled,
                    groups,
                }),
            });
        }
        if capture.displays.is_empty() {
            return Err(crate::tr_format!(
                "No hay ventanas compatibles para guardar.",
                "There are no compatible windows to save."
            ));
        }
        if !context.is_current() {
            return Err(stale());
        }
        Ok(capture)
    }
    pub(crate) fn review_scene(
        &mut self,
        defaults: Obj,
        displays: &[SceneDisplay],
    ) -> Result<SceneReview, String> {
        self.review_scoped(defaults, displays, false)
    }
    pub(crate) fn review_entry(
        &mut self,
        defaults: Obj,
        entry: &crate::scene_library::Entry,
    ) -> Result<SceneReview, String> {
        self.review_scoped(defaults, &entry.displays, entry.profile.is_some())
    }
    fn review_scoped(
        &mut self,
        defaults: Obj,
        displays: &[SceneDisplay],
        portable: bool,
    ) -> Result<SceneReview, String> {
        self.scene_guard(defaults)?;
        let context = SceneContext::read()?;
        let screens = screens(defaults, &context)?;
        let areas: Vec<_> = screens.iter().filter_map(|s| s.visible).collect();
        let display = if portable {
            let [d] = displays else { return Err(stale()) };
            d
        } else {
            displays.iter().find(|d| d.uuid == context.main_uuid()).ok_or_else(|| crate::tr_format!(
                "Esta escena no contiene la pantalla principal actual. Guarda una variante para esta configuración.",
                "This scene does not contain the current main display. Save a variant for this configuration."
            ))?
        };
        let mut projected = display.clone();
        projected.uuid.clone_from(&context.main_uuid);
        let displays = vec![projected];
        let needed: HashSet<_> = displays
            .iter()
            .flat_map(|d| d.bundles.iter().map(String::as_str))
            .collect();
        let mut candidates: HashMap<String, Vec<(Rc<SceneCandidate>, bool)>> = HashMap::new();
        let mut inventory = self.scene_inventory(&areas)?;
        inventory.retain(|w| w.source.0 == context.main && context.main_owns_rect(w.frame));
        for w in inventory
            .iter()
            .filter(|w| needed.contains(w.application.as_str()))
        {
            let Some(screen) = screens
                .iter()
                .find(|s| s.visible.is_some_and(|(key, _)| key == w.source))
            else {
                continue;
            };
            let title = scene_title(w.element.0);
            let app_name = app_name(w.pid);
            let name = if title.is_empty() {
                app_name.as_deref().unwrap_or(&w.application)
            } else {
                &title
            };
            let label = format!("{name} · {} · #{}", screen.name, w.id);
            candidates.entry(w.application.clone()).or_default().push((
                Rc::new(SceneCandidate {
                    app_name,
                    id: w.id,
                    frame: w.frame,
                    pid: w.pid,
                    source: w.source,
                    element: w.element.clone(),
                    title,
                    label,
                }),
                w.resizable,
            ));
        }
        let mut rows = Vec::new();
        let mut destinations = Vec::new();
        for display in &displays {
            let screen = screens.iter().find(|s| s.uuid == display.uuid);
            let destination = screen
                .filter(|s| s.tiling || display.tiled() == 0)
                .and_then(|s| s.visible);
            destinations.push(destination);
            for (index, bundle) in display.bundles.iter().enumerate() {
                let mut choices = destination.map_or_else(Vec::new, |_| {
                    candidates
                        .get(bundle)
                        .into_iter()
                        .flatten()
                        .filter(|(_, resizable)| *resizable || display.floating(index))
                        .map(|(c, _)| c.clone())
                        .collect()
                });
                let local_candidates = destination.map_or(0, |(key, _)| {
                    choices.sort_by_key(|c| (c.source != key, self.floating.contains(&c.id)));
                    choices.partition_point(|c| c.source == key)
                });
                rows.push(SceneRow {
                    display: screen.map_or(&display.name, |s| &s.name).clone(),
                    slot: index + 1,
                    bundle: bundle.clone(),
                    title: display.geometry.as_ref().map(|g| g.titles[index].clone()),
                    frame: display
                        .geometry
                        .as_ref()
                        .zip(destination)
                        .map(|(g, (_, area))| translated_frame(g.frames[index], g.area, area)),
                    available: destination.is_some(),
                    local_candidates,
                    candidates: choices,
                });
            }
        }
        if !context.is_current() {
            return Err(stale());
        }
        Ok(SceneReview {
            rows,
            displays,
            destinations,
            inventory,
            context,
            areas,
        })
    }
    pub(crate) fn prepare_scene(
        &mut self,
        defaults: Obj,
        review: &SceneReview,
        choices: &[Option<u32>],
    ) -> Result<SceneApply, String> {
        if self.space_reentry.is_some() || self.settling_space() {
            return Err(tr("Espera a que termine el cambio de escritorio.").into());
        }
        let fresh = self.review_scene(defaults, &review.displays)?;
        if !review.same_destinations(&fresh) || choices.len() != review.rows.len() {
            return Err(stale());
        }
        if fresh.adds_extras(choices, review, choices) {
            return Err(crate::tr_format!(
                "Han cambiado las ventanas que se minimizarán. Vuelve a revisar la escena.",
                "The windows to minimize have changed. Review the scene again.",
            ));
        }
        let extras: Vec<_> = fresh.extras(choices).cloned().collect();
        if !extras.is_empty() && choices.iter().any(Option::is_none) {
            return Err(crate::tr_format!(
                "Faltan ventanas para completar la escena. No se ha movido ni minimizado ninguna ventana.",
                "Windows are missing from the scene. No windows were moved or minimized."
            ));
        }
        if let Some(window) = extras
            .iter()
            .find(|w| !ax::can_minimize_window(w.element.0))
        {
            if self.scene_fixture_only {
                eprintln!("Ventana {}: AXMinimized no admite escritura.", window.id);
            }
            return Err(extra_error(window));
        }
        let mut chosen = HashMap::new();
        let mut proposals: HashMap<Workspace, Desktop> = HashMap::new();
        let mut offset = 0;
        for (d, destination) in review.displays.iter().zip(&review.destinations) {
            let range = offset..offset + d.bundles.len();
            offset = range.end;
            let Some((key, _)) = *destination else {
                if choices[range].iter().any(Option::is_some) {
                    return Err(stale());
                }
                continue;
            };
            if range.is_empty() {
                proposals
                    .entry(key)
                    .or_insert_with(|| self.desktops.get(&key).cloned().unwrap_or_default());
            }
            for i in range {
                let Some(id) = choices[i] else { continue };
                let before = review.rows[i]
                    .candidates
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or_else(stale)?;
                let now = fresh.rows[i]
                    .candidates
                    .iter()
                    .find(|c| {
                        c.id == id
                            && c.pid == before.pid
                            && c.source == before.source
                            && unsafe { ax::CFEqual(c.element.0, before.element.0) }
                    })
                    .ok_or_else(stale)?;
                if chosen.insert(id, (now.clone(), key)).is_some() {
                    return Err(tr("No uses la misma ventana en dos puestos.").into());
                }
                proposals
                    .entry(key)
                    .or_insert_with(|| self.desktops.get(&key).cloned().unwrap_or_default());
            }
        }
        if proposals.is_empty() {
            return Err(tr("Asigna al menos una ventana para aplicar la escena.").into());
        }
        for (&id, (candidate, to)) in &chosen {
            let from = candidate.source;
            if from != *to {
                proposals
                    .entry(from)
                    .or_insert_with(|| self.desktops.get(&from).cloned().unwrap_or_default())
                    .remove(id);
            }
        }
        let destinations: HashSet<_> = fresh.participating(choices).collect();
        let areas = fresh.areas;
        let mut writes = Vec::with_capacity(chosen.len());
        let mut layouts = HashMap::new();
        let base_grid = configured_grid(defaults);
        offset = 0;
        for (d, destination) in review.displays.iter().zip(&review.destinations) {
            let range = offset..offset + d.bundles.len();
            offset = range.end;
            let Some((key, area)) = *destination else {
                continue;
            };
            if !range.is_empty() && choices[range.clone()].iter().all(Option::is_none) {
                continue;
            }
            if !areas.contains(&(key, area)) {
                return Err(stale());
            }
            let model = proposals.get_mut(&key).unwrap();
            let tiled = d.tiled();
            let mut exact_frames = HashMap::new();
            let original = &choices[range];
            let mut slots = original.to_vec();
            let groups = d
                .geometry
                .as_ref()
                .map_or_else(Vec::new, |g| planned_groups(g, &mut slots));
            let mut next = Desktop::configured(model.layout, model.grid);
            next.max_group_tabs = max_group_tabs(defaults);
            if slots[..tiled].iter().any(Option::is_some) {
                if !next.restore_scene_distribution(&d.distribution, &slots[..tiled]) {
                    return Err(stale());
                }
                if d.geometry.is_some() {
                    next.grid = crate::scene_library::ordinal_desktop(d)
                        .ok_or_else(stale)?
                        .grid;
                }
                next.install_scene_groups(groups);
            }
            next.set_minimum_sizes(&self.minimum_sizes);
            *model = next;
            let mut frames = model.window_frames(area, 10.);
            if frames.len() != model.order.len() {
                return Err(stale());
            }
            let hidden = hidden_tab_frames(model, &frames);
            frames.extend(hidden);
            let derived: HashMap<_, _> = frames.into_iter().collect();
            let exact = d.geometry.as_ref().filter(|g| {
                g.area.size == area.size
                    && original[..tiled].iter().all(Option::is_some)
                    && g.groups
                        .iter()
                        .all(|group| group.iter().all(|&i| original[i].is_some()))
            });
            for (slot, id) in original
                .iter()
                .enumerate()
                .filter_map(|(i, id)| id.map(|id| (i, id)))
            {
                let candidate = &chosen[&id].0;
                let (source, old) =
                    scene_live_frame(id, candidate.element.0, &areas).ok_or_else(stale)?;
                if candidate.source != source {
                    return Err(stale());
                }
                let floating = d.floating(slot);
                let target = if floating {
                    let g = d.geometry.as_ref().unwrap();
                    if g.area.size == area.size {
                        translated_frame(g.frames[slot], g.area, area)
                    } else {
                        restoration_frame(g.frames[slot], g.area, area)
                    }
                } else if let Some(g) = exact {
                    translated_frame(g.frames[slot], g.area, area)
                } else {
                    *derived.get(&id).ok_or_else(stale)?
                };
                let target = ax::integral_frame(target);
                if !fresh.context.main_owns_rect(target)
                    || workspace_at_frame(key.1, target, &areas) != Some(key)
                    || (!floating
                        && (target.size.width < 80.
                            || target.size.height < 60.
                            || self.minimum_sizes.get(&id).is_some_and(|min| {
                                target.size.width + 1. < min.width
                                    || target.size.height + 1. < min.height
                            })))
                    || (target.size != old.size && !ax::resizable(candidate.element.0))
                {
                    return Err(tr("Esta distribución no cabe. Elige otra plantilla.").into());
                }
                if !floating && exact.is_some() {
                    exact_frames.insert(id, target);
                }
                writes.push(Placement {
                    id,
                    before: old,
                    after: target,
                    destination: key,
                    floating,
                });
            }
            if d.geometry.is_some() {
                layouts.insert(key, (area, exact_frames));
            }
        }
        let mut groups: Vec<_> = proposals
            .values()
            .flat_map(Desktop::groups)
            .filter_map(|g| {
                let active = g.leaf().filter(|id| chosen.contains_key(id))?;
                (g.members.len() > 1).then_some((active, &g.members))
            })
            .collect();
        groups.sort_unstable_by_key(|&(active, _)| active);
        let groups = if groups.is_empty() {
            Vec::new()
        } else {
            let stack = ws::visible_stack().ok_or_else(stale)?;
            groups
                .into_iter()
                .map(|(active, members)| SceneGroup {
                    active,
                    members: members.clone(),
                    previous: group_front(&stack, members),
                    requested: false,
                })
                .collect()
        };
        if !fresh.context.is_current() {
            return Err(stale());
        }
        Ok(SceneApply {
            phase: ApplyPhase::Place(0),
            deadline: Instant::now() + TRANSACTION_LIMIT,
            context: fresh.context,
            previous: destinations
                .iter()
                .next()
                .and_then(|&key| self.organization_before(key, Some(defaults))),
            reverting: false,
            destinations,
            areas,
            touched: Vec::with_capacity(writes.len()),
            chosen,
            writes,
            extras,
            minimizes: 0,
            groups,
            proposals,
            layouts,
            base_grid,
            failure: None,
        })
    }

    fn commit_scene(&mut self, defaults: Obj, apply: &mut SceneApply, captured_focus: Option<u32>) {
        let SceneApply {
            writes,
            chosen,
            areas,
            extras,
            proposals,
            layouts,
            base_grid,
            ..
        } = apply;
        for p in writes {
            self.cancel_window_placement(p.id);
            let candidate = &chosen[&p.id].0;
            let area = areas.iter().find(|(k, _)| *k == p.destination).unwrap().1;
            if self
                .windows
                .get(&p.id)
                .is_some_and(|w| w.pid != candidate.pid)
            {
                self.forget_window(p.id);
            }
            let w = self.windows.entry(p.id).or_insert_with(|| Managed {
                pid: candidate.pid,
                space: p.destination,
                original: p.before,
                original_area: area,
                element: candidate.element.clone(),
            });
            if p.floating {
                self.floating.insert(p.id);
                self.minimum_sizes.remove(&p.id);
                w.original = p.after;
            } else {
                self.floating.remove(&p.id);
                if w.space != p.destination {
                    w.original = restoration_frame(w.original, w.original_area, area);
                }
            }
            w.space = p.destination;
            w.original_area = area;
        }
        for w in extras {
            if !self.windows.contains_key(&w.id) {
                continue;
            }
            self.cancel_window_placement(w.id);
            self.floating.insert(w.id);
            self.minimum_sizes.remove(&w.id);
        }
        for (key, model) in std::mem::take(proposals) {
            if let Some((area, frames)) = layouts.remove(&key) {
                self.scene_layouts.insert(
                    key,
                    SceneLayout {
                        area,
                        frames,
                        configured: *base_grid,
                        grid: model.grid,
                        model: model.clone(),
                        unchanged_focus: captured_focus.filter(|id| model.is_hidden_tab(*id)),
                    },
                );
            } else {
                self.scene_layouts.remove(&key);
            }
            self.cancel_desktop_placements(&model);
            if pref(defaults, &format!("tile.off.{}", key.1)) == 0 {
                save(defaults, &layout_key(key), model.layout.index());
            }
            self.desktops.insert(key, model);
        }
        self.invalidate();
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn shared_space_does_not_grant_authority_on_second_screen_or_at_boundary() {
        let screen = |id, frame| crate::native::ScreenGeometry {
            id,
            frame,
            visible: frame,
            scale: 2.,
        };
        let ctx = SceneContext {
            main: 8,
            main_uuid: "primary".into(),
            desktops: vec![(1, 42), (8, 42)],
            screens: vec![
                screen(1, rect(-1000., 200., 1000., 800.)),
                screen(8, rect(0., 0., 1600., 900.)),
            ],
        };
        assert!(ctx.contains_space(42));
        assert!(!ctx.main_owns_rect(rect(-800., 0., 300., 200.)));
        assert!(!ctx.main_owns_rect(rect(-150., 0., 300., 200.)));
        assert!(ctx.main_owns_rect(rect(-140., 0., 300., 200.)));
        assert!(!ctx.main_owns_rect(rect(0., -400., 300., 200.)));
    }
}
