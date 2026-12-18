use crate::native::*;
use objc2::{
    class,
    declare::ClassBuilder,
    msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, Bool, Sel},
    sel,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::sync::LazyLock;

pub struct Guide {
    window: Retained<AnyObject>,
    status: Obj,
    tips: Obj,
    tabs: Obj,
}

impl Guide {
    pub(crate) fn window(&self) -> &Retained<AnyObject> {
        &self.window
    }

    pub fn new(target: Obj, tips_enabled: bool) -> Self {
        unsafe {
            let window = crate::ui::window(rect(0., 0., 680., 570.), 1 | 2);
            let _: () = msg_send![&window, setTitle:&*NSString::from_str(crate::i18n::tr("AMSpace · Instalación y ayuda"))];
            let _: () = msg_send![&window, center];
            let root: Obj = msg_send![&window, contentView];
            let tabs = alloc_view(class!(NSTabView), rect(16., 78., 648., 476.));
            let _: () = msg_send![root, addSubview:&*tabs];
            let mut status = std::ptr::null_mut();
            for (index, title) in [
                crate::i18n::tr("Instalación y permisos"),
                crate::i18n::tr("Pestañas y gestos"),
                crate::i18n::tr("Privacidad y seguridad"),
            ]
            .iter()
            .enumerate()
            {
                let item: Retained<AnyObject> = msg_send![class!(NSTabViewItem), new];
                let _: () = msg_send![&item, setLabel:&*NSString::from_str(title)];
                let page = alloc_view(class!(NSView), rect(0., 0., 620., 430.));
                let page_ptr = Retained::as_ptr(&page) as Obj;
                let sections: [(&str, &str); 3] = match index {
                    0 => [
                        (
                            crate::i18n::tr("1. Copia AMSpace a Aplicaciones"),
                            crate::i18n::tr(
                                "En el DMG, arrastra AMSpace a Aplicaciones. Expulsa el disco y abre la copia instalada. Haz clic derecho en el indicador de la barra de menús y elige Ajustes.",
                            ),
                        ),
                        (
                            crate::i18n::tr("2. Si macOS bloquea la primera apertura"),
                            crate::i18n::tr(
                                "La distribución actual tiene firma ad hoc, sin Developer ID ni notarización. Solo si confías en la descarga oficial: Ajustes del Sistema → Privacidad y seguridad → Abrir igualmente. No ignores una advertencia de malware ni desactives Gatekeeper.",
                            ),
                        ),
                        (
                            crate::i18n::tr("3. Autoriza Accesibilidad"),
                            crate::i18n::tr(
                                "Ajustes del Sistema → Privacidad y seguridad → Accesibilidad. Activa AMSpace; si no aparece, usa + y elige Aplicaciones/AMSpace.app. Vuelve aquí y revisa el permiso. Después activa las funciones que quieras en Ajustes.",
                            ),
                        ),
                    ],
                    1 => [
                        (
                            crate::i18n::tr("Agrupar, seleccionar y cerrar"),
                            crate::i18n::tr(
                                "Con Mosaico y agrupación activos, arrastra una ventana sobre la zona superior de otra. Pulsa una pestaña para seleccionarla; × solicita el cierre normal de la ventana. Los avisos de guardar siguen perteneciendo a cada aplicación.",
                            ),
                        ),
                        (
                            crate::i18n::tr("Separar y reorganizar"),
                            crate::i18n::tr(
                                "Arrastra el asa o el título para reordenar o separar una pestaña; ⌥ coloca sin apilar. Al redimensionar, la guía dibuja el reparto. «Ajustar vecinas durante el arrastre» también mueve las ventanas reales; si está desactivado, se ajustan al soltar.",
                            ),
                        ),
                        (
                            crate::i18n::tr("Atajos y pausa a mano"),
                            crate::i18n::tr(
                                "En Ajustes → Atajos puedes activar y configurar pestaña anterior, siguiente y separar la activa. Están desactivados inicialmente para no reservar teclas. Pausar Mosaico detiene sus colocaciones sin deshacer la distribución; reanúdalo en la barra lateral de Ajustes.",
                            ),
                        ),
                    ],
                    _ => [
                        (
                            crate::i18n::tr("Qué permite Accesibilidad"),
                            crate::i18n::tr(
                                "Es un permiso sensible: permite consultar y manipular ventanas de otras apps, incluidos títulos, posición y tamaño. Concédelo solo si confías en AMSpace. Puedes revocarlo en cualquier momento desde Ajustes del Sistema.",
                            ),
                        ),
                        (
                            crate::i18n::tr("Qué permanece en tu Mac"),
                            crate::i18n::tr(
                                "Solo la transición opcional de ventanas usa Grabación de pantalla. La imagen se descarta al terminar. No hay telemetría. En Mosaico, el aprendizaje opcional guarda patrones de apps en preferencias locales. Puedes consultarlos y borrarlos. Las comprobaciones de actualización de Sparkle consultan el catálogo y descargan paquetes publicados en GitHub; puedes desactivar la búsqueda automática en Ajustes → General.",
                            ),
                        ),
                        (
                            crate::i18n::tr("Qué garantiza la distribución actual"),
                            crate::i18n::tr(
                                "La firma Ed25519 del catálogo de actualizaciones no equivale a una firma Developer ID ni a la notarización de Apple. Una actualización ad hoc puede requerir conceder Accesibilidad de nuevo. El código fuente y las licencias están disponibles para revisión.",
                            ),
                        ),
                    ],
                };
                for (row, (heading, body)) in sections.iter().enumerate() {
                    let y = 396. - row as f64 * 119.;
                    label(page_ptr, rect(18., y, 584., 24.), heading, 15., 0.3, false);
                    wrapping_label(page_ptr, rect(18., y - 80., 584., 73.), body, 12.);
                }
                if index == 0 {
                    status = label(page_ptr, rect(18., 47., 584., 21.), "", 12., 0.3, false);
                    crate::ui::button(
                        page_ptr,
                        rect(14., 8., 188., 30.),
                        crate::i18n::tr("Abrir Accesibilidad…"),
                        target,
                        6,
                    );
                    crate::ui::button(
                        page_ptr,
                        rect(214., 8., 158., 30.),
                        crate::i18n::tr("Revisar permiso"),
                        target,
                        115,
                    );
                    crate::ui::button(
                        page_ptr,
                        rect(384., 8., 222., 30.),
                        crate::i18n::tr("Privacidad y seguridad…"),
                        target,
                        114,
                    );
                } else if index == 2 {
                    crate::ui::button(
                        page_ptr,
                        rect(14., 12., 220., 30.),
                        crate::i18n::tr("Privacidad y seguridad…"),
                        target,
                        114,
                    );
                }
                let _: () = msg_send![&item, setView:&*page];
                let _: () = msg_send![&tabs, addTabViewItem:&*item];
            }
            let tips = crate::ui::button(
                root,
                rect(26., 24., 440., 30.),
                crate::i18n::tr("Mostrar ayudas en los primeros usos"),
                target,
                111,
            );
            let _: () = msg_send![tips, setButtonType:3usize];
            let _: () = msg_send![tips, setState:isize::from(tips_enabled)];
            crate::ui::button(
                root,
                rect(530., 23., 124., 32.),
                crate::i18n::tr("Entendido"),
                target,
                112,
            );
            Self {
                window,
                status,
                tips,
                tabs: Retained::as_ptr(&tabs) as Obj,
            }
        }
    }

