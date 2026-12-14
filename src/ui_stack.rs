//! Keep the snapshot on the popup's stack, outside the nested AppKit run loop.
use super::*;
use crate::tile_manager::stack_menu::StackMenu;

pub(super) struct StackPopup {
    snapshot: StackMenu,
    items: Vec<Retained<AnyObject>>,
}
pub(crate) fn focused_tile() -> Option<(i32, u32)> {
    let pid = activity::front()?;
    Some((pid, ax::scan_focus(pid).ok()??))
}
fn available(app: &App) -> bool {
    app.tile_active
        && app.tab_menu.is_none()
        && !geometry_barrier_pending()
        && app.tab_block_reason().is_none()
        && crate::tile_manager::pref_or(Retained::as_ptr(&app.defaults) as Obj, "tile.groups", 1)
            != 0
}
pub(super) fn attach(app: &App, menu: &AnyObject) -> Option<StackPopup> {
    if !available(app) {
        return None;
    }
    let (pid, id) = focused_tile()?;
    let snapshot = app.tile_manager.stack_menu(pid, id)?;
    let preferred = crate::smart_layout::frequent(
        Retained::as_ptr(&app.defaults) as Obj,
        pid,
        &snapshot
            .targets
            .iter()
            .map(|(pid, _)| *pid)
            .collect::<Vec<_>>(),
    );
    let items = build(menu, &app.target, &snapshot, preferred);
    Some(StackPopup { snapshot, items })
}
fn build(
    menu: &AnyObject,
    target: &AnyObject,
    snapshot: &StackMenu,
    preferred: Option<usize>,
) -> Vec<Retained<AnyObject>> {
    unsafe {
        let sub: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&sub,setAutoenablesItems:false];
        let parent: Retained<AnyObject> = msg_send![class!(NSMenuItem), new];
        let _: () =
            msg_send![&parent,setTitle:&*NSString::from_str(crate::i18n::tr("Apilar con…"))];
        let _: () = msg_send![&parent,setSubmenu:&*sub];
        let _: () = msg_send![menu,insertItem:&*parent, atIndex:0isize];
        let mut items = Vec::with_capacity(snapshot.targets.len());
        for (i, (_, t)) in snapshot.targets.iter().enumerate() {
            let title = match t.unavailable {
                Some(reason) => format!("{} — {}", t.title, reason),
                None if preferred == Some(i) => crate::tr_format!(
                    "★ {} · Frecuente en este Mac",
                    "★ {} · Frequent on this Mac",
                    t.title
                ),
                None => t.title.clone(),
            };
            let item: Retained<AnyObject> = msg_send![&sub,addItemWithTitle:&*NSString::from_str(&title),action:sel!(stackTile:),keyEquivalent:ns_string!("")];
            let _: () = msg_send![&item,setTarget:target];
            let _: () = msg_send![&item,setEnabled:t.unavailable.is_none()];
            items.push(item);
        }
        items
    }
}
pub(super) extern "C-unwind" fn choose(_: Obj, _: Sel, sender: Obj) {
    unsafe {
        let _: () = msg_send![sender,setState:1isize];
    }
}
impl StackPopup {
    pub(super) fn finish(self) {
        let Some(index) = self.items.iter().position(|item| unsafe {
            let state: isize = msg_send![&**item, state];
            state == 1
        }) else {
            return;
        };
        with_app(|app| {
            if !available(app) {
                return;
            }
            match app
                .tile_manager
                .stack_selected(&self.snapshot, index, focused_tile)
            {
                Ok(()) => {
                    crate::smart_layout::stack(
                        Retained::as_ptr(&app.defaults) as Obj,
                        self.snapshot.source.pid,
                        self.snapshot.targets[index].0,
                    );
                    app.supersede_pointer_focus();
                    app.kick_tiling();
                    app.update_tile_timer();
                }
                Err(reason) => app.show_notice(reason, crate::discovery::NoticeKind::Error),
            }
        });
    }
}

pub(crate) fn check_stack_popup(snapshot: &StackMenu, index: usize) -> Result<(), String> {
    unsafe {
        let target = controller();
        let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let items = build(&menu, &target, snapshot, None);
        let sub: Obj = msg_send![&*items[index], menu];
        let _: () = msg_send![sub,performActionForItemAtIndex:index as isize];
        for (i, item) in items.iter().enumerate() {
            let state: isize = msg_send![&**item, state];
            if (state == 1) != (i == index) {
                return Err("Selección incorrecta en Apilar con…".into());
            }
        }
        Ok(())
    }
}
