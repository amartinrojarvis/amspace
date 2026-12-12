//! Settings is nonactivating. Its color editor must follow the same window and Space.
use super::*;

pub(super) const BORDER: isize = 3;
pub(super) const NONE: isize = 0;
pub(super) const CUSTOM: isize = -2;
pub(super) const CHOICES: isize = 6000; // Control tags only, never persisted.
pub(super) const WIDGET: isize = 71;

const AMBER: [f64; 3] = [0.94, 0.65, 0.27];

fn presets() -> impl Iterator<Item = (isize, &'static str, [f64; 3])> {
    [
        (7, "Índigo", [0.42, 0.48, 0.95]),
        (8, "Menta", [0.25, 0.72, 0.62]),
        (9, "Naranja (ámbar)", AMBER),
        (10, "Rosa", [0.88, 0.42, 0.60]),
    ]
    .into_iter()
    .chain(crate::bar_background::legacy_colors())
}

fn selected(tag: isize, rgb: Option<[f64; 3]>) -> isize {
    let Some(rgb) = rgb else { return NONE };
    presets()
        .find(|&(_, _, sample)| {
            if tag == WIDGET {
                crate::bar_background::encode(sample) == crate::bar_background::encode(rgb)
            } else {
                sample
                    .into_iter()
                    .zip(rgb)
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            }
        })
        .map_or(CUSTOM, |(id, _, _)| id)
}

pub(super) unsafe fn picker(
    parent: Obj,
    target: Obj,
    x: f64,
    y: f64,
    tag: isize,
    title: &str,
    rgb: Option<[f64; 3]>,
) {
    unsafe {
        let menu = popup(
            parent,
            rect(x - 176., y, 168., 30.),
            &[],
            target,
            CHOICES + tag,
        );
        let _: () = msg_send![menu, setAction:sel!(chooseSettingsColor:)];
        let _: () = msg_send![menu, setAccessibilityLabel:&*NSString::from_str(title)];
        let add = |name: &str, id: isize| -> Obj {
            let _: () =
                msg_send![menu, addItemWithTitle:&*NSString::from_str(crate::i18n::tr(name))];
            let item: Obj = msg_send![menu, lastItem];
            let _: () = msg_send![item, setTag:id];
            item
        };
        if tag == WIDGET {
            add("Sin color", NONE);
        }
        let dot: Obj = msg_send![class!(NSImage), imageWithSystemSymbolName:ns_string!("circle.fill"), accessibilityDescription:ptr::null::<AnyObject>()];
        for (id, name, [r, g, b]) in presets() {
            let item = add(name, id);
            let colors: Obj = msg_send![class!(NSArray), arrayWithObject:color(r, g, b, 1.)];
            let config: Obj = msg_send![class!(NSImageSymbolConfiguration), configurationWithPaletteColors:colors];
            let image: Obj = msg_send![dot, imageWithSymbolConfiguration:config];
            let _: () = msg_send![item, setImage:image];
        }
        add("Personalizado…", CUSTOM);
        show_choice(menu, selected(tag, rgb));
        let [r, g, b] = rgb.unwrap_or([0.; 3]);
        let well = alloc_view(class!(NSColorWell), rect(x, y, 48., 30.));
        let _: () = msg_send![&well, setColorWellStyle:1isize]; // NSColorWellStyleMinimal (macOS 13+)
        if msg_send![&well, respondsToSelector:sel!(setSupportsAlpha:)] {
            let _: () = msg_send![&well, setSupportsAlpha:false]; // macOS 14+
        }
        let _: () = msg_send![&well, setPulldownTarget:target];
        let _: () = msg_send![&well, setPulldownAction:sel!(openSettingsColor:)];
        let _: () = msg_send![&well, setColor:color(r, g, b, 1.)];
        let _: () = msg_send![&well, setTarget:target];
        let _: () = msg_send![&well, setAction:sel!(settingsColorChanged:)];
        let _: () = msg_send![&well, setTag:tag];
        let custom = NSString::from_str(&format!("{title}: {}", crate::i18n::tr("Personalizado…")));
        let _: () = msg_send![&well, setAccessibilityLabel:&*custom];
        let _: () = msg_send![&well, setToolTip:&*custom];
        let _: () = msg_send![parent, addSubview:&*well];
    }
}

