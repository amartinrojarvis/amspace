//! Explicit work scenes. The regular tiler is never ticked to construct a review.
use super::*;
use crate::i18n::tr;
use std::rc::Rc;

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
    id: u32,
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
    displays: Vec<SceneDisplay>,
    destinations: Vec<Option<(Workspace, NSRect)>>,
    inventory: Vec<InventoryWindow>,
}

impl SceneReview {
    pub(crate) fn desktop_slots(
        &self,
    ) -> impl Iterator<Item = (Workspace, Option<&str>, &[SceneRow])> {
        let mut offset = 0;
        self.displays
            .iter()
            .zip(&self.destinations)
            .filter_map(move |(display, destination)| {
                let rows = &self.rows[offset..offset + display.bundles.len()];
                offset += rows.len();
                destination.map(|(key, _)| (key, display.desktop_uuid.as_deref(), rows))
            })
    }

    pub(crate) fn same_destinations(&self, other: &Self) -> bool {
        self.destinations == other.destinations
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
struct Screen {
    uuid: String,
    name: String,
    visible: Option<(Workspace, NSRect)>,
    tiling: bool,
}
fn screens(defaults: Obj) -> Result<Vec<Screen>, String> {
    let visible = spaces::visible_desktops();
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
            let visible = visible
                .iter()
                .copied()
                .find(|w| w.0 == id)
                .and_then(|w| Some((w, area(id)?)));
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
    if result.is_empty() {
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
    crate::tile_rules::application_id(pid)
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

fn translated_frame(frame: NSRect, from: NSRect, to: NSRect) -> NSRect {
    rect(
        frame.origin.x - from.origin.x + to.origin.x,
        frame.origin.y - from.origin.y + to.origin.y,
        frame.size.width,
        frame.size.height,
    )
}

fn planned_groups(g: &SceneGeometry, slots: &mut [Option<u32>]) -> Vec<crate::tiling::Group> {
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

fn restore_placements(
    writes: &[Placement],
    chosen: &HashMap<u32, (Rc<SceneCandidate>, Workspace)>,
) {
    let visible = spaces::visible_desktops();
    for p in writes.iter().rev() {
        let window = &chosen[&p.id].0;
        if visible.contains(&window.source)
            && visible.contains(&p.destination)
            && ax::window_id(window.element.0) == Some(p.id)
            && spaces::window_space(p.id)
                .is_some_and(|s| s == window.source.1 || s == p.destination.1)
            && let Some((point, size)) = ax::geometry(window.element.0)
        {
            if size == p.before.size {
                ax::set_frame_step(window.element.0, NSRect::new(point, size), p.before);
            } else {
                ax::set_frame(window.element.0, p.before);
            }
        }
    }
}

/// AX can publish the final frame one compositor update before WindowServer.
/// Wait only on a mismatch, under a shared deadline for the batch.
fn await_compositor(deadline: Instant, mut confirmed: impl FnMut() -> bool) -> bool {
    use std::time::Duration;
    loop {
        if crate::ui::geometry_barrier_pending() || crate::desktop_mode::active() {
            return false;
        }
        if confirmed() {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(8)));
    }
}

fn compositor_frame(id: u32, pid: i32) -> Option<NSRect> {
    ws::bounds(id).or_else(|| {
        ws::transition_windows()?
            .into_iter()
            .find(|w| w.id == id && w.pid == pid && w.onscreen)?
            .frame
    })
}

fn group_on_top(stack: &[(i32, u32)], active: u32, members: &[u32]) -> bool {
    let mut group = stack
        .iter()
        .map(|&(_, id)| id)
        .filter(|id| members.contains(id));
    group.next() == Some(active) && group.count() == members.len() - 1
}

fn extra_error(window: &InventoryWindow) -> String {
    crate::tr_format!(
        "{}: macOS no permitió minimizar una ventana que sobra. Revisa la escena.",
        "{}: macOS would not minimize an extra window. Review the scene.",
        window.application
    )
}

fn placement_error(window: &SceneCandidate) -> String {
    let name = window.app_name.as_deref().unwrap_or(&window.label);
    format!(
        "{name}: {}",
        tr(
            "macOS no confirmó la colocación. Se intentó recuperar la posición anterior; revisa las ventanas."
        )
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
        let mut visible: Vec<_> = ws::transition_windows()
            .ok_or_else(stale)?
            .into_iter()
            .filter(|w| {
                w.pid > 0
                    && w.pid != std::process::id() as i32
                    && (self
                        .windows
                        .get(&w.id)
                        .is_some_and(|known| known.pid == w.pid)
                        || (!self.scene_fixture_only
                            && w.onscreen
                            && matches!(w.layer, 0 | 3)
                            && w.frame.is_some()))
            })
            .map(|w| (w.pid, w.id))
            .collect();
        visible.sort_unstable();
        let mut apps = HashMap::new();
        let mut elements = HashMap::new();
        let mut windows = Vec::new();
        for (pid, id) in visible {
            let Some(app) = apps.entry(pid).or_insert_with(|| bundle(pid)).as_ref() else {
                continue;
            };
            if self.inactive_tabs.contains(&id) {
                continue;
            }
            let Some(element) = self
                .windows
                .get(&id)
                .filter(|w| w.pid == pid)
                .map(|w| w.element.clone())
                .or_else(|| {
                    elements
                        .entry(pid)
                        .or_insert_with(|| {
                            ax::scene_window_inventory(pid).map(|(windows, _)| windows)
                        })
                        .as_ref()?
                        .get(&id)
                        .cloned()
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
                element,
            });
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
                .ok_or_else(stale)?;
            selected = id;
        }
        if let [first, _, last] = ids {
            if !desktop.reorder_tab(*last, 0) || desktop.select_tab(*first).is_none() {
                return Err(stale());
            }
        }
        let frames = desktop.window_frames(area, 10.);
        for (id, frame) in hidden_tab_frames(&desktop, &frames)
            .into_iter()
            .chain(frames)
        {
            if !ax::set_frame(self.windows[&id].element.0, frame) {
                return Err(stale());
            }
        }
        self.desktops.insert(key, desktop);
        self.capture_scene(defaults)
    }

    pub(crate) fn capture_scene(&mut self, defaults: Obj) -> Result<SceneCapture, String> {
        // Saving reads the committed layout; it does not place windows. Verify
        // every member live instead of waiting for the global placement barrier.
        self.scene_guard(defaults)?;
        let screens = screens(defaults)?;
        let areas: Vec<_> = screens.iter().filter_map(|s| s.visible).collect();
        let inventory = self.scene_inventory(&areas)?;
        let desktops = spaces::settings_desktops();
        let by_id: HashMap<_, _> = inventory.iter().map(|w| (w.id, w)).collect();
        let mut capture = SceneCapture {
            displays: Vec::new(),
            windows: Vec::new(),
        };
        for s in screens {
            let Some((key, area)) = s.visible else {
                continue;
            };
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
                                || (ax::destroyed(w.element.0) && ws::owner_pid(id) != Some(w.pid))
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
            order.extend(
                inventory
                    .iter()
                    .filter_map(|w| (w.source == key && included.insert(w.id)).then_some(w.id)),
            );
            if order.is_empty() && self.scene_fixture_only {
                continue;
            }
            let mut bundles = Vec::with_capacity(order.len());
            let mut frames = Vec::with_capacity(order.len());
            let mut titles = Vec::with_capacity(order.len());
            for id in order {
                let w = by_id
                    .get(&id)
                    .filter(|w| w.source == key)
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
        Ok(capture)
    }
    pub(crate) fn review_scene(
        &mut self,
        defaults: Obj,
        displays: &[SceneDisplay],
    ) -> Result<SceneReview, String> {
        self.scene_guard(defaults)?;
        let screens = screens(defaults)?;
        let areas: Vec<_> = screens.iter().filter_map(|s| s.visible).collect();
        let needed: HashSet<_> = displays
            .iter()
            .flat_map(|d| d.bundles.iter().map(String::as_str))
            .collect();
        let mut candidates: HashMap<String, Vec<(Rc<SceneCandidate>, bool)>> = HashMap::new();
        let inventory = self.scene_inventory(&areas)?;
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
        for display in displays {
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
        Ok(SceneReview {
            rows,
            displays: displays.to_vec(),
            destinations,
            inventory,
        })
    }
    pub(crate) fn apply_scene(
        &mut self,
        defaults: Obj,
        review: &SceneReview,
        choices: &[Option<u32>],
    ) -> Result<(), String> {
        if self.space_reentry.is_some() || self.settling_space() {
            return Err(tr("Espera a que termine el cambio de escritorio.").into());
        }
        let fresh = self.review_scene(defaults, &review.displays)?;
        if review.destinations != fresh.destinations || choices.len() != review.rows.len() {
            return Err(stale());
        }
        if fresh.adds_extras(choices, review, choices) {
            return Err(crate::tr_format!(
                "Han cambiado las ventanas que se minimizarán. Vuelve a revisar la escena.",
                "The windows to minimize have changed. Review the scene again.",
            ));
        }
        let extras: Vec<_> = fresh.extras(choices).collect();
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
        let areas: Vec<_> = screens(defaults)?
            .into_iter()
            .filter_map(|s| s.visible)
            .collect();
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
                if workspace_at_frame(key.1, target, &areas) != Some(key)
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
        let mut touched = Vec::with_capacity(writes.len());
        for p in &writes {
            let w = &chosen[&p.id].0;
            if !spaces::visible_desktops().contains(&p.destination)
                || area(p.destination.0)
                    != areas
                        .iter()
                        .find(|(k, _)| *k == p.destination)
                        .map(|(_, r)| *r)
                || scene_live_frame(p.id, w.element.0, &areas) != Some((w.source, p.before))
            {
                restore_placements(&touched, &chosen);
                self.invalidate();
                return Err(stale());
            }
            if p.before != p.after {
                touched.push(*p);
                let accepted = if p.before.size == p.after.size {
                    ax::set_frame_step(w.element.0, p.before, p.after)
                } else {
                    ax::set_frame(w.element.0, p.after)
                };
                if !accepted {
                    if self.scene_fixture_only {
                        eprintln!("AX rechazó {}: {:?} → {:?}", p.id, p.before, p.after);
                    }
                    restore_placements(&touched, &chosen);
                    self.invalidate();
                    return Err(placement_error(w));
                }
            }
        }
        let deadline = Instant::now() + std::time::Duration::from_millis(60);
        for p in &writes {
            let window = &chosen[&p.id].0;
            if !await_compositor(deadline, || {
                compositor_frame(p.id, window.pid) == Some(p.after)
                    && scene_live_frame(p.id, window.element.0, &areas)
                        == Some((p.destination, p.after))
            }) {
                if self.scene_fixture_only {
                    let native = scene_live_frame(p.id, window.element.0, &areas);
                    let compositor = compositor_frame(p.id, window.pid);
                    eprintln!(
                        "Ventana {}: AX={native:?}, WS={compositor:?}, destino={:?} {:?}",
                        p.id, p.destination, p.after
                    );
                }
                restore_placements(&touched, &chosen);
                self.invalidate();
                return Err(placement_error(window));
            }
        }
        let group_fronts: Vec<_> = proposals
            .values()
            .flat_map(Desktop::groups)
            .filter_map(|g| {
                let id = g.leaf().filter(|id| chosen.contains_key(id))?;
                (g.members.len() > 1).then_some((id, g.members.as_slice()))
            })
            .collect();
        for &(id, members) in &group_fronts {
            let ordered =
                || ws::visible_stack().is_some_and(|stack| group_on_top(&stack, id, members));
            if !ordered() {
                crate::desktop_mode::refresh();
                let candidate = &chosen[&id].0;
                if !self.presentation_blocks_input()
                    && !crate::focus::secure_input()
                    && ax::raise(candidate.element.0)
                    && await_compositor(
                        Instant::now() + std::time::Duration::from_millis(60),
                        ordered,
                    )
                {
                    continue;
                }
                if self.scene_fixture_only {
                    eprintln!("No se confirmó el orden de {id} sobre {members:?}");
                }
                restore_placements(&touched, &chosen);
                self.invalidate();
                return Err(placement_error(candidate));
            }
        }
        let visible = spaces::visible_desktops();
        if let Some(w) = extras.iter().find(|w| {
            !visible.contains(&w.source)
                || scene_live_frame(w.id, w.element.0, &areas)
                    .is_none_or(|(key, _)| key != w.source)
        }) {
            restore_placements(&touched, &chosen);
            self.invalidate();
            return Err(extra_error(w));
        }
        let mut minimized = Vec::<&InventoryWindow>::with_capacity(extras.len());
        let mut failure = None;
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        for w in extras {
            if ws::owner_pid(w.id) != Some(w.pid)
                || spaces::window_space(w.id) != Some(w.source.1)
                || Instant::now() >= deadline
            {
                failure = Some(w);
                break;
            }
            minimized.push(w);
            let accepted = ax::request_minimize(w.element.0);
            // Do not send another miniaturization while AppKit handles this
            // one. A timed-out write may still be completing in the target.
            if !(accepted || ax::flag(w.element.0, "AXMinimized"))
                || !await_compositor(deadline, || {
                    ax::flag(w.element.0, "AXMinimized")
                        && ws::owned_visible_frame(w.pid, w.id).is_none()
                })
            {
                failure = Some(w);
                break;
            }
        }
        let failure = if let Some(failed) = failure {
            if self.scene_fixture_only {
                eprintln!(
                    "Ventana {}: minimización no confirmada por AX y compositor.",
                    failed.id
                );
            }
            Some(extra_error(failed))
        } else if !group_fronts.is_empty()
            && !await_compositor(
                Instant::now() + std::time::Duration::from_millis(60),
                || {
                    ws::visible_stack().is_some_and(|stack| {
                        group_fronts
                            .iter()
                            .all(|&(id, members)| group_on_top(&stack, id, members))
                    })
                },
            )
        {
            Some(crate::tr_format!(
                "macOS no mantuvo al frente las pestañas activas de la escena.",
                "macOS did not keep the scene’s active tabs in front."
            ))
        } else {
            None
        };
        if let Some(message) = failure {
            let visible = spaces::visible_desktops();
            for w in minimized.into_iter().rev() {
                if visible.contains(&w.source) && ax::window_id(w.element.0) == Some(w.id) {
                    ax::restore_minimized_window(w.element.0, true);
                }
            }
            restore_placements(&touched, &chosen);
            self.invalidate();
            return Err(message);
        }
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
        for w in minimized {
            if !self.windows.contains_key(&w.id) {
                continue;
            }
            self.cancel_window_placement(w.id);
            self.floating.insert(w.id);
            self.minimum_sizes.remove(&w.id);
        }
        let captured_focus = if proposals.values().any(|model| !model.groups().is_empty()) {
            focused_window()
        } else {
            None
        };
        for (key, model) in proposals {
            if let Some((area, frames)) = layouts.remove(&key) {
                self.scene_layouts.insert(
                    key,
                    SceneLayout {
                        area,
                        frames,
                        configured: base_grid,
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
        Ok(())
    }
}