    pub fn show(&self, trusted: bool, tips_enabled: bool, page: usize) {
        self.refresh(trusted);
        unsafe {
            let _: () = msg_send![self.tips, setState:isize::from(tips_enabled)];
            let _: () = msg_send![self.tabs, selectTabViewItemAtIndex:page as isize];
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps:true];
            let _: () = msg_send![&self.window, makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
        }
    }

    pub fn refresh(&self, trusted: bool) {
        unsafe {
            text(
                self.status,
                if trusted {
                    crate::i18n::tr(
                        "Accesibilidad concedida. Puedes activar Borde, Foco y Mosaico.",
                    )
                } else {
                    crate::i18n::tr(
                        "Accesibilidad pendiente. Concede el permiso a la copia instalada.",
                    )
                },
            );
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _: () = msg_send![&self.window, orderOut:std::ptr::null::<AnyObject>()];
        }
    }
}

pub struct Feedback {
    window: Retained<AnyObject>,
    status: Obj,
}

impl Feedback {
    pub(crate) fn window(&self) -> &Retained<AnyObject> {
        &self.window
    }

    pub fn new(target: Obj) -> Self {
        unsafe {
            let window = crate::ui::window(rect(0., 0., 520., 300.), 1 | 2);
            let _: () = msg_send![&window, setTitle:&*NSString::from_str("AMSpace · Feedback")];
            let _: () = msg_send![&window, center];
            let root: Obj = msg_send![&window, contentView];
            label(
                root,
                rect(18., 250., 484., 28.),
                crate::i18n::tr("Tu experiencia ayuda a mejorar AMSpace"),
                18.,
                0.4,
                false,
            );
            wrapping_label(
                root,
                rect(18., 205., 484., 36.),
                crate::i18n::tr(
                    "Cuéntame un error, una sugerencia o cómo utilizas la app en tu equipo.",
                ),
                13.,
            );
            let address = label(
                root,
                rect(18., 170., 484., 26.),
                "a.martinro@gmail.com",
                15.,
                0.3,
                false,
            );
            let _: () = msg_send![address, setSelectable:true];
            wrapping_label(
                root,
                rect(18., 105., 484., 56.),
                crate::i18n::tr(
                    "Preparar correo abre un borrador en tu aplicación de correo. Tú decides qué incluir y cuándo enviarlo. No se adjuntan diagnósticos ni datos de tus ventanas.",
                ),
                12.,
            );
            crate::ui::button(
                root,
                rect(14., 62., 194., 30.),
                crate::i18n::tr("Preparar correo"),
                target,
                117,
            );
            crate::ui::button(
                root,
                rect(218., 62., 174., 30.),
                crate::i18n::tr("Copiar dirección"),
                target,
                118,
            );
            let status = wrapping_label(
                root,
                rect(18., 12., 484., 42.),
                crate::i18n::tr(
                    "Si no tienes un cliente de correo configurado, utiliza esta dirección desde tu webmail.",
                ),
                12.,
            );
            Self { window, status }
        }
    }

