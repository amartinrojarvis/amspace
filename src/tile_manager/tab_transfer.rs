//! A tab pan moves a control, not the native window. Only release requests a
//! transfer; neither desktop is changed until AX and WindowServer agree.
use super::*;

pub(super) struct Transfer {
    source_area: NSRect,
    source: Desktop,
    destination_area: NSRect,
    destination: Desktop,
    proposed: Desktop,
    frame: NSRect,
    writes: u8,
    last_write: Option<Instant>,
    observed_arrival: bool,
}

impl Manager {
    pub(super) fn tab_transfer_pending(&self) -> bool {
        self.pending_drop
            .as_ref()
            .is_some_and(|drop| drop.tab.is_some())
    }

    pub(super) fn tab_members_present(
        &self,
        key: Workspace,
        desktop: &Desktop,
        ids: &HashSet<(i32, u32)>,
    ) -> bool {
        desktop
            .order
            .iter()
            .chain(desktop.groups().iter().flat_map(|group| &group.members))
            .all(|id| {
                self.windows
                    .get(id)
                    .is_some_and(|w| w.space == key && ids.contains(&(w.pid, *id)))
            })
    }

    pub(super) fn start_tab_transfer(
        &mut self,
        drag: TabDrag,
        ids: &HashSet<(i32, u32)>,
    ) -> Result<(), &'static str> {
        let changed = crate::i18n::tr("El destino ya no está disponible.");
        let remote = drag.remote.ok_or(changed)?;
        let visible = spaces::visible_desktops();
        if !visible.contains(&drag.space)
            || !visible.contains(&remote.space)
            || area(remote.space.0) != Some(remote.area)
            || self.desktops.get(&remote.space) != Some(&remote.baseline)
            || !self.tab_members_present(remote.space, &remote.baseline, ids)
        {
            return Err(changed);
        }
        let proposed = drag.proposed.ok_or(changed)?;
        let frame = proposed
            .window_frames(remote.area, 10.)
            .into_iter()
            .find_map(|(id, frame)| (id == drag.id).then_some(frame))
            .ok_or(changed)?;
        if crate::ui::geometry_barrier_pending() || ax::focus_is_protected(drag.pid) {
            return Err(crate::i18n::tr(
                "El traslado está en pausa en este contexto.",
            ));
        }
        if drag.space.1 != remote.space.1 && !crate::window_move::interactive_moves() {
            if !crate::window_move::space_moves_available() {
                return Err(crate::i18n::tr(
                    "Esta versión de macOS no ofrece el traslado seguro entre escritorios.",
                ));
            }
            if !crate::window_move::request(drag.id, remote.space.1) {
                return Err(crate::i18n::tr(
                    "La aplicación no confirmó el cambio de pantalla.",
                ));
            }
        }
        self.cancel_direct_between(drag.space, remote.space);
        self.cancel_desktop_placements(&drag.baseline);
        self.cancel_desktop_placements(&remote.baseline);
        self.observed_frames.remove(&drag.id);
        self.handoffs.remove(&drag.id);
        self.pressed = false;
        self.mouse_release_pending = None;
        self.pending_drop = Some(PendingDrop {
            pid: drag.pid,
            cause: Cause::current(),
            id: drag.id,
            source: drag.space,
            destination: remote.space,
            intent: drag.intent,
            expires: Instant::now() + Duration::from_secs(2),
            tab: Some(Box::new(Transfer {
                source_area: drag.area,
                source: drag.baseline,
                destination_area: remote.area,
                destination: remote.baseline,
                proposed,
                frame,
                writes: 0,
                last_write: None,
                observed_arrival: false,
            })),
        });
        Ok(())
    }

    pub(super) fn step_tab_transfer(&mut self, mut drop: PendingDrop) {
        let _cause = timing::enter(drop.cause);
        let tab = drop.tab.as_mut().unwrap();
        let now = Instant::now();
        let fail = |manager: &mut Self, reason| {
            manager.interaction_error = Some(crate::i18n::tr(reason).into());
            // A submitted native request cannot be recalled. Reconcile what
            // actually happened rather than forcing the old Space or frame.
            manager.invalidate();
        };
        if now >= drop.expires {
            fail(
                self,
                "macOS no confirmó el traslado a tiempo; se comprobará la ubicación real.",
            );
            return;
        }
        if !self.active_areas.contains(&(drop.source, tab.source_area))
            || !self
                .active_areas
                .contains(&(drop.destination, tab.destination_area))
            || self.desktops.get(&drop.source) != Some(&tab.source)
            || self.desktops.get(&drop.destination) != Some(&tab.destination)
            || self.floating.contains(&drop.id)
            || crate::focus::secure_input()
            || crate::desktop_mode::active()
            || !ax::trusted()
        {
            fail(self, "El destino ya no está disponible.");
            return;
        }
        let Some(window) = self
            .windows
            .get(&drop.id)
            .filter(|w| w.pid == drop.pid && w.space == drop.source)
        else {
            fail(
                self,
                "La ventana se cerró o cambió de identidad durante el traslado.",
            );
            return;
        };
        if crate::ui::input_boundary_pending() {
            self.pending_drop = Some(drop);
            return;
        }
        let native_space = spaces::window_space(drop.id);
        if native_space.is_some_and(|space| space != drop.source.1 && space != drop.destination.1) {
            fail(self, "La ventana ha cambiado durante el traslado.");
            return;
        }
        let confirmed_space = native_space == Some(drop.destination.1);
        // AX moves a visible window across displays on 27.3. Never commit
        // geometry until its native Space has also caught up.
        if !confirmed_space
            && !(crate::window_move::interactive_moves()
                && native_space == Some(drop.source.1)
                && drop.source.0 != drop.destination.0)
        {
            tab.observed_arrival = false;
            self.pending_drop = Some(drop);
            return;
        }
        // A window can belong to the receiving Space before its old frame
        // intersects that display. Require visibility to confirm placement,
        // not to issue the first AX request.
        let at_target = ws::owned_visible_frame(drop.pid, drop.id).filter(|&frame| {
            near(frame, tab.frame)
                && ax::geometry(window.element.0)
                    .is_some_and(|(p, s)| near(NSRect::new(p, s), tab.frame))
        });
        let confirmed = at_target.filter(|_| confirmed_space && tab.observed_arrival);
        tab.observed_arrival = confirmed_space && at_target.is_some();
        let write_due = at_target.is_none()
            && tab.writes < 2
            && tab
                .last_write
                .is_none_or(|at| now.duration_since(at) >= Duration::from_millis(120));
        if confirmed.is_some() || write_due {
            if write_due {
                match ws::owner_pid(drop.id) {
                    Some(pid) if pid == drop.pid => {}
                    Some(_) => {
                        fail(self, "La ventana ha cambiado durante el traslado.");
                        return;
                    }
                    None => {
                        self.pending_drop = Some(drop);
                        return;
                    }
                }
            }
            if ax::window_id(window.element.0) != Some(drop.id)
                || !ax::tileable(window.element.0)
                || ax::flag(window.element.0, "AXMinimized")
                || ax::flag(window.element.0, "AXFullScreen")
            {
                fail(self, "La ventana ha cambiado durante el traslado.");
                return;
            }
            crate::desktop_mode::refresh();
            let visible = spaces::visible_desktops();
            if !visible.contains(&drop.source)
                || !visible.contains(&drop.destination)
                || area(drop.source.0) != Some(tab.source_area)
                || area(drop.destination.0) != Some(tab.destination_area)
            {
                fail(self, "El destino ya no está disponible.");
                return;
            }
            if crate::ui::input_boundary_pending() {
                self.pending_drop = Some(drop);
                return;
            }
        }
        if write_due {
            tab.writes += 1;
            tab.last_write = Some(now);
            ax::set_frame_while(window.element.0, tab.frame, || {
                !crate::ui::input_boundary_pending()
            });
        }
        let Some(frame) = confirmed else {
            self.pending_drop = Some(drop);
            return;
        };
        let Some(ids) = ws::all_window_ids() else {
            self.pending_drop = Some(drop);
            return;
        };
        if crate::ui::input_boundary_pending() {
            self.pending_drop = Some(drop);
            return;
        }
        if !self.tab_members_present(drop.source, &tab.source, &ids)
            || !self.tab_members_present(drop.destination, &tab.destination, &ids)
        {
            fail(self, "El destino ya no está disponible.");
            return;
        }
        let tab = *drop.tab.take().unwrap();
        self.commit_tab_transfer(drop, tab, frame);
    }

    fn commit_tab_transfer(&mut self, drop: PendingDrop, tab: Transfer, frame: NSRect) {
        let id = drop.id;
        self.cancel_window_placement(id);
        if let Some(source) = self.desktops.get_mut(&drop.source) {
            source.remove(id);
        }
        self.remember_group(drop.destination, &tab.proposed);
        self.desktops.insert(drop.destination, tab.proposed);
        let window = self.windows.get_mut(&id).unwrap();
        window.original =
            restoration_frame(window.original, window.original_area, tab.destination_area);
        window.original_area = tab.destination_area;
        window.space = drop.destination;
        self.inactive_tabs.remove(&id);
        self.membership_grace.since.remove(&id);
        self.handoffs.insert(
            id,
            MonitorHandoff {
                destination: drop.destination,
                expires: Instant::now() + Duration::from_millis(1200),
            },
        );
        self.applied.insert(id, tab.frame);
        // A new native mouse-down can arrive after this window has already
        // moved again, before the next membership scan. Keep the confirmed
        // compositor frame in its new workspace, not the requested target.
        self.observed_frames.insert(
            id,
            ObservedFrame {
                pid: drop.pid,
                space: drop.destination,
                area: tab.destination_area,
                frame,
            },
        );
        self.queue_direct(drop.destination, id);
        self.queue_direct(drop.source, id);
        self.invalidate();
        // Do not use AXFrontmost: it can surface inactive siblings in other piles.
        let window = &self.windows[&id];
        if !crate::ui::input_boundary_pending() && !ax::focus_is_protected(window.pid) {
            ax::focus_only_window(window.element.0);
        }
    }
}
