//! Read-only identity for a queued keyboard burst, and title-only AX delivery.
use super::*;

impl Manager {
    pub(crate) fn front_group_anchor(&self) -> Option<(u32, u64, i32, u32)> {
        let (pid, id) = self.front_tab_identity().ok()?;
        let window = self.windows.get(&id)?;
        if window.pid != pid || spaces::window_space(id) != Some(window.space.1) {
            return None;
        }
        let (members, _) = self.desktops.get(&window.space)?.tab_strip(id)?;
        let anchor = *members.iter().min()?;
        let representative = self.windows.get(&anchor)?;
        (members.len() >= 2 && representative.space == window.space).then_some((
            window.space.0,
            window.space.1,
            representative.pid,
            anchor,
        ))
    }

    pub(crate) fn native_titles(&mut self, titles: impl Iterator<Item = (i32, u32)>) {
        let mut stalled = HashSet::new();
        for (pid, id) in titles {
            if !self.events.deferred(pid) && !stalled.contains(&pid) {
                self.native_title(pid, id, &mut stalled);
            }
        }
    }

    fn native_title(&mut self, pid: i32, id: u32, stalled: &mut HashSet<i32>) {
        let Some(window) = self.windows.get(&id).filter(|w| w.pid == pid) else {
            return;
        };
        let Some((strip, index)) = self
            .strips
            .iter_mut()
            .filter(|s| s.space == window.space)
            .find_map(|strip| {
                strip
                    .members
                    .iter()
                    .position(|member| *member == id)
                    .map(|i| (strip, i))
            })
        else {
            return;
        };
        let Some((cached, _)) = strip.signature.get_mut(index) else {
            return;
        };
        // A failed AX read isn't an empty title. Don't discard a valid caption
        // or rebuild the button/recognizer under a currently pressed pointer.
        let Ok(value) = ax::scan_title(window.element.0, Some(id)) else {
            stalled.insert(pid);
            return;
        };
        let Some(mut title) = value.and_then(owned_title) else {
            return;
        };
        if title.is_empty() {
            let Some(name) = app_name(pid) else {
                return;
            };
            title = name;
        }
        if *cached == title {
            return;
        }
        unsafe {
            let root: Obj = msg_send![&*strip.panel, contentView];
            let button: Obj = msg_send![root,viewWithTag:id as isize];
            let close: Obj = msg_send![root,viewWithTag:-(id as isize)-2];
            if button.is_null() || close.is_null() {
                return;
            }
            let container: Obj = msg_send![button, superview];
            let Some(field) = (*container).class().instance_variable(c"captionField") else {
                return;
            };
            let field = *field.load::<Obj>(&*container);
            let name = NSString::from_str(&title);
            let _: () = msg_send![field,setStringValue:&*name];
            let _: () = msg_send![button,setTitle:&*name];
            let _: () = msg_send![button,setToolTip:&*name];
            let close_name = NSString::from_str(&crate::tr_format!(
                "Cerrar ventana: {title}",
                "Close window: {title}"
            ));
            let _: () = msg_send![close,setAccessibilityLabel:&*close_name];
            let _: () = msg_send![close,setToolTip:&*close_name];
        }
        *cached = title;
    }
}
