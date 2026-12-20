//! A released gesture owns final geometry, not an easing animation. Native
//! IPC may block: issue at most one changed window before yielding to AppKit.
use super::*;
use std::collections::VecDeque;

pub(super) struct Batch {
    key: Workspace,
    area: NSRect,
    model: Desktop,
    cause: Cause,
    resize: Option<(u32, NSRect)>,
    remaining: VecDeque<(u32, i32, NSRect)>,
    wrote: bool,
    unavailable: bool,
}
impl Manager {
    pub(super) fn queue_direct(&mut self, key: Workspace, hand: u32) {
        self.queue_batch(key, hand, None);
    }
    pub(super) fn queue_resize(&mut self, key: Workspace, hand: u32, start: NSRect) {
        self.queue_batch(key, hand, self.bounce.then_some((hand, start)));
    }
    fn queue_batch(&mut self, key: Workspace, hand: u32, resize: Option<(u32, NSRect)>) {
        self.direct.retain(|old| old.key != key);
        let Some(&(_, area)) = self.active_areas.iter().find(|(k, _)| *k == key) else {
            return;
        };
        let Some(model) = self.desktops.get(&key) else {
            return;
        };
        let mut frames = model.window_frames(area, 10.);
        let hidden = hidden_tab_frames(model, &frames);
        frames.extend(hidden);
        timing::hand(hand);
        let mut targets = VecDeque::with_capacity(frames.len());
        for (id, frame) in frames {
            let Some(w) = self
                .windows
                .get(&id)
                .filter(|w| w.space == key && !self.floating.contains(&id))
            else {
                continue;
            };
            timing::planned(id);
            // Submit neighbours before the already manipulated native window.
            if id == hand {
                targets.push_front((id, w.pid, frame));
            } else {
                targets.push_back((id, w.pid, frame));
            }
            self.transitions.remove(&id);
            self.verifications.remove(&id);
            self.events.owners.insert(w.pid);
        }
        if targets.front().is_some_and(|(id, _, _)| *id == hand) {
            targets.rotate_left(1);
        }
        if !targets.is_empty() {
            self.direct.push_back(Batch {
                resize,
                key,
                area,
                model: model.clone(),
                cause: Cause::current(),
                remaining: targets,
                wrote: false,
                unavailable: false,
            });
        }
        self.events.inventory = true;
    }
    pub(super) fn cancel_direct_between(&mut self, source: Workspace, destination: Workspace) {
        self.direct
            .retain(|batch| batch.key != source && batch.key != destination);
    }
    pub(crate) fn drain_direct(&mut self) -> bool {
        if self.tab_transfer_pending() {
            return false;
        }
        let Some(mut batch) = self.direct.pop_front() else {
            return false;
        };
        let _scope = timing::enter(batch.cause);
        if crate::ui::input_boundary_pending()
            || self.gesture_captured()
            || self.space_quiet_until.is_some()
            || self.space_reentry.is_some()
            || !ax::trusted()
            || crate::focus::secure_input()
            || self.presentation_blocks_input()
            || area(batch.key.0) != Some(batch.area)
            || self.desktops.get(&batch.key) != Some(&batch.model)
            || !spaces::desktop_inventory().is_some_and(|s| s.normal.contains(&batch.key))
        {
            timing::mark(Effect::Superseded);
            return true;
        }
        // Even a read from a slow AX owner can run a nested event loop.
        // Yield between targets, including unchanged ones, not only after writes.
        if let Some((id, pid, target)) = batch.remaining.pop_front() {
            match self.place_direct_target(&batch, id, pid, target) {
                Some(wrote) => batch.wrote |= wrote,
                None => batch.unavailable = true,
            }
        }
        if !batch.remaining.is_empty() {
            self.direct.push_front(batch);
        } else if batch.unavailable {
            timing::mark(Effect::Rejected);
        } else if !batch.wrote {
            timing::mark(Effect::NoChange);
        }
        true
    }
    fn place_direct_target(
        &mut self,
        batch: &Batch,
        id: u32,
        pid: i32,
        target: NSRect,
    ) -> Option<bool> {
        let w = self
            .windows
            .get(&id)
            .filter(|w| w.pid == pid && w.space == batch.key && !self.floating.contains(&id))?;
        let actual = ws::owned_visible_frame(pid, id)?;
        if near(actual, target) {
            // Optional pulse only after both native sources confirm the
            // released edge. Neighbours and hidden tabs stay on the direct path.
            let recoil = batch
                .resize
                .filter(|(hand, _)| *hand == id && self.bounce && self.animated == Some(true))
                .and_then(|(_, start)| crate::tiling::resize_recoil(start, target));
            if batch.cause.present() || recoil.is_some() {
                if spaces::window_space(id) != Some(batch.key.1)
                    || ax::window_id(w.element.0) != Some(id)
                    || !ax::geometry(w.element.0)
                        .is_some_and(|(p, s)| near(NSRect::new(p, s), target))
                {
                    return None;
                }
                if let Some(recoil) = recoil {
                    if crate::ui::input_boundary_pending()
                        || crate::tile_mouse::primary_button_down()
                    {
                        return None;
                    }
                    self.observed_frames.remove(&id);
                    self.transitions.insert(
                        id,
                        Transition {
                            cause: batch.cause,
                            _geometry_session: ax::GeometrySession::shared(w.element.0),
                            from: actual,
                            to: target,
                            last: actual,
                            sampled_elapsed: 0.,
                            started: None,
                            recoil: Some(recoil),
                            released: true,
                        },
                    );
                    return Some(true);
                }
                timing::confirmed(id);
            }
            return Some(false);
        }
        if !self.needs_placement(id, target, Some(actual), false)
            || spaces::window_space(id) != Some(batch.key.1)
            || ax::window_id(w.element.0) != Some(id)
            || crate::ui::input_boundary_pending()
        {
            return None;
        }
        self.observed_frames.remove(&id);
        let mut v = Verification::new(target);
        v.accepted = ax::set_frame_while(
            w.element.0,
            target,
            placement_guard(crate::tile_mouse::primary_button_down),
        );
        self.verifications.insert(id, v);
        self.applied.insert(id, target);
        Some(true)
    }
}
