//! File-only spring loading. AppKit tracks the drag; nonactivating panels own one cancellable hover deadline.
use super::*;
use objc2::runtime::{AnyProtocol, Bool};
use objc2_foundation::ns_string;

// Native pressure activation, but no second AppKit hover timer on a panel that refuses drops.
const FORCE_CLICK: usize = 1 | (1 << 3);

pub(super) fn define(builder: &mut ClassBuilder) {
    unsafe {
        if let Some(protocol) = AnyProtocol::get(c"NSSpringLoadingDestination") {
            builder.add_protocol(protocol);
        }
        builder.add_ivar::<isize>(c"fileSession");
        builder.add_ivar::<i32>(c"fileOwner");
        builder.add_method(
            sel!(revealHoveredFile:),
            dwell as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.add_method(
            sel!(draggingExited:),
            exited as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.add_method(
            sel!(springLoadingEntered:),
            entered as extern "C-unwind" fn(Obj, Sel, Obj) -> usize,
        );
        builder.add_method(
            sel!(springLoadingUpdated:),
            updated as extern "C-unwind" fn(Obj, Sel, Obj) -> usize,
        );
        builder.add_method(
            sel!(springLoadingExited:),
            exited as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.add_method(
            sel!(draggingEnded:),
            exited as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.add_method(
            sel!(springLoadingActivated:draggingInfo:),
            reveal as extern "C-unwind" fn(Obj, Sel, Bool, Obj),
        );
        builder.add_method(
            sel!(draggingEntered:),
            drag_entered as extern "C-unwind" fn(Obj, Sel, Obj) -> usize,
        );
        builder.add_method(
            sel!(draggingUpdated:),
            no_drop as extern "C-unwind" fn(Obj, Sel, Obj) -> usize,
        );
        builder.add_method(
            sel!(prepareForDragOperation:),
            refuse as extern "C-unwind" fn(Obj, Sel, Obj) -> Bool,
        );
        builder.add_method(
            sel!(performDragOperation:),
            refuse as extern "C-unwind" fn(Obj, Sel, Obj) -> Bool,
        );
    }
}

pub(super) fn register(button: &AnyObject) {
    unsafe {
        let _: () = msg_send![button, setSpringLoaded:true];
        let types: Obj = msg_send![class!(NSArray), arrayWithObject:ns_string!("public.file-url")];
        let _: () = msg_send![button, registerForDraggedTypes:types];
    }
}

fn owner(button: Obj) -> *mut i32 {
    unsafe {
        (*button)
            .class()
            .instance_variable(c"fileOwner")
            .unwrap()
            .load_ptr::<i32>(&*button)
    }
}
fn sequence(button: Obj) -> *mut isize {
    unsafe {
        (*button)
            .class()
            .instance_variable(c"fileSession")
            .unwrap()
            .load_ptr::<isize>(&*button)
    }
}
pub(super) fn cancel(button: Obj) {
    unsafe {
        if owner(button).replace(0) != 0 {
            let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:button, selector:sel!(revealHoveredFile:), object:ptr::null::<AnyObject>()];
        }
    }
}
fn inside(button: Obj, info: Obj) -> bool {
    if info.is_null() {
        return false;
    }
    unsafe {
        let panel: Obj = msg_send![button, window];
        let destination: Obj = msg_send![info, draggingDestinationWindow];
        if panel.is_null() || destination != panel || !msg_send![panel, isVisible] {
            return false;
        }
        let at: NSPoint = msg_send![info, draggingLocation];
        let local: NSPoint = msg_send![button, convertPoint:at, fromView:ptr::null::<AnyObject>()];
        contains(msg_send![button, visibleRect], local)
    }
}
extern "C-unwind" fn entered(button: Obj, _: Sel, info: Obj) -> usize {
    if current(button, info) {
        return FORCE_CLICK;
    }
    cancel(button);
    unsafe {
        if !inside(button, info) || !msg_send![button, isSpringLoaded] {
            return 0;
        }
        let board: Obj = msg_send![info, draggingPasteboard];
        let types: Obj = msg_send![board, types];
        let file: bool = msg_send![types, containsObject:ns_string!("public.file-url")];
        let tag: isize = msg_send![button, tag];
        if !file {
            return 0;
        }
        let Some(pid) = u32::try_from(tag).ok().and_then(ws::owner_pid) else {
            return 0;
        };
        sequence(button).write(msg_send![info, draggingSequenceNumber]);
        owner(button).write(pid);
        let defaults: Obj = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let enabled: Obj =
            msg_send![defaults, objectForKey:ns_string!("com.apple.springing.enabled")];
        if enabled.is_null() || msg_send![enabled, boolValue] {
            let pref: Obj =
                msg_send![defaults, objectForKey:ns_string!("com.apple.springing.delay")];
            let delay: f64 = if pref.is_null() {
                0.5
            } else {
                msg_send![pref, doubleValue]
            };
            let delay = if delay.is_finite() {
                delay.clamp(0.1, 3.)
            } else {
                0.5
            };
            let modes: Obj =
                msg_send![class!(NSArray), arrayWithObject:objc2_foundation::NSRunLoopCommonModes];
            let _: () = msg_send![button, performSelector:sel!(revealHoveredFile:), withObject:ptr::null::<AnyObject>(), afterDelay:delay, inModes:modes];
        }
        FORCE_CLICK
    }
}
fn current(button: Obj, info: Obj) -> bool {
    unsafe {
        owner(button).read() > 0
            && !info.is_null()
            && sequence(button).read() == msg_send![info, draggingSequenceNumber]
    }
}
extern "C-unwind" fn updated(button: Obj, _: Sel, info: Obj) -> usize {
    FORCE_CLICK * usize::from(current(button, info))
}
extern "C-unwind" fn exited(button: Obj, _: Sel, info: Obj) {
    unsafe {
        if info.is_null() || sequence(button).read() == msg_send![info, draggingSequenceNumber] {
            cancel(button);
        }
    }
}
extern "C-unwind" fn reveal(button: Obj, _: Sel, activated: Bool, info: Obj) {
    if !activated.as_bool() || !current(button, info) || !inside(button, info) {
        return;
    }
    dispatch(button);
}
extern "C-unwind" fn dwell(button: Obj, _: Sel, _: Obj) {
    unsafe {
        let panel: Obj = msg_send![button, window];
        let pressed: usize = msg_send![class!(NSEvent), pressedMouseButtons];
        if owner(button).read() <= 0
            || panel.is_null()
            || pressed & 1 == 0
            || !msg_send![panel, isVisible]
        {
            cancel(button);
            return;
        }
        let p: NSPoint = msg_send![panel, mouseLocationOutsideOfEventStream];
        let local: NSPoint = msg_send![button, convertPoint:p, fromView:ptr::null::<AnyObject>()];
        if contains(msg_send![button, visibleRect], local) {
            dispatch(button);
        } else {
            cancel(button);
        }
    }
}
fn dispatch(button: Obj) {
    unsafe {
        let pid = owner(button).read();
        cancel(button);
        let target: Obj = msg_send![button, target];
        if !target.is_null() && msg_send![target, respondsToSelector:sel!(revealFileTab:owner:)] {
            let _: () = msg_send![target, revealFileTab:button, owner:pid];
        }
    }
}
extern "C-unwind" fn drag_entered(button: Obj, selector: Sel, info: Obj) -> usize {
    entered(button, selector, info);
    0
}
extern "C-unwind" fn no_drop(_: Obj, _: Sel, _: Obj) -> usize {
    0
} // NSDragOperationNone
extern "C-unwind" fn refuse(_: Obj, _: Sel, _: Obj) -> Bool {
    Bool::NO
}

impl Manager {
    /// Raise only this window. Never activate the whole application, give it keyboard focus,
    /// deliver a file, or schedule a late selection after the drag has left the strip.
    pub(crate) fn reveal_file_tab(&mut self, button: Obj, owner: i32) -> bool {
        if button.is_null()
            || !ax::trusted()
            || crate::focus::secure_input()
            || self.presentation_blocks_input()
            || self.space_quiet_until.is_some()
            || self.space_reentry.is_some()
            || self.tab_drag.is_some()
            || self.pending_drop.is_some()
            || self.drag.as_ref().is_some_and(|d| d.moved || d.resized)
        {
            return false;
        }
        let (tag, panel): (isize, Obj) =
            unsafe { (msg_send![button, tag], msg_send![button, window]) };
        let Ok(id) = u32::try_from(tag) else {
            return false;
        };
        let Some(w) = self.tab_activation_target(id).filter(|w| w.pid == owner) else {
            return false;
        };
        let space = w.space;
        let Some((members, active)) = self.desktops[&space].tab_strip(id) else {
            return false;
        };
        let Some(&cover) = members.get(active).filter(|&&other| other != id) else {
            return false;
        };
        let strip = self.strips.iter().find(|s| {
            Retained::as_ptr(&s.panel) as Obj == panel
                && s.space == space
                && s.active == active
                && s.members == members
                && s.accepts_input()
        });
        let Some(strip) = strip else {
            return false;
        };
        let Some(area) = strip.area else {
            return false;
        };
        if !spaces::visible_desktops().contains(&space)
            || pointer_display() != Some(space.0)
            || !ws::owned_visible_frame(owner, id).is_some_and(|r| overlap(area, r) > 0.)
            || ax::focus_is_protected(owner)
            || !ax::raise(w.element.0)
        {
            return false;
        }
        if ws::window_above(id, cover) == Some(true) {
            self.select_tab_model(id);
        } else {
            self.invalidate(); // an AX reply is not proof of ordering
        }
        true
    }
}
