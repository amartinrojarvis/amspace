//! Settings-only AppKit views. No observers, captures or window-server reads.
use super::*;
use crate::i18n::tr;

// Do not dispatch through change: shared tags belong to several panels,
// including the scene name field. Only the current menu can send this action.
pub(super) extern "C-unwind" fn jump(_: Obj, _: Sel, sender: Obj) {
    with_app(|app| unsafe {
        if sender == app.settings_jump && !sender.is_null() {
            app.jump_to_setting(msg_send![sender, indexOfSelectedItem]);
        }
    });
}

// Anchors are control tags in the selected document, never stored preferences.
pub(super) const TOPICS: &[(SettingsPage, isize, &str)] = &[
    (SettingsPage::General, 120, "Idioma"),
    (SettingsPage::General, 5, "Abrir al iniciar sesión"),
    (SettingsPage::General, 8, "Actualizaciones"),
    (SettingsPage::General, 99, "Soporte"),
    (SettingsPage::MenuBar, 0, "Barra de menús"),
    (SettingsPage::Windows, 1, "Borde de la ventana activa"),
    (SettingsPage::Windows, 2, "Enfocar al pasar el cursor"),
    (SettingsPage::Windows, 170, "Actividad en segundo plano"),
    (SettingsPage::Mosaic, 180, "Organización inteligente"),
    (SettingsPage::Mosaic, 130, "Escenas de trabajo"),
    (SettingsPage::Mosaic, 77, "Distribuciones predeterminadas"),
    (SettingsPage::Mosaic, 41, "Mosaico en este escritorio"),
    (SettingsPage::Mosaic, 43, "Colocación y gestos"),
    (SettingsPage::Mosaic, 65, "Pestañas del mosaico"),
    (SettingsPage::Mosaic, 46, "Excepciones"),
    (
        SettingsPage::Shortcuts,
        90,
        "Navegación y traslado de ventanas",
    ),
    (SettingsPage::Shortcuts, 300, "Combinaciones de teclas"),
    (SettingsPage::Shortcuts, 94, "Atajos de pestañas"),
];

fn subtitle(page: SettingsPage) -> &'static str {
    tr(match page {
        SettingsPage::General => "Idioma, inicio, actualizaciones y ayuda",
        SettingsPage::MenuBar => "Apariencia del indicador y de los escritorios",
        SettingsPage::Windows => "Borde, foco y actividad en otros escritorios",
        SettingsPage::Mosaic => "Escenas, distribuciones, gestos y pestañas",
        SettingsPage::Shortcuts => "Navegación, traslado y combinaciones de teclas",
    })
}

pub(super) unsafe fn surface(parent: Obj, frame: NSRect, fill: Obj, radius: f64) -> Obj {
    unsafe {
        let view = alloc_view(class!(NSBox), frame);
        let _: () = msg_send![&view, setBoxType:4usize];
        let _: () = msg_send![&view, setTitlePosition:0usize];
        let _: () = msg_send![&view, setTransparent:false];
        let _: () = msg_send![&view, setBorderWidth:0f64];
        let _: () = msg_send![&view, setCornerRadius:radius];
        let _: () = msg_send![&view, setFillColor:fill];
        let _: () = msg_send![parent, addSubview:&*view];
        Retained::as_ptr(&view) as Obj
    }
}

pub(super) unsafe fn divider(parent: Obj, x: f64, y: f64, width: f64) {
    unsafe {
        let edge: Obj = msg_send![class!(NSColor), separatorColor];
        surface(parent, rect(x, y, width, 0.5), edge, 0.);
    }
}

pub(super) unsafe fn badge(parent: Obj, x: f64, y: f64, symbol: &str, index: usize) {
    unsafe {
        let fill: Obj = match index {
            0 => msg_send![class!(NSColor), systemGrayColor],
            1 => msg_send![class!(NSColor), systemBlueColor],
            2 => msg_send![class!(NSColor), systemIndigoColor],
            3 => msg_send![class!(NSColor), systemOrangeColor],
            4 => msg_send![class!(NSColor), systemTealColor],
            _ => msg_send![class!(NSColor), systemPurpleColor],
        };
        let icon: Obj = msg_send![class!(NSImage), imageWithSystemSymbolName:&*NSString::from_str(symbol), accessibilityDescription:ptr::null::<AnyObject>()];
        if icon.is_null() {
            return;
        }
        surface(parent, rect(x, y, 24., 24.), fill, 6.);
        let image = alloc_view(class!(NSImageView), rect(x + 3., y + 3., 18., 18.));
        let white: Obj = msg_send![class!(NSColor), whiteColor];
        let _: () = msg_send![&image, setImage:icon];
        let _: () = msg_send![&image, setContentTintColor:white];
        let _: () = msg_send![&image, setAccessibilityElement:false];
        let _: () = msg_send![parent, addSubview:&*image];
    }
}

