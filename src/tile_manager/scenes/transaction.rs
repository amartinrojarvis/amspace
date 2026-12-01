//! A scene may span several AppKit turns. Requests are issued once; AX and
//! WindowServer observations, not the setter return values, decide the outcome.
use super::*;

const FRAME_DEADLINE: Duration = Duration::from_millis(1200);
const MINIMIZE_DEADLINE: Duration = Duration::from_secs(2);
const NO_EVENT_SAMPLE: Duration = Duration::from_millis(50);
const DRAIN_REQUEST: Duration = Duration::from_millis(400);

impl SceneApply {
    pub(crate) fn start_reverting(&mut self, previous: organization::Previous) {
        self.previous = Some(previous);
        self.reverting = true;
        self.failure = Some(crate::tr_format!(
            "No se pudo deshacer toda la escena.",
            "The scene could not be fully undone."
        ));
        self.phase = ApplyPhase::Undo;
        self.deadline = Instant::now() + Duration::from_secs(5);
    }
    fn stack_error(&self) -> Option<String> {
        if self.groups.is_empty() {
            return None;
        }
        let stack = ws::visible_stack();
        self.groups
            .iter()
            .find(|group| {
                !stack
                    .as_ref()
                    .is_some_and(|s| group_front(s, &group.members) == Some(group.active))
            })
            .map(|g| order_error(&self.chosen[&g.active].0))
    }
    pub(crate) fn stage(&self) -> &'static str {
        match self.phase {
            ApplyPhase::Place(_) | ApplyPhase::Frames(_, _) => "frames",
            ApplyPhase::Minimize(_) | ApplyPhase::Minimized(_, _) => "minimize",
            ApplyPhase::Order | ApplyPhase::VerifyOrder(_) => "stack",
            ApplyPhase::Verify(_) => "verify",
            ApplyPhase::Drain(_)
            | ApplyPhase::Undo
            | ApplyPhase::RestoreExtras { .. }
            | ApplyPhase::UndoOrder(_)
            | ApplyPhase::VerifyUndo(_) => "rollback",
        }
    }

    pub(crate) fn cancel(&mut self, message: String) {
        if self.failure.is_none() {
            self.failure = Some(message);
            let drain = Instant::now() + DRAIN_REQUEST;
            let until = match self.phase {
                ApplyPhase::Minimized(_, deadline) => drain.max(deadline),
                _ => drain,
            };
            self.phase = ApplyPhase::Drain(until);
        }
    }

    fn context_is_current(&self) -> bool {
        self.context.matches_native()
    }

    fn has_requests(&self) -> bool {
        !self.touched.is_empty() || self.minimizes != 0 || self.groups.iter().any(|g| g.requested)
    }

    fn frame_missing(&self) -> Option<&SceneCandidate> {
        self.writes.iter().find_map(|p| {
            let w = &self.chosen[&p.id].0;
            (!confirmed_frame(w, p.destination, p.after, &self.areas)).then_some(w.as_ref())
        })
    }

    fn undo_frames(&self) {
        for &(index, observed) in self.touched.iter().rev() {
            let p = &self.writes[index];
            let w = &self.chosen[&p.id].0;
            if ws::owner_pid(p.id) != Some(w.pid) {
                continue;
            }
            let live = scene_live_frame(p.id, w.element.0, &self.areas);
            // An unrelated subsequent move must not be overwritten by undo.
            if let Some((_, frame)) = live.filter(|&current| {
                current.0 == w.source
                    && self.context.main_owns_rect(current.1)
                    && current.1 != p.before
                    && (current == (p.destination, p.after) || observed == Some(current))
            }) {
                write_frame(w, frame, p.before);
            }
        }
    }

    fn can_restore_extra(&self, w: &InventoryWindow) -> bool {
        ws::confirmed_offscreen(w.pid, w.id)
            && spaces::window_space(w.id).is_none_or(|space| space == w.source.1)
            && scene_element_frame(w.id, w.element.0)
                .is_some_and(|f| f == w.frame && self.context.main_owns_rect(f))
            && ax::flag(w.element.0, "AXMinimized")
            && allowed()
    }

    fn extra_restored(&self, w: &InventoryWindow) -> bool {
        ws::owned_visible_frame(w.pid, w.id) == Some(w.frame)
            && scene_live_frame(w.id, w.element.0, &self.areas) == Some((w.source, w.frame))
    }

    fn original_frames_confirmed(&self) -> bool {
        self.touched.iter().all(|&(i, _)| {
            let p = &self.writes[i];
            let w = &self.chosen[&p.id].0;
            confirmed_frame(w, w.source, p.before, &self.areas)
        }) && self.extras[..self.minimizes]
            .iter()
            .all(|w| self.extra_restored(w))
    }

    fn undo_order(&self) {
        if !self.groups.iter().any(|g| g.requested) {
            return;
        }
        let Some(stack) = ws::visible_stack() else {
            return;
        };
        for group in self.groups.iter().rev().filter(|g| g.requested) {
            if let Some(previous) = group
                .previous
                .filter(|_| group_front(&stack, &group.members) == Some(group.active))
            {
                let w = &self.chosen[&previous].0;
                raise_visible(w, w.source, &self.areas);
            }
        }
    }

    fn original_order_confirmed(&self) -> bool {
        !self.groups.iter().any(|g| g.requested)
            || ws::visible_stack().is_some_and(|stack| {
                self.groups.iter().filter(|g| g.requested).all(|g| {
                    g.previous
                        .is_some_and(|prev| group_front(&stack, &g.members) == Some(prev))
                })
            })
    }

    fn failure_message(&mut self, recovered: bool) -> String {
        let message = self.failure.take().expect("scene failure");
        if !self.has_requests() {
            return message;
        }
        let status = if recovered {
            crate::tr_format!(
                "Se verificó la recuperación de las ventanas modificadas.",
                "Recovery of the changed windows was verified."
            )
        } else {
            crate::tr_format!(
                "No se pudo verificar toda la recuperación. Revisa las ventanas.",
                "Recovery could not be fully verified. Check the windows."
            )
        };
        format!("{message} {status}")
    }
}

