//! Explicit inspection only. Never persist window identities or put document titles in feedback.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Remedy {
    Include,
    Templates,
    Rules,
    Refresh,
}

pub(crate) struct Inspection {
    pub name: String,
    pub detail: String,
    pub remedy: Option<Remedy>,
    pub workspace: Option<Workspace>,
    pid: i32,
    id: u32,
    element: ax::Owned,
}
impl Inspection {
    pub fn still_describes(&self, other: &Inspection) -> bool {
        self.pid == other.pid
            && self.id == other.id
            && self.workspace == other.workspace
            && self.remedy == other.remedy
            && unsafe { ax::CFEqual(self.element.0, other.element.0) }
    }
}

impl Manager {
    pub(crate) fn inspect_focused(&self, defaults: Obj) -> Result<Inspection, String> {
        let unreadable = || {
            crate::tr_format!(
                "No se ha podido confirmar una ventana activa y visible. Selecciona la ventana en su aplicación y vuelve a consultar.",
                "No active, visible window could be confirmed. Select the window in its app and inspect again."
            )
        };
        let pid: i32 = unsafe {
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let front: Obj = msg_send![workspace, frontmostApplication];
            if front.is_null() {
                return Err(unreadable());
            }
            msg_send![front, processIdentifier]
        };
        if pid == std::process::id() as i32 {
            return Err(unreadable());
        }
        let element = ax::application(pid)
            .and_then(|app| ax::attr(app.0, "AXFocusedWindow"))
            .ok_or_else(unreadable)?;
        let id = ax::window_id(element.0).ok_or_else(unreadable)?;
        let frame = ws::owned_visible_frame(pid, id).ok_or_else(unreadable)?;
        let native = spaces::window_space(id).ok_or_else(unreadable)?;
        let key = workspace_at_frame(native, frame, &self.active_areas);
        let tracked = self
            .windows
            .get(&id)
            .filter(|w| w.pid == pid && Some(w.space) == key);
        let desktop = key.and_then(|k| self.desktops.get(&k));
        let (detail, remedy) = if self.space_quiet_until.is_some()
            || self.space_reentry.is_some()
            || self.presentation != crate::desktop_mode::Mode::Normal
        {
            (
                crate::tr_format!(
                    "El escritorio está en transición. Vuelve a consultar cuando termine.",
                    "The desktop is in transition. Inspect again once it settles."
                ),
                None,
            )
        } else if ax::flag(element.0, "AXFullScreen") {
            (
                crate::tr_format!(
                    "La ventana está a pantalla completa; sal de ese modo para usar Mosaico.",
                    "The window is fullscreen. Exit fullscreen to tile it."
                ),
                None,
            )
        } else if !spaces::visible_desktops().iter().any(|k| k.1 == native) {
            (
                crate::tr_format!(
                    "Este no es un escritorio normal visible.",
                    "This is not a visible regular desktop."
                ),
                None,
            )
        } else if pref(defaults, &format!("tile.off.{native}")) != 0 {
            (
                crate::tr_format!(
                    "Mosaico está desactivado para este escritorio. Actívalo en los ajustes de este escritorio.",
                    "Tiling is off for this desktop. Enable it in this desktop’s settings."
                ),
                None,
            )
        } else if crate::tile_rules::floats(defaults, pid) {
            (
                crate::tr_format!(
                    "Hay una excepción que mantiene flotantes las ventanas de esta aplicación.",
                    "An application rule keeps its windows floating."
                ),
                Some(Remedy::Rules),
            )
        } else if !ax::tileable(element.0) {
            (
                crate::tr_format!(
                    "No se ha confirmado una ventana estándar movible y redimensionable. Los diálogos y paneles auxiliares se dejan a macOS.",
                    "A standard movable, resizable window could not be confirmed. Dialogs and utility panels are left to macOS."
                ),
                None,
            )
        } else if let (Some(w), Some(desktop), Some(area)) =
            (tracked, desktop, key.and_then(|k| area(k.0)))
        {
            if desktop.order.contains(&id) || desktop.is_hidden_tab(id) {
                if self.constrained.contains_key(&id) {
                    (
                        crate::tr_format!(
                            "Está en Mosaico, pero la aplicación no aceptó el último tamaño o posición.",
                            "This window is tiled, but its app did not accept the last size or position."
                        ),
                        Some(Remedy::Templates),
                    )
                } else {
                    (
                        crate::tr_format!(
                            "La ventana ya pertenece al mosaico de este escritorio.",
                            "This window already belongs to this desktop’s layout."
                        ),
                        None,
                    )
                }
            } else if arrival_proposal(desktop, id, None, area, Some(&self.minimum_sizes)).is_none()
            {
                (
                    crate::tr_format!(
                        "No cabe con la plantilla y los tamaños mínimos actuales.",
                        "It does not fit the current template and minimum sizes."
                    ),
                    Some(Remedy::Templates),
                )
            } else if self.floating.contains(&id) && unsafe { ax::CFEqual(w.element.0, element.0) }
            {
                (
                    crate::tr_format!(
                        "Está marcada como flotante y hay un hueco disponible.",
                        "It is marked floating and there is room in the layout."
                    ),
                    Some(Remedy::Include),
                )
            } else {
                (
                    crate::tr_format!(
                        "El inventario todavía no confirma su incorporación.",
                        "The inventory has not yet confirmed its admission."
                    ),
                    Some(Remedy::Refresh),
                )
            }
        } else {
            (
                crate::tr_format!(
                    "El inventario todavía no confirma su incorporación.",
                    "The inventory has not yet confirmed its admission."
                ),
                Some(Remedy::Refresh),
            )
        };
        Ok(Inspection {
            name: app_name(pid).unwrap_or_else(|| format!("PID {pid}")),
            detail,
            remedy,
            workspace: key,
            pid,
            id,
            element,
        })
    }

    pub(crate) fn include_inspected(
        &mut self,
        inspection: &Inspection,
    ) -> Result<(), &'static str> {
        let stale = crate::i18n::tr("Esta ventana ya no está gestionada por Mosaico.");
        let key = inspection.workspace.ok_or(stale)?;
        let current = area(key.0).ok_or(stale)?;
        let from = ws::owned_visible_frame(inspection.pid, inspection.id).ok_or(stale)?;
        if inspection.remedy != Some(Remedy::Include)
            || !self.floating.contains(&inspection.id)
            || !self.windows.get(&inspection.id).is_some_and(|w| {
                w.pid == inspection.pid
                    && w.space == key
                    && unsafe { ax::CFEqual(w.element.0, inspection.element.0) }
            })
            || spaces::window_space(inspection.id) != Some(key.1)
            || !spaces::visible_desktops().contains(&key)
            || crate::ui::input_boundary_pending()
            || self.gesture_captured()
        {
            return Err(stale);
        }
        self.toggle_float_window(inspection.id, from, current)
    }
}