    pub fn show(&self) {
        unsafe {
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps:true];
            let _: () = msg_send![&self.window, makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
        }
    }

    fn email_url() -> Option<Retained<AnyObject>> {
        unsafe {
            let components: Retained<AnyObject> = msg_send![class!(NSURLComponents), new];
            let _: () = msg_send![&components, setScheme:&*NSString::from_str("mailto")];
            let _: () =
                msg_send![&components, setPath:&*NSString::from_str("a.martinro@gmail.com")];
            let subject: Retained<AnyObject> = msg_send![class!(NSURLQueryItem), queryItemWithName:&*NSString::from_str("subject"), value:&*NSString::from_str(concat!("AMSpace ", env!("CARGO_PKG_VERSION"), " · Feedback"))];
            let body: Retained<AnyObject> = msg_send![class!(NSURLQueryItem), queryItemWithName:&*NSString::from_str("body"), value:&*NSString::from_str(crate::i18n::tr("Hola Alberto:\r\n\r\nMi comentario o sugerencia:\r\n\r\nSi se trata de un error:\r\n- Pasos para reproducirlo:\r\n- Qué esperaba y qué ocurrió:\r\n- Versión de macOS y configuración de pantallas (opcional):\r\n\r\nRevisaré cualquier diagnóstico antes de adjuntarlo; no incluiré datos privados.\r\n"))];
            let items = [Retained::as_ptr(&subject), Retained::as_ptr(&body)];
            let query: Obj =
                msg_send![class!(NSArray), arrayWithObjects:items.as_ptr(), count:items.len()];
            let _: () = msg_send![&components, setQueryItems:query];
            msg_send![&components, URL]
        }
    }

