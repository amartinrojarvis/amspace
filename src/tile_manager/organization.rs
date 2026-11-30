//! One explicit organization only. No periodic snapshots, disk history or cross-Space replay.
use super::*;

pub(crate) struct Previous {
    key: Workspace,
    area: NSRect,
    desktop: Option<Desktop>,
    exact: Option<scenes::SceneLayout>,
    layout_pref: Option<isize>,
    members: Vec<Member>,
}
struct Member {
    id: u32,
    pid: i32,
    element: ax::Owned,
    float: bool,
    original: NSRect,
    original_area: NSRect,
}
struct Record {
    before: Previous,
    after: Desktop,
    scene: Option<(crate::scene_library::Entry, Box<scenes::SceneApply>)>,
}
#[derive(Default)]
pub(super) struct History(Option<Box<Record>>);

impl Manager {
    pub(crate) fn organization_before(
        &self,
        key: Workspace,
        defaults: Option<Obj>,
    ) -> Option<Previous> {
        let area = self
            .active_areas
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, r)| *r)
            .or_else(|| area(key.0))?;
        let members = self
            .windows
            .iter()
            .filter(|(_, w)| w.space == key)
            .map(|(&id, w)| Member {
                id,
                pid: w.pid,
                element: w.element.clone(),
                float: self.floating.contains(&id),
                original: w.original,
                original_area: w.original_area,
            })
            .collect();
        let layout_pref = defaults.map(|d| pref_or(d, &layout_key(key), isize::MIN));
        Some(Previous {
            key,
            area,
            desktop: self.desktops.get(&key).cloned(),
            exact: self.scene_layouts.get(&key).cloned(),
            layout_pref,
            members,
        })
    }
    pub(crate) fn remember_organization(&mut self, before: Option<Previous>) {
        self.history.0 = before.and_then(|before| {
            let after = self.desktops.get(&before.key)?.clone();
            Some(Box::new(Record {
                before,
                after,
                scene: None,
            }))
        });
    }
    pub(super) fn remember_group(&mut self, key: Workspace, proposed: &Desktop) {
        let Some(current) = self.desktops.get(&key) else {
            return;
        };
        if current.groups() == proposed.groups() {
            return;
        }
        // Moving to or from floating changes membership, not just organization.
        let ids = |d: &Desktop| {
            d.order
                .iter()
                .chain(d.groups().iter().flat_map(|g| &g.members))
                .copied()
                .collect::<HashSet<_>>()
        };
        if ids(current) != ids(proposed) {
            self.history.0 = None;
            return;
        }
        self.history.0 = self.organization_before(key, None).map(|before| {
            Box::new(Record {
                before,
                after: proposed.clone(),
                scene: None,
            })
        });
    }
    pub(crate) fn remember_scene(
        &mut self,
        entry: crate::scene_library::Entry,
        mut apply: Box<scenes::SceneApply>,
    ) {
        self.remember_organization(apply.previous.take());
        if let Some(record) = &mut self.history.0 {
            record.scene = Some((entry, apply));
        }
    }
    pub(crate) fn start_scene_undo(
        &mut self,
    ) -> Result<Option<(crate::scene_library::Entry, Box<scenes::SceneApply>)>, String> {
        let Some(record) = &self.history.0 else {
            return Ok(None);
        };
        let Some((_, apply)) = &record.scene else {
            return Ok(None);
        };
        if self.desktops.get(&record.before.key) != Some(&record.after)
            || !self.scene_can_revert(apply)
        {
            return Err(crate::tr_format!(
                "El escritorio ha cambiado desde la carga de la escena. No se ha modificado ninguna ventana.",
                "The desktop changed since the scene was loaded. No windows were changed."
            ));
        }
        let record = self.history.0.take().unwrap();
        let (entry, mut apply) = record.scene.unwrap();
        apply.start_reverting(record.before);
        Ok(Some((entry, apply)))
    }
    pub(crate) fn undo_model(&mut self, defaults: Obj) -> Result<(), String> {
        let stale = || {
            crate::tr_format!(
                "La organización cambió o aún se está colocando. No se modificó ninguna ventana.",
                "The layout changed or is still settling. No windows were changed."
            )
        };
        if self.gesture_captured()
            || self.presentation_blocks_input()
            || self.space_reentry.is_some()
            || crate::ui::geometry_barrier_pending()
        {
            return Err(stale());
        }
        let record = self.history.0.as_ref().ok_or_else(|| {
            crate::tr_format!(
                "No hay una organización que deshacer.",
                "There is no layout change to undo."
            )
        })?;
        let before = &record.before;
        if self.desktops.get(&before.key) != Some(&record.after)
            || !spaces::visible_desktops().contains(&before.key)
            || area(before.key.0) != Some(before.area)
            || pref(defaults, &format!("tile.off.{}", before.key.1)) != 0
            || self
                .windows
                .values()
                .filter(|w| w.space == before.key)
                .count()
                != before.members.len()
        {
            return Err(stale());
        }
        let mut fallback = None;
        for Member {
            id,
            pid,
            element,
            float: floating,
            ..
        } in &before.members
        {
            let w = self.windows.get(id).ok_or_else(stale)?;
            if w.space != before.key
                || w.pid != *pid
                || !unsafe { ax::CFEqual(w.element.0, element.0) }
                || self.floating.contains(id) != *floating
                || self.transitions.contains_key(id)
                || self.verifications.contains_key(id)
            {
                return Err(stale());
            }
            if *floating {
                continue;
            }
            let target = self
                .applied
                .get(id)
                .copied()
                .or_else(|| self.scene_layouts.get(&before.key)?.frames.get(id).copied())
                .or_else(|| {
                    fallback
                        .get_or_insert_with(|| {
                            let mut frames = record.after.window_frames(before.area, 10.);
                            frames.extend(hidden_tab_frames(&record.after, &frames));
                            frames.into_iter().collect::<HashMap<_, _>>()
                        })
                        .get(id)
                        .copied()
                })
                .ok_or_else(stale)?;
            if spaces::window_space(*id) != Some(before.key.1)
                || !ws::owned_visible_frame(*pid, *id).is_some_and(|f| near(f, target))
                || !ax::geometry(element.0).is_some_and(|(p, s)| near(NSRect::new(p, s), target))
            {
                return Err(stale());
            }
        }
        let record = self.history.0.take().unwrap();
        self.cancel_desktop_placements(&record.after);
        self.restore_organization(defaults, record.before);
        Ok(())
    }
    pub(crate) fn restore_organization(&mut self, defaults: Obj, before: Previous) {
        let key = before.key;
        if let Some(exact) = before.exact {
            self.scene_layouts.insert(key, exact);
        } else {
            self.scene_layouts.remove(&key);
        }
        if let Some(desktop) = before.desktop {
            self.desktops.insert(key, desktop);
        } else {
            self.desktops.remove(&key);
        }
        for Member {
            id,
            pid,
            element,
            float,
            original,
            original_area,
        } in before.members
        {
            if let Some(w) = self.windows.get_mut(&id).filter(|w| {
                w.pid == pid && w.space == key && unsafe { ax::CFEqual(w.element.0, element.0) }
            }) {
                w.original = original;
                w.original_area = original_area;
                if float {
                    self.floating.insert(id);
                } else {
                    self.floating.remove(&id);
                }
                self.cancel_window_placement(id);
            }
        }
        if let Some(value) = before.layout_pref {
            if value == isize::MIN {
                unsafe {
                    let _: () = msg_send![defaults,removeObjectForKey:&*NSString::from_str(&layout_key(key))];
                }
            } else {
                save(defaults, &layout_key(key), value);
            }
        }
        self.invalidate();
    }
}