thread_local! { static OPENING: Cell<bool> = const { Cell::new(false) }; }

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
        // AppKit echoes the current sample while binding a well. It is not a
        // user choice (in particular, transparent is not opaque black).
        let nested = OPENING.replace(true);
        let _: () = msg_send![well, activate:true]; // exclusive: never send to both wells
        let _: () = msg_send![panel, setShowsAlpha:false];
        let _: () = msg_send![panel, makeKeyAndOrderFront:well];
        let _: () = msg_send![panel, orderFrontRegardless];
        OPENING.set(nested);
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

unsafe fn show_choice(menu: Obj, id: isize) {
    unsafe {
        let _: bool = msg_send![menu, selectItemWithTag:id];
        let items: Obj = msg_send![menu, menu];
        let custom: Obj = msg_send![items, itemWithTag:CUSTOM];
        let saved: Obj = msg_send![class!(NSNumber), numberWithInteger:id];
        let _: () = msg_send![custom, setRepresentedObject:saved];
    }
}

pub(super) extern "C-unwind" fn choose(target: Obj, _: Sel, menu: Obj) {
    unsafe {
        let menu_tag: isize = msg_send![menu, tag];
        let tag = menu_tag - CHOICES;
        if !matches!(tag, BORDER | WIDGET) {
            return;
        }
        let parent: Obj = msg_send![menu, superview];
        let well: Obj = msg_send![parent, viewWithTag:tag];
        let id: isize = msg_send![menu, selectedTag];
        if id == CUSTOM {
            // Opening and closing the editor without picking a color is not an edit.
            let items: Obj = msg_send![menu, menu];
            let custom: Obj = msg_send![items, itemWithTag:CUSTOM];
            let saved: Obj = msg_send![custom, representedObject];
            let prior: isize = msg_send![saved, integerValue];
            let _: bool = msg_send![menu, selectItemWithTag:prior];
            open(target, sel!(openSettingsColor:), well);
            return;
        }
        let rgb = if id == NONE && tag == WIDGET {
            None
        } else if let Some((_, _, rgb)) = presets().find(|&(key, _, _)| key == id) {
            Some(rgb)
        } else {
            return;
        };
        dismiss(msg_send![menu, window]);
        let [r, g, b] = rgb.unwrap_or([0.; 3]);
        let _: () = msg_send![well, setColor:color(r, g, b, 1.)];
        show_choice(menu, id);
        queue(tag, rgb, (1..=6).contains(&id).then_some(id));
    }
}

fn queue(tag: isize, rgb: Option<[f64; 3]>, legacy: Option<isize>) {
    let mut edits = PENDING.get();
    match tag {
        BORDER => edits.border = rgb,
        WIDGET => {
            edits.widget =
                Some(legacy.unwrap_or_else(|| rgb.map_or(0, crate::bar_background::encode)))
        }
        _ => return,
    }
    PENDING.set(edits);
    apply_pending();
}

pub(super) extern "C-unwind" fn changed(_: Obj, _: Sel, sender: Obj) {
    if OPENING.get() {
        return;
    }
    unsafe {
        let tag: isize = msg_send![sender, tag];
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
        let rgb = Some(rgb.map(|channel| channel.clamp(0., 1.)));
        let parent: Obj = msg_send![sender, superview];
        let menu: Obj = msg_send![parent, viewWithTag:CHOICES + tag];
        let id = selected(tag, rgb);
        let current: isize = msg_send![menu, selectedTag];
        if id != current {
            show_choice(menu, id);
        }
        queue(tag, rgb, None);
    }
}

pub(super) extern "C-unwind" fn drain(_: Obj, _: Sel, _: Obj) {
    apply_pending();
}

fn apply_pending() {
    if !try_with_app(|app| unsafe {
        let edits = PENDING.take();
        if let Some(rgb) = edits.border.filter(|rgb| *rgb != app.rgb) {
            app.rgb = rgb;
            app.update_border_sample();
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
        }
    }) {
        // AX can reenter while App is borrowed. Keep the latest value of each
        // control; the outer mutation wakes us once, without a retry timer.
        PARKED_INPUT.set(PARKED_INPUT.get() | PARKED_COLOR);
    }
}