    pub fn prepare_email(&self) {
        unsafe {
            let opened = Self::email_url().is_some_and(|url| {
                let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
                msg_send![workspace, openURL:&*url]
            });
            text(
                self.status,
                if opened {
                    crate::i18n::tr(
                        "Se ha solicitado abrir el borrador, no enviar el mensaje. Si tu cliente no está configurado, escribe a la dirección desde tu webmail.",
                    )
                } else {
                    crate::i18n::tr(
                        "No se pudo abrir el correo. Copia la dirección y escribe desde tu cliente o webmail.",
                    )
                },
            );
        }
    }

    pub fn copy_address(&self) {
        unsafe {
            let pasteboard: Obj = msg_send![class!(NSPasteboard), generalPasteboard];
            let _: isize = msg_send![pasteboard, clearContents];
            let copied: bool = msg_send![pasteboard, setString:&*NSString::from_str("a.martinro@gmail.com"), forType:&*NSString::from_str("public.utf8-plain-text")];
            text(
                self.status,
                if copied {
                    crate::i18n::tr("Dirección copiada. No se ha enviado ningún mensaje.")
                } else {
                    crate::i18n::tr(
                        "No se pudo copiar. Selecciona la dirección de arriba y cópiala manualmente.",
                    )
                },
            );
        }
    }
}

/// Status is conveyed by text and symbol; tint is supplementary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// A finished operation.
    Success,
    /// An operation still in flight.
    Work,
    /// A neutral state change or proven tip.
    Info,
    /// A rejected or failed action.
    Error,
}

impl NoticeKind {
    pub(crate) fn symbol(self) -> &'static str {
        match self {
            Self::Success => "checkmark.circle.fill",
            Self::Work => "arrow.triangle.2.circlepath",
            Self::Info => "info.circle",
            Self::Error => "exclamationmark.triangle.fill",
        }
    }
    fn title(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::Success => "Completado",
            Self::Work => "En curso",
            Self::Info => "Información",
            Self::Error => "No se pudo completar",
        })
    }

    unsafe fn tint(self) -> Obj {
        unsafe {
            match self {
                Self::Success => msg_send![class!(NSColor), systemGreenColor],
                Self::Work => msg_send![class!(NSColor), controlAccentColor],
                Self::Info => msg_send![class!(NSColor), secondaryLabelColor],
                Self::Error => msg_send![class!(NSColor), systemRedColor],
            }
        }
    }
}

const NOTICE_WIDTH: f64 = 420.;
const NOTICE_PADDING: f64 = 16.;
const NOTICE_ICON_SIZE: f64 = 22.;
const NOTICE_TEXT_X: f64 = NOTICE_PADDING + NOTICE_ICON_SIZE + 12.;
const NOTICE_TITLE_HEIGHT: f64 = 18.;
const NOTICE_LINE_GAP: f64 = 3.;
const NOTICE_CLOSE_SIZE: f64 = 26.;
const NOTICE_DRAG_THRESHOLD: f64 = 48.;
const NOTICE_DRAG_LIMIT: f64 = 88.;

fn close_frame(size: NSSize) -> NSRect {
    rect(
        size.width - NOTICE_PADDING - NOTICE_CLOSE_SIZE,
        size.height - NOTICE_PADDING - NOTICE_CLOSE_SIZE + 2.,
        NOTICE_CLOSE_SIZE,
        NOTICE_CLOSE_SIZE,
    )
}