fn allowed() -> bool {
    !crate::ui::geometry_barrier_pending()
        && !crate::desktop_mode::active()
        && !crate::focus::secure_input()
}

fn write_frame(window: &SceneCandidate, before: NSRect, after: NSRect) {
    if before.size == after.size {
        ax::set_frame_step_while(window.element.0, before, after, allowed);
    } else {
        ax::set_frame_while(window.element.0, after, allowed);
    }
}

fn raise_visible(window: &SceneCandidate, key: Workspace, areas: &[(Workspace, NSRect)]) {
    if ws::owner_pid(window.id) == Some(window.pid)
        && scene_live_frame(window.id, window.element.0, areas)
            .is_some_and(|(space, _)| space == key)
        && allowed()
    {
        ax::raise(window.element.0);
    }
}

fn confirmed_frame(
    w: &SceneCandidate,
    key: Workspace,
    frame: NSRect,
    areas: &[(Workspace, NSRect)],
) -> bool {
    ws::owned_visible_frame(w.pid, w.id) == Some(frame)
        && scene_live_frame(w.id, w.element.0, areas) == Some((key, frame))
}

fn extra_not_minimized(extras: &[InventoryWindow]) -> Option<&InventoryWindow> {
    if let Some(window) = extras
        .iter()
        .find(|w| ax::window_id(w.element.0) != Some(w.id) || !ax::flag(w.element.0, "AXMinimized"))
    {
        return Some(window);
    }
    let id = ws::unconfirmed_offscreen(extras.iter().map(|w| (w.pid, w.id)))?;
    extras.iter().find(|w| w.id == id)
}

fn order_error(w: &SceneCandidate) -> String {
    crate::tr_format!(
        "{}: macOS no confirmó la pestaña al frente del apilamiento.",
        "{}: macOS did not confirm the front tab in the stack.",
        w.app_name.as_deref().unwrap_or(tr("Ventana"))
    )
}