impl App {
    pub(super) unsafe fn settings_chrome(&mut self, root: Obj, target: Obj, size: NSSize) {
        unsafe {
            let (width, h) = (size.width, size.height);
            let sidebar = alloc_view(class!(NSVisualEffectView), rect(0., 0., 204., h));
            let _: () = msg_send![&sidebar, setMaterial:7isize];
            let _: () = msg_send![&sidebar, setBlendingMode:0isize];
            let _: () = msg_send![root, addSubview:&*sidebar];
            let side = Retained::as_ptr(&sidebar) as Obj;
            let icon = alloc_view(class!(NSImageView), rect(14., h - 96., 54., 54.));
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let image: Obj = msg_send![app, applicationIconImage];
            let _: () = msg_send![&icon, setImage:image];
            let _: () = msg_send![side, addSubview:&*icon];
            label(
                side,
                rect(75., h - 72., 126., 26.),
                "AMSpace",
                19.,
                0.46,
                false,
            );
            label(
                side,
                rect(75., h - 90., 123., 18.),
                env!("CARGO_PKG_VERSION"),
                12.,
                0.2,
                true,
            );
            self.settings_navigation =
                build_navigation(side, rect(10., h - 326., 184., 208.), target, false);
            divider(side, 19., 228., 166.);
            label(
                side,
                rect(19., 192., 166., 20.),
                tr("Escritorio activo"),
                12.,
                0.3,
                true,
            );
            self.preview = label(
                side,
                rect(19., 160., 166., 28.),
                &self.last_title,
                18.,
                0.3,
                false,
            );
            self.pause_button = button(
                side,
                rect(15., 117., 174., 32.),
                tr("Pausar Mosaico"),
                target,
                110,
            );
            divider(side, 19., 101., 166.);
            build_navigation(side, rect(10., 12., 184., 82.), target, true);

            self.page_title = label(
                root,
                rect(232., h - 64., width - 398., 36.),
                tr(SETTINGS_SECTIONS[0].1),
                26.,
                0.46,
                false,
            );
            self.page_subtitle = label(
                root,
                rect(232., h - 88., width - 266., 22.),
                subtitle(SettingsPage::General),
                13.,
                0.,
                true,
            );
            let menu: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
            let menu: Retained<AnyObject> = msg_send![menu, initWithFrame:rect(width - 158., h - 65., 122., 30.), pullsDown:true];
            let title = NSString::from_str(tr("Ir a…"));
            let _: () = msg_send![&menu, addItemWithTitle:&*title];
            for &(page, _, name) in TOPICS {
                let _: () = msg_send![&menu, addItemWithTitle:&*NSString::from_str(tr(name))];
                if let Some((_, _, symbol)) = SETTINGS_SECTIONS.iter().find(|&&(p, _, _)| p == page)
                {
                    let item: Obj = msg_send![&menu, lastItem];
                    let image: Obj = msg_send![class!(NSImage), imageWithSystemSymbolName:&*NSString::from_str(symbol), accessibilityDescription:ptr::null::<AnyObject>()];
                    let _: () = msg_send![item, setImage:image];
                }
            }
            self.settings_jump = Retained::as_ptr(&menu) as Obj;
            let _: () =
                msg_send![&menu, setAccessibilityLabel:&*NSString::from_str(tr("Ir a un ajuste"))];
            let _: () = msg_send![&menu, setTarget:target];
            let _: () = msg_send![&menu, setAction:sel!(jumpToSetting:)];
            let _: () = msg_send![root, addSubview:&*menu];
            divider(
                root,
                232.,
                69. + super::permission_extra_height(),
                width - 270.,
            );
        }
    }