fn notice_panel_class() -> &'static AnyClass {
    static CLASS: LazyLock<&'static AnyClass> = LazyLock::new(|| unsafe {
        let mut builder = ClassBuilder::new(c"AMSpaceNoticePanel", class!(NSPanel)).unwrap();
        builder.add_ivar::<NSPoint>(c"pressAt");
        builder.add_ivar::<NSPoint>(c"noticeOrigin");
        builder.add_ivar::<u8>(c"pressState");
        builder.add_method(
            sel!(canBecomeKeyWindow),
            cannot_focus as extern "C-unwind" fn(Obj, Sel) -> Bool,
        );
        builder.add_method(
            sel!(canBecomeMainWindow),
            cannot_focus as extern "C-unwind" fn(Obj, Sel) -> Bool,
        );
        builder.add_method(
            sel!(sendEvent:),
            notice_event as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.add_method(
            sel!(dismissNotice:),
            close_notice as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.register()
    });
    *CLASS
}

fn notice_button_class() -> &'static AnyClass {
    static CLASS: LazyLock<&'static AnyClass> = LazyLock::new(|| unsafe {
        let mut builder = ClassBuilder::new(c"AMSpaceNoticeClose", class!(NSButton)).unwrap();
        builder.add_method(
            sel!(acceptsFirstMouse:),
            accepts_first_mouse as extern "C-unwind" fn(Obj, Sel, Obj) -> Bool,
        );
        builder.register()
    });
    *CLASS
}

extern "C-unwind" fn cannot_focus(_: Obj, _: Sel) -> Bool {
    Bool::NO
}

extern "C-unwind" fn accepts_first_mouse(_: Obj, _: Sel, _: Obj) -> Bool {
    Bool::YES
}

unsafe fn notice_ivar<T: objc2::Encode>(panel: Obj, name: &std::ffi::CStr) -> *mut T {
    unsafe {
        (*panel)
            .class()
            .instance_variable(name)
            .unwrap()
            .load_ptr(&*panel)
    }
}

unsafe fn reset_notice_press(panel: Obj) {
    unsafe {
        let state = notice_ivar::<u8>(panel, c"pressState");
        if state.replace(0) != 0 {
            let origin = notice_ivar::<NSPoint>(panel, c"noticeOrigin").read();
            let _: () = msg_send![panel, setFrameOrigin:origin];
            let _: () = msg_send![panel, setAlphaValue:1.0f64];
        }
    }
}

extern "C-unwind" fn close_notice(panel: Obj, _: Sel, _: Obj) {
    unsafe {
        let _: () = msg_send![panel, orderOut:std::ptr::null::<AnyObject>()];
        reset_notice_press(panel);
    }
}

extern "C-unwind" fn notice_event(panel: Obj, _: Sel, event: Obj) {
    unsafe {
        let kind: usize = msg_send![event, type];
        let state = notice_ivar::<u8>(panel, c"pressState");
        let pressed = state.read();
        if kind == 1 || (matches!(kind, 2 | 6) && pressed != 0) {
            let frame: NSRect = msg_send![panel, frame];
            let local: NSPoint = msg_send![event, locationInWindow];
            // Convert against the current position, not the pre-drag window:
            // the panel itself follows the pointer in screen coordinates.
            let screen: NSPoint = msg_send![panel, convertPointToScreen:local];
            if kind == 1 {
                reset_notice_press(panel);
                let button = close_frame(frame.size);
                let at_close = (button.origin.x..button.origin.x + button.size.width)
                    .contains(&local.x)
                    && (button.origin.y..button.origin.y + button.size.height).contains(&local.y);
                if !at_close {
                    notice_ivar::<NSPoint>(panel, c"pressAt").write(screen);
                    notice_ivar::<NSPoint>(panel, c"noticeOrigin").write(frame.origin);
                    state.write(1);
                    return;
                }
            } else {
                let start = notice_ivar::<NSPoint>(panel, c"pressAt").read();
                let dy = screen.y - start.y;
                let dx = screen.x - start.x;
                let upward = dy > dx.abs() * 0.65;
                if kind == 2 {
                    if upward && dy >= NOTICE_DRAG_THRESHOLD {
                        close_notice(panel, sel!(dismissNotice:), std::ptr::null_mut());
                    } else {
                        reset_notice_press(panel);
                    }
                } else {
                    let base = notice_ivar::<NSPoint>(panel, c"noticeOrigin").read();
                    let distance = if upward && dy >= 4. {
                        dy.min(NOTICE_DRAG_LIMIT)
                    } else {
                        0.
                    };
                    let next = NSPoint::new(base.x, base.y + distance);
                    if next != frame.origin {
                        let _: () = msg_send![panel, setFrameOrigin:next];
                        let alpha = 1. - 0.6 * distance / NOTICE_DRAG_LIMIT;
                        let _: () = msg_send![panel, setAlphaValue:alpha];
                    }
                }
                return;
            }
        }
        let _: () = msg_send![super(panel, class!(NSPanel)), sendEvent:event];
    }
}

