use super::*;
use crate::tile_manager::window_diagnosis::Remedy;

impl App {
    fn inspection_block(&self) -> Option<String> {
        if !ax::trusted() {
            Some(crate::tr_format!(
                "Concede Accesibilidad a AMSpace en los ajustes de macOS.",
                "Grant AMSpace Accessibility permission in macOS Settings."
            ))
        } else if crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj, "tile.enabled")
            == 0
            || self.tiling_paused
        {
            Some(crate::tr_format!(
                "Mosaico está desactivado o en pausa. Actívalo o reanúdalo en Ajustes.",
                "Tiling is disabled or paused. Enable or resume it in Settings."
            ))
        } else if self.switching.is_some()
            || self.transfer.is_some()
            || self.scene_owns_geometry()
            || self.sleeping
            || input_boundary_pending()
            || self.tile_manager.gesture_captured()
            || focus::secure_input()
        {
            Some(crate::tr_format!(
                "Termina la interacción actual y vuelve a consultar.",
                "Finish the current interaction and inspect again."
            ))
        } else {
            None
        }
    }

    pub(super) fn diagnose_window(&mut self) {
        let Some(settings) = &self.settings else {
            return;
        };
        let attached: Obj = unsafe { msg_send![settings, attachedSheet] };
        if !attached.is_null() {
            return;
        }
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let diagnosis = match self.inspection_block() {
            Some(reason) => Err(reason),
            None => self.tile_manager.inspect_focused(defaults),
        };
        let (heading, message) = match &diagnosis {
            Ok(info) => (
                crate::tr_format!("Ventana activa · {}", "Active window · {}", info.name),
                info.detail.as_str(),
            ),
            Err(reason) => (
                crate::tr_format!("Diagnóstico de ventana", "Window diagnosis"),
                reason.as_str(),
            ),
        };
        let permission = !ax::trusted();
        let title = match diagnosis.as_ref().ok().and_then(|info| info.remedy) {
            Some(Remedy::Rules) => Some(crate::i18n::tr("Apps flotantes…")),
            Some(Remedy::Templates) => Some(crate::i18n::tr("Ver plantillas")),
            Some(Remedy::Include) => Some(crate::i18n::tr("Incluir en el mosaico")),
            Some(Remedy::Refresh) => Some(crate::i18n::tr("Volver a detectar")),
            None if permission => Some(crate::i18n::tr("Abrir Accesibilidad")),
            None => None,
        };
        unsafe {
            let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
            let _: () = msg_send![&alert, setMessageText:&*NSString::from_str(&heading)];
            let _: () = msg_send![&alert, setInformativeText:&*NSString::from_str(message)];
            // Return dismisses: never reorganize the desktop by default.
            let _: Obj = msg_send![&alert, addButtonWithTitle:&*NSString::from_str(crate::i18n::tr("Cerrar"))];
            if let Some(title) = title {
                let _: Obj = msg_send![&alert, addButtonWithTitle:&*NSString::from_str(title)];
            }
            let completion = block2::RcBlock::new(move |response: isize| {
                if response != 1001 {
                    return;
                }
                with_app(|app| {
                    if permission && !ax::trusted() {
                        app.watch_permission();
                        open_url(
                            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                        );
                        return;
                    }
                    let Some(previous) = diagnosis.as_ref().ok() else {
                        return;
                    };
                    let defaults = Retained::as_ptr(&app.defaults) as Obj;
                    if app.inspection_block().is_some()
                        || !app
                            .tile_manager
                            .inspect_focused(defaults)
                            .is_ok_and(|new| previous.still_describes(&new))
                    {
                        app.show_notice(
                            &crate::tr_format!(
                                "La ventana o su estado cambió. Vuelve a consultar.",
                                "The window or its state changed. Inspect again."
                            ),
                            crate::discovery::NoticeKind::Info,
                        );
                        return;
                    }
                    match previous.remedy {
                        Some(Remedy::Rules) => app.show_tile_rules(),
                        Some(Remedy::Templates) => app.toggle_picker_for(previous.workspace),
                        Some(Remedy::Refresh) => {
                            app.tile_manager.invalidate();
                            app.kick_tiling();
                        }
                        Some(Remedy::Include) => match app.tile_manager.include_inspected(previous)
                        {
                            Ok(()) => app.update_tile_timer(),
                            Err(message) => {
                                app.show_notice(message, crate::discovery::NoticeKind::Info)
                            }
                        },
                        None => {}
                    }
                });
            });
            let _: () = msg_send![&alert, beginSheetModalForWindow:&**settings, completionHandler:&*completion];
        }
    }
}