    pub(super) unsafe fn settings_page(&mut self, index: usize) {
        unsafe {
            let Some(&(page, title, _)) = SETTINGS_SECTIONS.get(index) else {
                return;
            };
            if self.tabs.is_null() {
                return;
            }
            if let Some(window) = &self.settings {
                settings_colors::dismiss(Retained::as_ptr(window) as Obj);
            }
            let _: () = msg_send![self.tabs, selectTabViewItemAtIndex:index];
            text(self.page_title, tr(title));
            text(self.page_subtitle, subtitle(page));
            if page == SettingsPage::MenuBar {
                self.refresh_space_rows(true);
            }
        }
    }

    unsafe fn jump_to_setting(&mut self, selected: isize) {
        unsafe {
            let Some(&(page, tag, _)) = TOPICS.get((selected - 1) as usize) else {
                return;
            };
            let Some(index) = SETTINGS_SECTIONS.iter().position(|&(p, _, _)| p == page) else {
                return;
            };
            let rows: Obj = msg_send![class!(NSIndexSet), indexSetWithIndex:index];
            let _: () = msg_send![self.settings_navigation, selectRowIndexes:rows, byExtendingSelection:false];
            // Selection notifications are reentrant while App is borrowed.
            self.settings_page(index);
            if tag == 0 {
                return;
            }
            let item: Obj = msg_send![self.tabs, selectedTabViewItem];
            let page: Obj = msg_send![item, view];
            let field: Obj = msg_send![page, viewWithTag:tag];
            if field.is_null() {
                return;
            }
            let scroll: Obj = msg_send![field, enclosingScrollView];
            if scroll.is_null() {
                return;
            }
            let document: Obj = msg_send![scroll, documentView];
            let frame: NSRect = msg_send![field, frame];
            let bounds: NSRect = msg_send![document, bounds];
            let clip: Obj = msg_send![scroll, contentView];
            let viewport: NSRect = msg_send![clip, bounds];
            let y = ((frame.origin.y + frame.size.height + 66.).min(bounds.size.height)
                - viewport.size.height)
                .max(0.);
            let _: () = msg_send![clip, scrollToPoint:NSPoint::new(0., y)];
            let _: () = msg_send![scroll, reflectScrolledClipView:clip];
        }
    }
}

impl App {
    pub(super) unsafe fn general_content(&mut self, root: Obj, target: Obj, width: f64) {
        unsafe {
            card(root, rect(0., 382., width, 166.));
            badge(root, 18., 502., "globe", 1);
            label(
                root,
                rect(53., 500., 140., 24.),
                tr("Idioma"),
                14.,
                0.3,
                false,
            );
            let language = popup(
                root,
                rect(width - 186., 497., 168., 30.),
                &[tr("Sistema"), "Español", "English"],
                target,
                120,
            );
            let _: () = msg_send![language, selectItemAtIndex:crate::i18n::preference(Retained::as_ptr(&self.defaults) as Obj) as isize];
            let _: () =
                msg_send![language, setAccessibilityLabel:&*NSString::from_str(tr("Idioma"))];
            wrapping_label(
                root,
                rect(53., 454., width - 72., 38.),
                tr("Vuelve a abrir AMSpace para aplicar el idioma."),
                12.,
            );
            divider(root, 54., 448., width - 74.);
            badge(root, 18., 403., "power", 4);
            label(
                root,
                rect(53., 401., width - 132., 24.),
                tr("Abrir al iniciar sesión"),
                14.,
                0.3,
                false,
            );
            self.login = toggle(
                root,
                width - 58.,
                402.,
                tr("Abrir al iniciar sesión"),
                target,
                5,
                false,
            );

            card(root, rect(0., 198., width, 168.));
            badge(root, 18., 322., "arrow.triangle.2.circlepath", 2);
            label(
                root,
                rect(53., 320., width - 236., 24.),
                tr("Actualizaciones"),
                14.,
                0.3,
                false,
            );
            let check = button(
                root,
                rect(width - 186., 316., 170., 30.),
                tr("Buscar ahora"),
                target,
                8,
            );
            let available = self.updater.is_some();
            let _: () = msg_send![check, setEnabled:available];
            divider(root, 54., 304., width - 74.);
            label(
                root,
                rect(53., 267., width - 125., 22.),
                tr("Buscar automáticamente"),
                13.,
                0.,
                false,
            );
            self.updates_switch = toggle(
                root,
                width - 58.,
                267.,
                tr("Buscar actualizaciones automáticamente"),
                target,
                9,
                self.updater.as_ref().is_some_and(Updater::automatic_checks),
            );
            let _: () = msg_send![self.updates_switch, setEnabled:available];
            divider(root, 54., 251., width - 74.);
            label(
                root,
                rect(53., 212., width - 244., 22.),
                &crate::tr_format!("Versión {}", "Version {}", env!("CARGO_PKG_VERSION")),
                13.,
                0.,
                false,
            );
            button(
                root,
                rect(width - 186., 209., 170., 30.),
                tr("Historial de versiones"),
                target,
                32,
            );

            card(root, rect(0., 8., width, 174.));
            badge(root, 18., 138., "questionmark.circle", 5);
            label(
                root,
                rect(53., 136., width - 246., 24.),
                tr("Soporte"),
                14.,
                0.3,
                false,
            );
            button(
                root,
                rect(width - 186., 132., 170., 30.),
                tr("Instalación y ayuda…"),
                target,
                113,
            );
            divider(root, 54., 120., width - 74.);
            label(
                root,
                rect(53., 80., width - 248., 22.),
                tr("Datos técnicos"),
                13.,
                0.,
                false,
            );
            button(
                root,
                rect(width - 186., 76., 170., 30.),
                tr("Copiar diagnóstico"),
                target,
                99,
            );
            divider(root, 54., 64., width - 74.);
            label(
                root,
                rect(53., 24., width - 248., 22.),
                tr("Ideas y errores"),
                13.,
                0.,
                false,
            );
            button(
                root,
                rect(width - 186., 20., 170., 30.),
                tr("Enviar feedback…"),
                target,
                116,
            );
        }
    }