unsafe fn notice_screen() -> Obj {
    unsafe {
        let pointer: NSPoint = msg_send![class!(NSEvent), mouseLocation];
        let screens: Obj = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![screens, count];
        for index in 0..count {
            let screen: Obj = msg_send![screens, objectAtIndex:index];
            let frame: NSRect = msg_send![screen, frame];
            if pointer.x >= frame.origin.x
                && pointer.x < frame.origin.x + frame.size.width
                && pointer.y >= frame.origin.y
                && pointer.y < frame.origin.y + frame.size.height
            {
                return screen;
            }
        }
        msg_send![class!(NSScreen), mainScreen]
    }
}

unsafe fn announce_notice(message: &str, kind: NoticeKind) {
    unsafe extern "C" {
        static NSAccessibilityAnnouncementRequestedNotification: Obj;
        static NSAccessibilityAnnouncementKey: Obj;
        static NSAccessibilityPriorityKey: Obj;
        fn NSAccessibilityPostNotificationWithUserInfo(element: Obj, name: Obj, info: Obj);
    }
    unsafe {
        let info: Obj = msg_send![class!(NSMutableDictionary),dictionaryWithCapacity:2usize];
        let priority: Obj = msg_send![class!(NSNumber),numberWithInteger:if kind == NoticeKind::Error {90isize} else {10isize}];
        let text = NSString::from_str(&format!("{}: {message}", kind.title()));
        let _: () = msg_send![info,setObject:&*text,forKey:NSAccessibilityAnnouncementKey];
        let _: () = msg_send![info,setObject:priority,forKey:NSAccessibilityPriorityKey];
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        NSAccessibilityPostNotificationWithUserInfo(
            app,
            NSAccessibilityAnnouncementRequestedNotification,
            info,
        );
    }
}

/// A reusable AppKit popover with its own pointer gestures. Never becomes key.
pub struct Notice {
    window: Retained<AnyObject>,
    icon: Obj,
    title: Obj,
    label: Obj,
    close: Obj,
    kind: Option<NoticeKind>,
}

impl Notice {
    pub(crate) fn window(&self) -> &Retained<AnyObject> {
        &self.window
    }