fn check_again(deadline: Instant) -> Result<Option<Duration>, String> {
    Ok(Some(
        NO_EVENT_SAMPLE.min(deadline.saturating_duration_since(Instant::now())),
    ))
}

impl Manager {
    pub(crate) fn scene_can_revert(&self, apply: &SceneApply) -> bool {
        if !allowed() || !apply.context_is_current() {
            if self.scene_fixture_only {
                eprintln!("Deshacer: cambió el contexto físico o de entrada.");
            }
            return false;
        }
        if let Some(w) = apply.frame_missing() {
            if self.scene_fixture_only {
                eprintln!(
                    "Deshacer: no coincide ventana {} (AX {:?}, WS {:?}, Space {:?}; destino {:?})",
                    w.id,
                    ax::geometry(w.element.0),
                    ws::owned_visible_frame(w.pid, w.id),
                    spaces::window_space(w.id),
                    apply.writes.iter().find(|p| p.id == w.id).map(|p| p.after)
                );
            }
            return false;
        }
        if extra_not_minimized(&apply.extras).is_some() {
            return false;
        }
        if !apply.groups.is_empty()
            && !ws::visible_stack().is_some_and(|stack| {
                apply
                    .groups
                    .iter()
                    .all(|g| group_front(&stack, &g.members) == Some(g.active))
            })
        {
            return false;
        }
        self.scene_inventory(&apply.areas).is_ok_and(|rows| {
            rows.iter().all(|w| {
                !apply.destinations.contains(&w.source) || apply.chosen.contains_key(&w.id)
            })
        })
    }
    /// Promise only the next permissible turn. Native callbacks may wake it
    /// before the bounded fallback; no geometry wait blocks the main thread.
    pub(crate) fn step_scene(
        &mut self,
        defaults: Obj,
        apply: &mut SceneApply,
    ) -> Result<Option<Duration>, String> {
        crate::desktop_mode::refresh();
        let same_context = apply.context_is_current();
        if !same_context || !ax::trusted() || pref(defaults, "tile.enabled") == 0 || !allowed() {
            apply.cancel(crate::tr_format!(
                "Se interrumpió la escena: cambió el escritorio, la pantalla o el control de ventanas.",
                "The scene was interrupted: the desktop, display or window control changed."
            ));
            if !same_context || !ax::trusted() || !apply.has_requests() {
                self.invalidate();
                return Err(apply.failure_message(false));
            }
            // A native notification can precede its revalidation on the next
            // main-loop turn. Never write through the barrier, even for undo.
            let deadline = match apply.phase {
                ApplyPhase::Drain(until)
                | ApplyPhase::RestoreExtras { until, .. }
                | ApplyPhase::UndoOrder(until)
                | ApplyPhase::VerifyUndo(until) => until,
                _ => Instant::now(),
            };
            if Instant::now() >= deadline {
                self.invalidate();
                return Err(apply.failure_message(false));
            }
            return check_again(deadline);
        }
        loop {
            if Instant::now() >= apply.deadline {
                apply.cancel(crate::tr_format!(
                    "La escena agotó el tiempo de colocación.",
                    "The scene exceeded the placement deadline."
                ));
            }
            let now = Instant::now();
            match apply.phase {
                ApplyPhase::Place(i) => {
                    let Some(p) = apply.writes.get(i) else {
                        apply.phase = ApplyPhase::Frames(0, now + FRAME_DEADLINE);
                        continue;
                    };
                    let window = &apply.chosen[&p.id].0;
                    if ws::owner_pid(p.id) != Some(window.pid)
                        || scene_live_frame(p.id, window.element.0, &apply.areas)
                            != Some((window.source, p.before))
                    {
                        apply.cancel(stale());
                        continue;
                    }
                    apply.phase = ApplyPhase::Place(i + 1);
                    if p.before != p.after {
                        self.cancel_window_placement(p.id);
                        write_frame(window, p.before, p.after);
                        let observed = scene_live_frame(p.id, window.element.0, &apply.areas);
                        apply.touched.push((i, observed));
                        return Ok(Some(Duration::ZERO));
                    }
                }
                ApplyPhase::Frames(i, until) => {
                    let Some(p) = apply.writes.get(i) else {
                        apply.phase = ApplyPhase::Order;
                        continue;
                    };
                    let w = &apply.chosen[&p.id].0;
                    if confirmed_frame(w, p.destination, p.after, &apply.areas) {
                        apply.phase = ApplyPhase::Frames(i + 1, until);
                    } else if now < until {
                        return check_again(until);
                    } else {
                        apply.cancel(placement_error(w));
                    }
                }
                ApplyPhase::Minimize(i) => {
                    let Some(w) = apply.extras.get(i) else {
                        apply.phase = ApplyPhase::Verify(now + FRAME_DEADLINE);
                        continue;
                    };
                    if ws::owner_pid(w.id) != Some(w.pid)
                        || scene_live_frame(w.id, w.element.0, &apply.areas)
                            != Some((w.source, w.frame))
                        || ax::flag(w.element.0, "AXMinimized")
                        || !allowed()
                    {
                        apply.cancel(extra_error(w));
                        continue;
                    }
                    self.cancel_window_placement(w.id);
                    apply.minimizes = i + 1;
                    ax::request_minimize(w.element.0);
                    apply.phase = ApplyPhase::Minimized(i, Instant::now() + MINIMIZE_DEADLINE);
                    return Ok(Some(Duration::ZERO));
                }
                ApplyPhase::Minimized(i, until) => {
                    let w = &apply.extras[i];
                    if extra_not_minimized(std::slice::from_ref(w)).is_none() {
                        apply.phase = ApplyPhase::Minimize(i + 1);
                    } else if now < until {
                        return check_again(until);
                    } else {
                        if self.scene_fixture_only {
                            eprintln!(
                                "Minimizar fixture: id AX={:?}, minimizada={}, propietario WS={:?}, visible={}.",
                                ax::window_id(w.element.0),
                                ax::flag(w.element.0, "AXMinimized"),
                                ws::owner_pid(w.id),
                                ws::owned_visible_frame(w.pid, w.id).is_some(),
                            );
                        }
                        apply.cancel(extra_error(w));
                    }
                }
                ApplyPhase::Order => {
                    if !apply.groups.is_empty() {
                        let stack = ws::visible_stack();
                        for group in &mut apply.groups {
                            if !stack.as_ref().is_some_and(|s| {
                                group_front(s, &group.members) == Some(group.active)
                            }) {
                                let (w, destination) = &apply.chosen[&group.active];
                                group.requested = true;
                                raise_visible(w, *destination, &apply.areas);
                            }
                        }
                    }
                    let until = Instant::now() + FRAME_DEADLINE;
                    apply.phase = if apply.extras.is_empty() {
                        ApplyPhase::Verify(until)
                    } else {
                        ApplyPhase::VerifyOrder(until)
                    };
                    return Ok(Some(Duration::ZERO));
                }
                ApplyPhase::VerifyOrder(until) => {
                    if let Some(reason) = apply.stack_error() {
                        if now < until {
                            return check_again(until);
                        }
                        apply.cancel(reason);
                    } else {
                        apply.phase = ApplyPhase::Minimize(0);
                    }
                }
                ApplyPhase::Verify(until) => {
                    let failed = if let Some(w) = apply.frame_missing() {
                        Some(placement_error(w))
                    } else if let Some(w) = extra_not_minimized(&apply.extras) {
                        Some(extra_error(w))
                    } else {
                        apply.stack_error()
                    };
                    if let Some(message) = failed {
                        if now < until {
                            return check_again(until);
                        }
                        apply.cancel(message);
                    } else {
                        let focus = if apply.groups.is_empty() {
                            None
                        } else {
                            focused_window()
                        };
                        match self.scene_inventory(&apply.areas) {
                            Ok(inventory)
                                if inventory.iter().any(|w| {
                                    apply.destinations.contains(&w.source)
                                        && !apply.chosen.contains_key(&w.id)
                                }) =>
                            {
                                apply.cancel(crate::tr_format!(
                                    "Apareció otra ventana mientras se aplicaba la escena.",
                                    "Another window appeared while the scene was being applied."
                                ));
                                continue;
                            }
                            Err(message) => {
                                apply.cancel(message);
                                continue;
                            }
                            _ => {}
                        }
                        if allowed() && apply.context_is_current() {
                            self.commit_scene(defaults, apply, focus);
                            return Ok(None);
                        }
                        return Ok(Some(Duration::ZERO));
                    }
                }
                ApplyPhase::Drain(until) => {
                    if !apply.has_requests() {
                        return Err(apply.failure_message(true));
                    }
                    if now < until {
                        return check_again(until);
                    }
                    apply.phase = ApplyPhase::Undo;
                }
                ApplyPhase::Undo => {
                    if apply.reverting && !self.scene_can_revert(apply) {
                        return Err(stale());
                    }
                    // A large empty scene can legitimately need several Dock
                    // transitions. Bound rollback as a whole just like apply.
                    apply.deadline = now + TRANSACTION_LIMIT;
                    apply.phase = ApplyPhase::RestoreExtras {
                        remaining: apply.minimizes,
                        requested: false,
                        until: now + MINIMIZE_DEADLINE,
                    };
                }
                ApplyPhase::RestoreExtras {
                    remaining,
                    requested,
                    until,
                } => {
                    if remaining == 0 || now >= apply.deadline {
                        apply.undo_frames();
                        apply.phase = ApplyPhase::UndoOrder(Instant::now() + FRAME_DEADLINE);
                        return Ok(Some(Duration::ZERO));
                    }
                    let w = &apply.extras[remaining - 1];
                    if apply.extra_restored(w) || now >= until {
                        if self.scene_fixture_only && now >= until {
                            eprintln!(
                                "Desminimizar {}: petición={}, Space={:?}, marco Dock={:?}, AX={:?}, esperado={:?}",
                                w.id,
                                requested,
                                spaces::window_space(w.id),
                                ws::bounds(w.id),
                                ax::reported_position_size(w.element.0),
                                w.frame
                            );
                        }
                        apply.phase = ApplyPhase::RestoreExtras {
                            remaining: remaining - 1,
                            requested: false,
                            until: apply.deadline.min(now + MINIMIZE_DEADLINE),
                        };
                        continue;
                    }
                    // Dock transitions can overlap. Do not send the next restore
                    // until BOTH native sources have observed the preceding one.
                    if !requested && apply.can_restore_extra(w) {
                        ax::restore_minimized_window(w.element.0, true);
                        apply.phase = ApplyPhase::RestoreExtras {
                            remaining,
                            requested: true,
                            until,
                        };
                    }
                    return check_again(until);
                }
                ApplyPhase::UndoOrder(until) => {
                    if !apply.original_frames_confirmed() && now < until {
                        return check_again(until);
                    }
                    apply.undo_order();
                    apply.phase = ApplyPhase::VerifyUndo(Instant::now() + FRAME_DEADLINE);
                    return Ok(Some(Duration::ZERO));
                }
                ApplyPhase::VerifyUndo(until) => {
                    let recovered =
                        apply.original_frames_confirmed() && apply.original_order_confirmed();
                    if !recovered && now < until {
                        return check_again(until);
                    }
                    if !recovered && self.scene_fixture_only {
                        for w in &apply.extras[..apply.minimizes] {
                            eprintln!(
                                "Recuperación {}: minimizada={}, AX {:?}, WS {:?}, destino {:?}",
                                w.id,
                                ax::flag(w.element.0, "AXMinimized"),
                                scene_live_frame(w.id, w.element.0, &apply.areas),
                                ws::owned_visible_frame(w.pid, w.id),
                                (w.source, w.frame)
                            );
                        }
                    }
                    self.invalidate();
                    if apply.reverting && recovered && allowed() && apply.context_is_current() {
                        let before = apply.previous.take().ok_or_else(stale)?;
                        self.restore_organization(defaults, before);
                        return Ok(None);
                    }
                    return Err(apply.failure_message(recovered));
                }
            }
        }
    }
}
