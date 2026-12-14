//! Settings are the only surface that displays stored identifiers.
use super::*;
use crate::{i18n::tr, smart_layout as smart};

pub(super) const HEIGHT: f64 = 264.;
pub(super) fn build(root: Obj, target: Obj, d: Obj, w: f64, y: f64) {
    unsafe {
        card(root, rect(0., y, w, HEIGHT - 14.));
        label(
            root,
            rect(18., y + 210., w - 260., 24.),
            tr("Organización inteligente"),
            14.,
            0.3,
            false,
        );
        let mode = popup(
            root,
            rect(w - 224., y + 207., 206., 28.),
            &[
                tr("Desactivada"),
                tr("Solo geometría"),
                tr("Aprendizaje local"),
            ],
            target,
            180,
        );
        let _: () = msg_send![mode,selectItemAtIndex:smart::mode(d)];
        let _: () = msg_send![mode,setAccessibilityLabel:&*NSString::from_str(tr("Organización inteligente"))];
        wrapping_label(
            root,
            rect(18., y + 153., w - 36., 48.),
            tr(
                "★ indica una sugerencia en Plantillas o Apilar con… Tú decides si aplicarla. Solo geometría compara tamaños sin guardar hábitos.",
            ),
            12.,
        );
        wrapping_label(
            root,
            rect(18., y + 85., w - 36., 68.),
            tr(
                "Aprendizaje local guarda hasta 64 patrones de apps (ID), orientación y recuentos de plantillas y apilados. Sin títulos, capturas ni envíos. Preferencias sin cifrado propio, sujetas a copias de seguridad. Desactivar conserva los datos.",
            ),
            12.,
        );
        let half = (w - 44.) / 2.;
        button(
            root,
            rect(18., y + 51., half, 29.),
            tr("Consultar patrones…"),
            target,
            181,
        );
        button(
            root,
            rect(26. + half, y + 51., half, 29.),
            tr("Borrar patrones"),
            target,
            182,
        );
        button(
            root,
            rect(18., y + 14., half, 29.),
            tr("Excluir app y borrar sus patrones…"),
            target,
            183,
        );
        popup(root, rect(26. + half, y + 14., half, 29.), &[], target, 184);
        refresh(root, d);
    }
}
fn refresh(root: Obj, d: Obj) {
    unsafe {
        let list: Obj = msg_send![root,viewWithTag:184isize];
        let _: () = msg_send![list, removeAllItems];
        let ids = smart::exclusions(d);
        let n = ids.len();
        let title = crate::tr_format!("Quitar exclusión ({n})", "Remove exclusion ({n})");
        let _: () = msg_send![list,addItemWithTitle:&*NSString::from_str(&title)];
        for id in ids {
            let _: () = msg_send![list,addItemWithTitle:&*NSString::from_str(&id)];
        }
        let _: () = msg_send![list,selectItemAtIndex:0isize];
        let _: () = msg_send![list,setEnabled:n>0];
    }
}
pub(super) fn inspection(d: Obj) -> Retained<AnyObject> {
    let entries = smart::read(d);
    let mut rows = Vec::new();
    for e in entries {
        let action = match e.layout {
            Some(layout) => format!(
                "{} · {}",
                layout.name(),
                if e.kind == 'H' {
                    tr("Horizontal")
                } else {
                    tr("Vertical")
                }
            ),
            None => tr("Apilar").to_owned(),
        };
        rows.push(format!(
            "{} × {}\n{}",
            e.count,
            action,
            e.apps.join(if e.kind == 'S' { " → " } else { " + " })
        ));
    }
    if rows.is_empty() {
        rows.push(tr("No hay patrones guardados.").into());
    }
    unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () =
            msg_send![&alert,setMessageText:&*NSString::from_str(tr("Patrones de este Mac"))];
        let _: () = msg_send![&alert,setInformativeText:&*NSString::from_str(tr("Del más reciente al más antiguo. Borrar patrones conserva las exclusiones y el modo elegido. No elimina copias de seguridad."))];
        let scroll = alloc_view(class!(NSScrollView), rect(0., 0., 410., 210.));
        let view = alloc_view(class!(NSTextView), rect(0., 0., 390., 210.));
        let _: () = msg_send![&view,setEditable:false];
        let _: () = msg_send![&view,setString:&*NSString::from_str(&rows.join("\n\n"))];
        let _: () = msg_send![&scroll,setHasVerticalScroller:true];
        let _: () = msg_send![&scroll,setDocumentView:&*view];
        let _: () = msg_send![&alert,setAccessoryView:&*scroll];
        alert
    }
}
impl App {
    pub(super) fn smart_change(&mut self, sender: Obj, tag: isize) {
        unsafe {
            let d = Retained::as_ptr(&self.defaults) as Obj;
            let root: Obj = msg_send![sender, superview];
            match tag {
                180 => {
                    let index: isize = msg_send![sender, indexOfSelectedItem];
                    if (0..=2).contains(&index) {
                        crate::tile_manager::save(d, "smart.mode", index);
                    }
                }
                181 => {
                    let alert = inspection(d);
                    let _: isize = msg_send![&alert, runModal];
                }
                182 => {
                    smart::erase(d);
                    self.feedback(tr(
                        "Patrones borrados. Se conservan el modo y las exclusiones.",
                    ));
                }
                183 => {
                    if let Some((id, _)) = self.choose_rule_app() {
                        smart::exclude(d, &id, true);
                        refresh(root, d);
                    }
                }
                184 => {
                    let index: isize = msg_send![sender, indexOfSelectedItem];
                    if index > 0 {
                        let title: *mut NSString = msg_send![sender, titleOfSelectedItem];
                        if let Some(title) = title.as_ref() {
                            smart::exclude(d, &title.to_string(), false);
                        }
                        refresh(root, d);
                    }
                }
                _ => {}
            }
        }
    }
}