    pub fn new() -> Self {
        unsafe {
            let window: Allocated<AnyObject> = msg_send![notice_panel_class(), alloc];
            let window: Retained<AnyObject> = msg_send![window, initWithContentRect:rect(0., 0., NOTICE_WIDTH, 74.), styleMask:128usize, backing:2usize, defer:false];
            let _: () = msg_send![&window, setReleasedWhenClosed:false];
            let clear: Obj = msg_send![class!(NSColor), clearColor];
            let _: () = msg_send![&window, setBackgroundColor:clear];
            let _: () = msg_send![&window, setOpaque:false];
            let _: () = msg_send![&window, setHasShadow:true];
            let _: () = msg_send![&window, setIgnoresMouseEvents:false];
            let _: () = msg_send![&window, setLevel:3isize];
            let _: () = msg_send![&window, setHidesOnDeactivate:false];
            let _: () = msg_send![&window, setCollectionBehavior:1usize | 64 | 256];
            let root = alloc_view(class!(NSVisualEffectView), rect(0., 0., NOTICE_WIDTH, 74.));
            let _: () = msg_send![&root, setMaterial:6isize]; // Popover.
            let _: () = msg_send![&root, setBlendingMode:0isize]; // Behind window.
            let _: () = msg_send![&root, setState:1isize]; // Active, without taking focus.
            let _: () = msg_send![&root, setWantsLayer:true];
            let layer: Obj = msg_send![&root, layer];
            let _: () = msg_send![layer, setCornerRadius:14f64];
            let _: () = msg_send![layer, setCornerCurve:&*NSString::from_str("continuous")];
            let _: () = msg_send![layer, setMasksToBounds:true];
            let _: () = msg_send![&window, setContentView:&*root];
            let root = Retained::as_ptr(&root) as Obj;
            let icon = alloc_view(class!(NSImageView), NSRect::ZERO);
            let _: () = msg_send![&icon, setAccessibilityElement:false];
            let _: () = msg_send![&icon, setImageScaling:0usize];
            let _: () = msg_send![root, addSubview:&*icon];
            let title = label(root, NSRect::ZERO, "", 13., 0.3, false);
            let label = wrapping_label(root, NSRect::ZERO, "", 13.);
            let _: () = msg_send![label, setSelectable:false];
            let ink: Obj = msg_send![class!(NSColor), labelColor];
            let _: () = msg_send![label, setTextColor:ink];
            let close = alloc_view(notice_button_class(), NSRect::ZERO);
            let name = NSString::from_str(crate::i18n::tr("Cerrar aviso"));
            let image: Retained<AnyObject> = msg_send![class!(NSImage), imageWithSystemSymbolName:objc2_foundation::ns_string!("xmark"), accessibilityDescription:&*name];
            let config: Retained<AnyObject> = msg_send![class!(NSImageSymbolConfiguration), configurationWithPointSize:10f64, weight:0.3f64];
            let image: Retained<AnyObject> =
                msg_send![&image, imageWithSymbolConfiguration:&*config];
            let tint: Obj = msg_send![class!(NSColor), secondaryLabelColor];
            let _: () = msg_send![&close, setBezelStyle:7isize]; // Circular.
            let _: () = msg_send![&close, setShowsBorderOnlyWhileMouseInside:true];
            let _: () = msg_send![&close, setRefusesFirstResponder:true];
            let _: () = msg_send![&close, setImage:&*image];
            let _: () = msg_send![&close, setImagePosition:1usize];
            let _: () = msg_send![&close, setContentTintColor:tint];
            let _: () = msg_send![&close, setAccessibilityLabel:&*name];
            let _: () = msg_send![&close, setToolTip:&*name];
            let _: () = msg_send![&close, setTarget:&*window];
            let _: () = msg_send![&close, setAction:sel!(dismissNotice:)];
            let _: () = msg_send![root, addSubview:&*close];
            Self {
                window,
                icon: Retained::as_ptr(&icon) as Obj,
                title,
                label,
                close: Retained::as_ptr(&close) as Obj,
                kind: None,
            }
        }
    }

