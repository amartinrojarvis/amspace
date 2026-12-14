//! A status-menu operation on the same pair of tiles as a title-bar drop.
use super::*;

pub(crate) struct StackMenu {
    pub(crate) source: TabContext,
    pub(crate) targets: Vec<(i32, TabGroupTarget)>,
}

impl Manager {
    pub(crate) fn stack_menu(&self, pid: i32, id: u32) -> Option<StackMenu> {
        let w = self.windows.get(&id)?;
        let key = w.space;
        if w.pid != pid || !self.can_tile_drag(id, key) {
            return None;
        }
        let desktop = self.desktops.get(&key)?;
        let area = self.active_areas.iter().find(|(k, _)| *k == key)?.1;
        let mut targets = Vec::new();
        for &leaf in &desktop.order {
            if leaf == id {
                continue;
            }
            let Some(other) = self.windows.get(&leaf) else {
                continue;
            };
            if other.space != key || self.floating.contains(&leaf) {
                continue;
            }
            let title = app_name(other.pid).unwrap_or_else(|| format!("#{}", leaf));
            targets.push((
                other.pid,
                TabGroupTarget {
                    id: leaf,
                    title,
                    unavailable: group_rejection(desktop, &self.minimum_sizes, id, leaf, area),
                },
            ));
        }
        // A window title is only needed to disambiguate duplicate app names.
        let mut stalled = HashSet::new();
        let names: Vec<_> = targets.iter().map(|(_, t)| t.title.clone()).collect();
        for (i, (_, t)) in targets.iter_mut().enumerate() {
            if names.iter().filter(|n| **n == t.title).count() > 1 {
                let label = window_label(&self.windows[&t.id], &self.events, &mut stalled, None);
                let label = label.chars().take(48).collect::<String>();
                t.title = format!("{} · {}  {}", t.title, i + 1, label);
            }
        }
        (!targets.is_empty()).then(|| StackMenu {
            source: TabContext {
                id,
                pid,
                workspace: key,
                baseline: desktop.clone(),
                area,
            },
            targets,
        })
    }

    pub(crate) fn stack_selected(
        &mut self,
        menu: &StackMenu,
        index: usize,
        focus: impl FnOnce() -> Option<(i32, u32)>,
    ) -> Result<(), &'static str> {
        self.tab_identity_guards()?;
        let stale =
            crate::i18n::tr("Las ventanas del escritorio cambiaron; vuelve a abrir el menú.");
        let s = &menu.source;
        let (pid, target) = menu.targets.get(index).ok_or(stale)?;
        let key = s.workspace;
        if self.desktops.get(&key) != Some(&s.baseline)
            || !self.active_areas.contains(&(key, s.area))
            || !spaces::visible_desktops().contains(&key)
            || area(key.0) != Some(s.area)
        {
            return Err(stale);
        }
        for (owner, id) in [(s.pid, s.id), (*pid, target.id)] {
            let w = self.windows.get(&id).ok_or(stale)?;
            if w.pid != owner
                || w.space != key
                || !self.can_tile_drag(id, key)
                || ws::owned_visible_frame(owner, id).is_none()
                || spaces::window_space(id) != Some(key.1)
                || ax::window_id(w.element.0) != Some(id)
                || !ax::tileable(w.element.0)
                || ax::focus_is_protected(owner)
            {
                return Err(stale);
            }
        }
        let proposed =
            tab_group_proposal(&s.baseline, &self.minimum_sizes, s.id, target.id, s.area)?;
        if focus() != Some((s.pid, s.id))
            || crate::ui::input_boundary_pending()
            || crate::tile_mouse::primary_button_down()
            || crate::focus::secure_input()
        {
            return Err(stale);
        }
        self.commit_tab_model(key, s.id, proposed);
        self.queue_direct(key, s.id);
        Ok(())
    }
}
