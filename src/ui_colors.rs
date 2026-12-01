//! Settings is nonactivating. Its color editor must follow the same window and Space.
use super::*;

pub(super) const BORDER: isize = 3;
pub(super) const CLEAR: isize = 70;
pub(super) const WIDGET: isize = 71;

pub(super) unsafe fn picker(
    parent: Obj,
    target: Obj,
    x: f64,
    y: f64,
    tag: isize,
    title: &str,
    rgb: [f64; 3],
) -> Obj {
    unsafe {
        let well = alloc_view(class!(NSColorWell), rect(x, y, 48., 30.));
        let _: () = msg_send![&well, setColorWellStyle:1isize]; // NSColorWellStyleMinimal (macOS 13+)
        if msg_send![&well, respondsToSelector:sel!(setSupportsAlpha:)] {
            let _: () = msg_send![&well, setSupportsAlpha:false]; // macOS 14+
        }
        let _: () = msg_send![&well, setPulldownTarget:target];
        let _: () = msg_send![&well, setPulldownAction:sel!(openSettingsColor:)];
        let _: () = msg_send![&well, setColor:color(rgb[0],rgb[1],rgb[2],1.)];
        let _: () = msg_send![&well, setTarget:target];
        let _: () = msg_send![&well, setAction:sel!(settingsColorChanged:)];
        let _: () = msg_send![&well, setTag:tag];
        let _: () = msg_send![&well, setAccessibilityLabel:&*NSString::from_str(title)];
        let _: () = msg_send![parent, addSubview:&*well];
        Retained::as_ptr(&well) as Obj
    }
}

pub(super) extern "C-unwind" fn open(_: Obj, _: Sel, well: Obj) {
    unsafe {
        let host: Obj = msg_send![well, window];
        if host.is_null() || !msg_send![host, isVisible] {
            return;
        }
        let panel: Obj = msg_send![class!(NSColorPanel), sharedColorPanel];
        let _: () = msg_send![panel, setHidesOnDeactivate:false];
        let _: () = msg_send![panel, setCollectionBehavior:SETTINGS_COLLECTION_BEHAVIOR];
        let parent: Obj = msg_send![panel, parentWindow];
        if parent != host {
            if !parent.is_null() {
                let _: () = msg_send![parent, removeChildWindow:panel];
            }
            // Constrain to Settings' screen even if the shared panel last lived elsewhere.
            let screen: Obj = msg_send![host, screen];
            if !screen.is_null() {
                let host_frame: NSRect = msg_send![host, frame];
                let mut frame: NSRect = msg_send![panel, frame];
                frame.origin.x = host_frame.origin.x + host_frame.size.width - 24.;
                frame.origin.y = host_frame.origin.y + host_frame.size.height - frame.size.height;
                let visible: NSRect = msg_send![screen, visibleFrame];
                frame.origin.x = frame.origin.x.clamp(
                    visible.origin.x,
                    visible.origin.x + (visible.size.width - frame.size.width).max(0.),
                );
                frame.origin.y = frame.origin.y.clamp(
                    visible.origin.y,
                    visible.origin.y + (visible.size.height - frame.size.height).max(0.),
                );
                let _: () = msg_send![panel, setFrameOrigin:frame.origin];
            }
            let _: () = msg_send![host, addChildWindow:panel, ordered:1isize];
        }
        let _: () = msg_send![well, activate:true]; // exclusive: never send to both wells
        let _: () = msg_send![panel, setShowsAlpha:false];
        let _: () = msg_send![panel, makeKeyAndOrderFront:well];
        let _: () = msg_send![panel, orderFrontRegardless];
    }
}

pub(super) unsafe fn dismiss(host: Obj) {
    unsafe {
        if !msg_send![class!(NSColorPanel), sharedColorPanelExists] {
            return;
        }
        let panel: Obj = msg_send![class!(NSColorPanel), sharedColorPanel];
        let parent: Obj = msg_send![panel, parentWindow];
        if !host.is_null() && parent == host {
            let _: () = msg_send![host, removeChildWindow:panel];
            let _: () = msg_send![panel, close];
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Edits {
    border: Option<[f64; 3]>,
    widget: Option<isize>, // 0 is transparent, not opaque black.
}
thread_local! { static PENDING: Cell<Edits> = const { Cell::new(Edits { border: None, widget: None }) }; }

pub(super) extern "C-unwind" fn changed(target: Obj, _: Sel, sender: Obj) {
    unsafe {
        let tag: isize = msg_send![sender, tag];
        if tag == CLEAR {
            dismiss(msg_send![sender, window]);
        }
        let mut edits = PENDING.get();
        if tag == CLEAR {
            edits.widget = Some(0);
        } else {
            let chosen: Obj = msg_send![sender, color];
            let space: Obj = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let c: Obj = msg_send![chosen, colorUsingColorSpace:space];
            if c.is_null() {
                return;
            }
            let rgb: [f64; 3] = [
                msg_send![c, redComponent],
                msg_send![c, greenComponent],
                msg_send![c, blueComponent],
            ];
            if !rgb.into_iter().all(f64::is_finite) {
                return;
            }
            let rgb = rgb.map(|channel| channel.clamp(0., 1.));
            match tag {
                BORDER => edits.border = Some(rgb),
                WIDGET => edits.widget = Some(crate::bar_background::encode(rgb)),
                _ => return,
            }
        }
        PENDING.set(edits);
    }
    drain(target, sel!(applySettingsColors:), ptr::null_mut());
}

pub(super) extern "C-unwind" fn drain(_: Obj, _: Sel, _: Obj) {
    if !try_with_app(|app| unsafe {
        let edits = PENDING.take();
        if let Some(rgb) = edits.border.filter(|rgb| *rgb != app.rgb) {
            app.rgb = rgb;
            for (key, channel) in [ns_string!("red"), ns_string!("green"), ns_string!("blue")]
                .into_iter()
                .zip(rgb)
            {
                let _: () = msg_send![&app.defaults, setDouble:channel, forKey:key];
            }
            app.tile_manager.set_tab_accent(rgb);
            // The next border paint uses app.rgb. Recolor any installed layer
            // in place, without a WindowServer inventory or AX focus change.
            if let Some(paint) = &mut app.border_paint {
                let view: Obj = msg_send![&app.border, contentView];
                let layer: Obj = msg_send![view, layer];
                let cg: *const CgColor = msg_send![color(rgb[0], rgb[1], rgb[2], 0.95), CGColor];
                let _: () = msg_send![class!(CATransaction), begin];
                let _: () = msg_send![class!(CATransaction), setDisableActions:true];
                let _: () = msg_send![layer, setBorderColor:cg];
                let _: () = msg_send![class!(CATransaction), commit];
                paint.rgb = rgb;
            }
        }
        if let Some(encoded) = edits.widget {
            let defaults = Retained::as_ptr(&app.defaults) as Obj;
            if crate::tile_manager::pref(defaults, "barBackground") != encoded {
                crate::tile_manager::save(defaults, "barBackground", encoded);
                app.paint_bar_background(crate::bar_background::decode(encoded));
            }
            if encoded == 0 && !app.bar_color_well.is_null() {
                let _: () = msg_send![app.bar_color_well, setColor:color(0., 0., 0., 1.)];
            }
        }
    }) {
        // AX can reenter while App is borrowed. Keep the latest value of each
        // control; the outer mutation wakes us once, without a retry timer.
        PARKED_INPUT.set(PARKED_INPUT.get() | PARKED_COLOR);
    }
}