    pub fn show(&mut self, message: &str, kind: NoticeKind) {
        unsafe {
            reset_notice_press(Retained::as_ptr(&self.window) as Obj);
            let screen = notice_screen();
            if screen.is_null() {
                self.hide();
                return;
            }
            let visible: NSRect = msg_send![screen, visibleFrame];
            let width = NOTICE_WIDTH.min(visible.size.width - 2. * NOTICE_PADDING);
            let text_width = width - NOTICE_TEXT_X - NOTICE_PADDING;
            let height_limit = visible.size.height - 2. * NOTICE_PADDING;
            let chrome_height = 2. * NOTICE_PADDING + NOTICE_TITLE_HEIGHT + NOTICE_LINE_GAP;
            if text_width < 64. || height_limit < chrome_height + 18. {
                self.hide();
                return;
            }
            let first = self.kind.is_none();
            let previous: NSRect = msg_send![&self.window, frame];
            let kind_changed = self.kind != Some(kind);
            if kind_changed {
                self.kind = Some(kind);
                text(self.title, kind.title());
                let symbol = NSString::from_str(kind.symbol());
                let image: Option<Retained<AnyObject>> = msg_send![
                    class!(NSImage),
                    imageWithSystemSymbolName:&*symbol,
                    accessibilityDescription:std::ptr::null::<NSString>()
                ];
                let _: () = msg_send![self.icon, setImage:image.as_deref()];
                let _: () = msg_send![self.icon, setContentTintColor:kind.tint()];
            }
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let reads: bool = msg_send![workspace, isVoiceOverEnabled];
            if reads {
                let previous_text: Retained<NSString> = msg_send![self.label, stringValue];
                let visible: bool = msg_send![&self.window, isVisible];
                if !visible || kind_changed || previous_text.to_string() != message {
                    announce_notice(message, kind);
                }
            }
            text(self.label, message);
            if first || width != previous.size.width {
                let _: () = msg_send![self.label, setPreferredMaxLayoutWidth:text_width];
            }
            let intrinsic: NSSize = msg_send![self.label, intrinsicContentSize];
            let body = intrinsic
                .height
                .ceil()
                .clamp(18., (height_limit - chrome_height).min(130.));
            let height = body + chrome_height;
            let x = visible.origin.x + ((visible.size.width - width) / 2.).floor();
            let y = visible.origin.y + visible.size.height - height - NOTICE_PADDING;
            let frame = rect(x, y, width, height);
            if frame != previous {
                let _: () = msg_send![&self.window, setFrame:frame, display:false];
            }
            if first || frame.size != previous.size {
                let _: () = msg_send![self.label, setFrame:rect(NOTICE_TEXT_X, NOTICE_PADDING, text_width, body)];
                let _: () = msg_send![self.title, setFrame:rect(NOTICE_TEXT_X, NOTICE_PADDING + body + NOTICE_LINE_GAP, text_width - NOTICE_CLOSE_SIZE - 6., NOTICE_TITLE_HEIGHT)];
                let _: () = msg_send![self.icon, setFrame:rect(NOTICE_PADDING, height - NOTICE_PADDING - NOTICE_ICON_SIZE, NOTICE_ICON_SIZE, NOTICE_ICON_SIZE)];
                let _: () = msg_send![self.close, setFrame:close_frame(frame.size)];
                let _: () = msg_send![&self.window, invalidateShadow];
            }
            let _: () = msg_send![&self.window, orderFrontRegardless];
        }
    }

    pub fn hide(&self) {
        close_notice(
            Retained::as_ptr(&self.window) as Obj,
            sel!(dismissNotice:),
            std::ptr::null_mut(),
        );
    }

    pub(crate) fn close_button(&self) -> Obj {
        self.close
    }

    /// Observed facets for the native inspection mode.
    pub(crate) fn observed(&self) -> NoticeState {
        unsafe {
            let style: isize = msg_send![&self.window, styleMask];
            let ignores_mouse: bool = msg_send![&self.window, ignoresMouseEvents];
            let image: Obj = msg_send![self.icon, image];
            let has_image = !image.is_null();
            let body: *mut NSString = msg_send![self.label, stringValue];
            let message = body
                .as_ref()
                .map(|value| value.to_string())
                .unwrap_or_default();
            let title: *mut NSString = msg_send![self.title, stringValue];
            let title = title.as_ref().map(ToString::to_string).unwrap_or_default();
            let key: bool = msg_send![&self.window, isKeyWindow];
            let visible: bool = msg_send![&self.window, isVisible];
            NoticeState {
                style,
                ignores_mouse,
                has_image,
                message,
                title,
                key,
                visible,
            }
        }
    }
}

/// Everything the inspection mode can verify without executing anything.
pub(crate) struct NoticeState {
    pub(crate) style: isize,
    pub(crate) ignores_mouse: bool,
    pub(crate) has_image: bool,
    pub(crate) message: String,
    pub(crate) title: String,
    pub(crate) key: bool,
    pub(crate) visible: bool,
}