    pub(super) unsafe fn build_border_sample(&mut self, root: Obj, width: f64) {
        unsafe {
            // Fixed shapes, independent of the frontmost app and AX permission.
            let palette: Obj = msg_send![class!(NSColor), systemIndigoColor];
            let wash: Obj = msg_send![palette, colorWithAlphaComponent:0.11f64];
            let paper: Obj = msg_send![class!(NSColor), controlBackgroundColor];
            let line: Obj = msg_send![class!(NSColor), separatorColor];
            let ink: Obj = msg_send![class!(NSColor), tertiaryLabelColor];
            surface(root, rect(0., 742., width, 172.), wash, 13.);
            for (front, x, y) in [
                (false, width / 2. - 142., 800.),
                (true, width / 2. - 54., 762.),
            ] {
                let w = if front { 196. } else { 162. };
                let panel = surface(root, rect(x, y, w, 94.), paper, 10.);
                let _: () = msg_send![panel, setBorderColor:line];
                let _: () = msg_send![panel, setBorderWidth:1f64];
                if front {
                    self.border_sample = panel;
                }
                divider(root, x + 7., y + 67., w - 14.);
                for i in 0..3 {
                    surface(
                        root,
                        rect(x + 13. + i as f64 * 10., y + 78., 5., 5.),
                        ink,
                        2.5,
                    );
                }
                surface(root, rect(x + 13., y + 13., 46., 42.), wash, 4.);
                for (i, ratio) in [0.74, 1., 0.6].into_iter().enumerate() {
                    surface(
                        root,
                        rect(x + 71., y + 47. - i as f64 * 13., (w - 86.) * ratio, 5.),
                        line,
                        2.5,
                    );
                }
            }
            self.update_border_sample();
        }
    }

    pub(super) unsafe fn update_border_sample(&self) {
        if self.border_sample.is_null() {
            return;
        }
        unsafe {
            let [r, g, b] = self.rgb;
            let _: () = msg_send![self.border_sample, setBorderColor:color(r, g, b, 1.)];
            let _: () = msg_send![self.border_sample, setBorderWidth:self.width];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_fit_smaller_and_offset_displays() {
        for visible in [
            rect(-800., 40., 800., 1200.),
            rect(0., -640., 1280., 640.),
            rect(0., 0., 1900., 1400.),
        ] {
            let size = settings_window_size(visible.size);
            for (x, y) in [(0., 0.), (-950., 117.), (312., -731.), (1225., 744.)] {
                let origin = settings_origin(visible, rect(x, y, size.width, size.height));
                assert!(origin.x >= visible.origin.x && origin.y >= visible.origin.y);
                assert!(origin.x + size.width <= visible.origin.x + visible.size.width);
                assert!(origin.y + size.height <= visible.origin.y + visible.size.height);
            }
        }
    }
}
