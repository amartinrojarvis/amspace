//! Explicit main-thread diagnostics using only AMSpace panels and isolated defaults.
pub(crate) use super::scenes::{check_scene_fixture, quick_choices};
use super::*;

pub(crate) fn pump(seconds: f64) {
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < end {
        objc2::rc::autoreleasepool(|_| unsafe {
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let date: Obj = msg_send![class!(NSDate), dateWithTimeIntervalSinceNow:0.01f64];
            let event: Option<Retained<AnyObject>> = msg_send![app,
                nextEventMatchingMask:usize::MAX, untilDate:date,
                inMode:objc2_foundation::NSDefaultRunLoopMode, dequeue:true];
            if let Some(event) = event {
                let _: () = msg_send![app, sendEvent:&*event];
            }
            let _: () = msg_send![app, updateWindows];
        });
    }
}

// Exercise the production AppKit layout at several usable screen sizes without
// changing display modes, user defaults, or windows belonging to other apps.
unsafe fn check_settings_layout(
    target: &Retained<AnyObject>,
    defaults: &Retained<AnyObject>,
) -> Result<(), String> {
    unsafe {
        for (name, width, height) in [
            ("roomy", 1600., 1200.),
            ("compact", 1280., 740.),
            ("portrait", 800., 1400.),
            ("short", 1280., 640.),
        ] {
            let mut app = App::build(target.clone(), defaults.clone());
            app.border_enabled = false;
            app.sleeping = true;
            app.build_settings_for_screen(rect(0., 0., width, height));
            let panel = app.settings.as_ref().unwrap().clone();
            let _: () = msg_send![&panel, setLevel:3isize];
            if name == "portrait" {
                let light: Obj = msg_send![class!(NSAppearance), appearanceNamed:ns_string!("NSAppearanceNameAqua")];
                let _: () = msg_send![&panel, setAppearance:light];
            }
            if name == "roomy" && app.tile_space.is_some() {
                // A retained but hidden panel still displays the previous
                // workspace until reopened. Reopening must reflect the pause.
                app.tiling_paused = true;
                app.refresh_workspace();
                let before: bool = msg_send![app.tile_controls[1], isEnabled];
                app.show_settings();
                let after: bool = msg_send![app.tile_controls[1], isEnabled];
                if let Some(timer) = app.settings_timer.take() {
                    let _: () = msg_send![&timer, invalidate];
                }
                if !before || after {
                    return Err("Ajustes no difirió el refresco de Mosaico hasta reabrir.".into());
                }
                println!(
                    "Settings: hidden Mosaic controls stayed untouched; reopening reflected the current pause."
                );
                app.tiling_paused = false;
                app.refresh_tile_controls();
            }
            let _: () = msg_send![&panel, orderFrontRegardless];
            let result = (|| -> Result<(), String> {
                for (page, (section, _, _)) in SETTINGS_SECTIONS.into_iter().enumerate() {
                    let indices: Obj = msg_send![class!(NSIndexSet), indexSetWithIndex:page];
                    let _: () = msg_send![app.settings_navigation, selectRowIndexes:indices, byExtendingSelection:false];
                    app.settings_page(page);
                    pump(0.08);
                    let item: Obj = msg_send![app.tabs, tabViewItemAtIndex:page];
                    let view: Obj = msg_send![item, view];
                    let frame: NSRect = msg_send![view, frame];
                    let bounds: NSRect = msg_send![view, bounds];
                    if (frame.size.width - bounds.size.width).abs() > 0.5
                        || (frame.size.height - bounds.size.height).abs() > 0.5
                        || frame.size.width <= 0.
                        || frame.size.height <= 0.
                    {
                        return Err(format!(
                            "{name}, page {page}: scaled or unused page viewport."
                        ));
                    }
                    let scroll: Obj = match section {
                        SettingsPage::MenuBar => app.space_scroll,
                        SettingsPage::Windows => msg_send![app.border_switch, enclosingScrollView],
                        SettingsPage::Mosaic => {
                            msg_send![app.tile_controls[0], enclosingScrollView]
                        }
                        SettingsPage::Shortcuts => {
                            msg_send![app.shortcut_fields[0].0, enclosingScrollView]
                        }
                        SettingsPage::General => msg_send![app.login, enclosingScrollView],
                    };
                    if !scroll.is_null() {
                        let clip: Obj = msg_send![scroll, contentView];
                        let visible: NSRect = msg_send![clip, bounds];
                        let document: Obj = msg_send![scroll, documentView];
                        let extent: NSRect = msg_send![document, frame];
                        let content_height = match section {
                            SettingsPage::MenuBar => app.space_rows.len() as f64 * 52.,
                            SettingsPage::Mosaic => settings_tile_height(extent.size.width),
                            SettingsPage::Shortcuts => settings_shortcuts_height(),
                            SettingsPage::General => SETTINGS_GENERAL_HEIGHT,
                            SettingsPage::Windows => SETTINGS_WINDOWS_HEIGHT,
                        };
                        let reserved = if section == SettingsPage::MenuBar {
                            282.
                        } else {
                            0.
                        };
                        let available = bounds.size.height - reserved;
                        let needs_scroll = content_height > available + 0.5;
                        let scrolls = extent.size.height > visible.size.height + 0.5;
                        if (visible.size.height - available).abs() > 0.5
                            || scrolls != needs_scroll
                            || (extent.size.height - content_height.max(available)).abs() > 0.5
                        {
                            return Err(format!(
                                "{name}, page {page}: avoidable scrolling or unreachable content \
                                 (content={content_height}, available={available}, \
                                 viewport={}, document={}).",
                                visible.size.height, extent.size.height,
                            ));
                        }
                        if section == SettingsPage::Mosaic {
                            let action: Obj = msg_send![document, viewWithTag:130isize];
                            if action.is_null() || {
                                let frame: NSRect = msg_send![action, frame];
                                let hidden: bool = msg_send![action, isHiddenOrHasHiddenAncestor];
                                hidden
                                    || frame.origin.y < visible.origin.y - 0.5
                                    || frame.origin.y + frame.size.height
                                        > visible.origin.y + visible.size.height + 0.5
                            } {
                                return Err(format!(
                                    "{name}: escenas no visibles al abrir Mosaico."
                                ));
                            }
                        }
                        // Check both ends through the actual native clip view.
                        for y in [0., (extent.size.height - visible.size.height).max(0.)] {
                            let _: () = msg_send![clip, scrollToPoint:NSPoint::new(0., y)];
                            let actual: NSRect = msg_send![clip, bounds];
                            if (actual.origin.y - y).abs() > 0.5 {
                                return Err(format!(
                                    "{name}, page {page}: unreachable scroll endpoint."
                                ));
                            }
                        }
                        let controls: Obj = msg_send![document, subviews];
                        let count: usize = msg_send![controls, count];
                        for i in 0..count {
                            let control: Obj = msg_send![controls, objectAtIndex:i];
                            let frame: NSRect = msg_send![control, frame];
                            if frame.origin.x < -0.5
                                || frame.origin.y < -0.5
                                || frame.origin.x + frame.size.width > extent.size.width + 0.5
                                || frame.origin.y + frame.size.height > extent.size.height + 0.5
                            {
                                return Err(format!(
                                    "{name}, page {page}: clipped settings control."
                                ));
                            }
                            let field: bool = msg_send![control, isKindOfClass:class!(NSTextField)];
                            if section == SettingsPage::Shortcuts && field {
                                let cell: Obj = msg_send![control, cell];
                                let fitted: NSSize = msg_send![cell, cellSizeForBounds:rect(0., 0., frame.size.width, frame.size.height)];
                                if fitted.width > frame.size.width + 0.5
                                    || fitted.height > frame.size.height + 0.5
                                {
                                    let title: *mut NSString = msg_send![control, stringValue];
                                    return Err(format!(
                                        "{name}, page {page}: clipped shortcut text: {}.",
                                        title
                                            .as_ref()
                                            .map(|value| value.to_string())
                                            .unwrap_or_default(),
                                    ));
                                }
                            }
                        }
                    }
                    capture_window(
                        &panel,
                        &format!(
                            ".cache/locale-{}-settings-{name}-{page}.png",
                            crate::i18n::language().code()
                        ),
                    )?;
                }
                if name == "short" {
                    let shortcuts = app.shortcut_fields.len();
                    for width in [800., 1280., 800., 1280.] {
                        app.build_settings_for_screen(rect(0., 0., width, height));
                        let row: isize = msg_send![app.settings_navigation, selectedRow];
                        if app.shortcut_fields.len() != shortcuts
                            || app.tile_choices.len() != crate::tiling::Layout::ALL.len()
                            || app
                                .settings
                                .as_deref()
                                .is_none_or(|w| !std::ptr::eq(w, &*panel))
                            || row != 4
                        {
                            return Err("Rebuilding Settings lost selection, changed panels or accumulated controls.".into());
                        }
                        let _: () = msg_send![app.slider, setDoubleValue:4.5f64];
                        app.change(app.slider);
                        let sample: f64 = msg_send![app.border_sample, borderWidth];
                        if (sample - 4.5).abs() > 0.01 {
                            return Err("Border sample did not follow slider.".into());
                        }
                    }
                    println!(
                        "Settings: panel identity, selection, control counts and border preview verified after four monitor changes."
                    );
                }
                Ok(())
            })();
            let _: () = msg_send![&panel, orderOut:ptr::null::<AnyObject>()];
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
            result?;
        }
        println!(
            "Settings layout: all five pages at roomy, compact, portrait and short usable areas; native point sizes, necessary scrolling only, both endpoints reachable."
        );
        Ok(())
    }
}

/// Explicit localization smoke proof; never registers hotkeys or controls foreign windows.
pub(crate) fn check_localizations() -> Result<(), String> {
    if APP.with(|cell| cell.borrow().is_some()) {
        return Err("Localization diagnostics require an isolated process.".into());
    }
    unsafe {
        let application: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![application, setActivationPolicy:1isize];
        let _: () = msg_send![application, finishLaunching];
        let suite = NSString::from_str(&format!("amspace.ui.languages.{}", std::process::id()));
        let allocated: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![allocated, initWithSuiteName:&*suite];
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        let target = controller();
        let mut app = App::build(target.clone(), defaults.clone());
        app.border_enabled = false;
        app.sleeping = true;
        // Match launch followed by the first opening of Settings: the compact
        // preview has no view during the first refresh and must paint on opening.
        app.refresh_spaces();
        let demo = |active| spaces::Snapshot {
            title: format!("test-{active}"),
            detail: String::new(),
            desktops: vec![11, 22, 33],
            active: Some(active),
        };
        app.activity.marks.insert(33, vec![(22, 13)]);
        app.apply_space_snapshot(demo(0), false);
        for (i, b) in app.status_buttons.iter().enumerate() {
            let marker: Retained<NSString> = msg_send![b, alternateTitle];
            if marker.to_string() != if i == 2 { "•" } else { "" } {
                return Err("Wrong activity marker".into());
            }
        }
        app.apply_space_snapshot(demo(2), false);
        let marker: Retained<NSString> = msg_send![&app.status_buttons[2], alternateTitle];
        if !app.activity.marks.is_empty() || !marker.to_string().is_empty() {
            return Err("Activity marker persisted after visit".into());
        }
        println!("PASS: activity marker on the destination button and cleared on visit.");
        app.refresh_spaces();
        app.build_settings_for_screen(App::settings_screen());
        app.refresh_space_display(true);
        // A non-normal layer keeps the installed tiler from treating this
        // diagnostic window as a user's resizable document.
        let panel = app.settings.as_ref().unwrap().clone();
        let _: () = msg_send![&panel, setLevel:3isize];
        app.guide = Some(crate::discovery::Guide::new(
            Retained::as_ptr(&target) as Obj,
            false,
        ));
        app.feedback_panel = Some(crate::discovery::Feedback::new(
            Retained::as_ptr(&target) as Obj
        ));
        let _: () = msg_send![app.guide.as_ref().unwrap().window(), setLevel:3isize];
        let _: () = msg_send![app.feedback_panel.as_ref().unwrap().window(), setLevel:3isize];
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let language = crate::i18n::language();
        let code = language.code();
        let result = (|| -> Result<(), String> {
            let bundle: Obj = msg_send![class!(NSBundle), mainBundle];
            let localizations: Obj = msg_send![bundle, preferredLocalizations];
            let count: usize = msg_send![localizations, count];
            let first: *mut NSString = if count == 0 {
                ptr::null_mut()
            } else {
                msg_send![localizations, objectAtIndex:0usize]
            };
            let localized = first
                .as_ref()
                .map(|value| value.to_string())
                .unwrap_or_default();
            if localized != code {
                return Err(format!(
                    "Native bundle selected {localized:?}, expected {code:?}."
                ));
            }
            let base: *mut NSString = msg_send![bundle, privateFrameworksPath];
            if let Some(base) = base.as_ref() {
                let path = NSString::from_str(&format!("{}/Sparkle.framework", base));
                let framework: Obj = msg_send![class!(NSBundle), bundleWithPath:&*path];
                if !framework.is_null() {
                    let preferred: Obj = msg_send![framework, preferredLocalizations];
                    let first: *mut NSString = msg_send![preferred, firstObject];
                    let native = first
                        .as_ref()
                        .map(|value| value.to_string())
                        .unwrap_or_default();
                    if native != code {
                        return Err(format!("Sparkle selected {native:?}, expected {code:?}."));
                    }
                }
            }
            check_settings_layout(&target, &defaults)?;
            let _: () = msg_send![&panel, orderFrontRegardless];
            let navigation = APP.with(|cell| cell.borrow().as_ref().unwrap().settings_navigation);
            for (page, (section, title, _)) in SETTINGS_SECTIONS.into_iter().enumerate() {
                let indices: Obj = msg_send![class!(NSIndexSet), indexSetWithIndex:page];
                let _: () =
                    msg_send![navigation, selectRowIndexes:indices, byExtendingSelection:false];
                let selected = APP.with(|cell| {
                    let app = cell.borrow();
                    let app = app.as_ref().unwrap();
                    let item: Obj = msg_send![app.tabs, selectedTabViewItem];
                    let index: isize = msg_send![app.tabs, indexOfTabViewItem:item];
                    let heading: Retained<NSString> = msg_send![app.page_title, stringValue];
                    index == page as isize && heading.to_string() == crate::i18n::tr(title)
                });
                if !selected {
                    return Err(format!("La barra lateral no activó {title}."));
                }
                pump(0.08);
                capture_window(&panel, &format!(".cache/locale-{code}-settings-{page}.png"))?;
                if section == SettingsPage::Mosaic {
                    let content: Obj = msg_send![&panel, contentView];
                    let field: Obj = msg_send![content,viewWithTag:180isize];
                    if field.is_null() {
                        return Err("Missing smart settings".into());
                    }
                    let d = Retained::as_ptr(&defaults) as Obj;
                    use crate::smart_layout as learn;
                    let pid = std::process::id() as i32;
                    let id =
                        crate::tile_rules::application_id(pid).ok_or("Missing fixture app ID")?;
                    for mode in [2isize, 1, 0] {
                        let _: () = msg_send![field,selectItemAtIndex:mode];
                        let _: bool = msg_send![field,sendAction:sel!(change:),to:&*target];
                        if crate::smart_layout::mode(d) != mode {
                            return Err("Smart mode failed".into());
                        }
                        learn::stack(d, pid, pid);
                        if mode == 2 {
                            learn::stack(d, pid, pid);
                            if learn::frequent(d, pid, &[pid]) != Some(0)
                                || learn::frequent(d, pid, &[pid, pid]).is_some()
                            {
                                return Err("Ambiguous stack advice".into());
                            }
                            let alert = super::smart::inspection(d);
                            let scroll: Obj = msg_send![&alert, accessoryView];
                            let view: Obj = msg_send![scroll, documentView];
                            let value: *mut NSString = msg_send![view, string];
                            if !value.as_ref().is_some_and(|s| s.to_string().contains(&id)) {
                                return Err("Missing private pattern in review".into());
                            }
                            learn::exclude(d, &id, true);
                            learn::stack(d, pid, pid);
                            learn::exclude(d, &id, false);
                            if !learn::read(d).is_empty() {
                                return Err("Exclusion failed".into());
                            }
                            let area = rect(0., 0., 4200., 3300.);
                            let mut desktop = crate::tiling::Desktop::default();
                            desktop.reconcile_at(&[1, 2, 3, 4], area, 10., None);
                            let context = crate::tile_manager::PickerContext {
                                area,
                                desktop,
                                workspace: (0, 0),
                            };
                            for _ in 0..2 {
                                learn::template(d, &context, crate::tiling::Layout::Grid, |_| {
                                    Some(pid)
                                });
                            }
                            let owners = [(pid, 1), (pid, 2), (pid, 3), (pid, 4)];
                            if !learn::advice(d, &context, &owners, &mut vec![]).is_some_and(|a| {
                                a.learned && a.layout == Some(crate::tiling::Layout::Grid)
                            }) {
                                return Err("Missing learned choice".into());
                            }
                            let clear: Obj = msg_send![content,viewWithTag:182isize];
                            let _: bool = msg_send![clear,sendAction:sel!(change:),to:&*target];
                        }
                        if !learn::read(d).is_empty() {
                            return Err("Unexpected retained patterns".into());
                        }
                    }
                    capture_window(&panel, &format!(".cache/locale-{code}-settings-smart.png"))?;
                }
                if section == SettingsPage::Windows {
                    let content: Obj = msg_send![&panel, contentView];
                    let field: Obj = msg_send![content,viewWithTag:170isize];
                    if field.is_null() {
                        return Err("Missing background activity control".into());
                    }
                    let document: Obj = msg_send![field, superview];
                    let _: () = msg_send![document,scrollPoint:NSPoint::new(0.,0.)];
                    pump(0.06);
                    capture_window(
                        &panel,
                        &format!(".cache/locale-{code}-settings-activity.png"),
                    )?;
                    let late: Obj = msg_send![document,viewWithTag:175isize];
                    let apps: Obj = msg_send![document,viewWithTag:173isize];
                    if late.is_null() {
                        return Err("Missing late transfer control".into());
                    }
                    let _: () = msg_send![late,setState:0isize];
                    let _: bool = msg_send![late,sendAction:sel!(change:),to:&*target];
                    let enabled: bool = msg_send![apps, isEnabled];
                    if enabled {
                        return Err("Disabling late moves left the app rules active".into());
                    }
                    let _: () = msg_send![late,setState:1isize];
                    let _: bool = msg_send![late,sendAction:sel!(change:),to:&*target];
                    let spaces: Obj = msg_send![document,viewWithTag:174isize];
                    let count: isize = msg_send![apps, numberOfItems];
                    let destinations: isize = msg_send![spaces, numberOfItems];
                    if count > 1 && destinations > 1 {
                        let select = |control: Obj, index: isize| -> bool {
                            let _: () = msg_send![control,selectItemAtIndex:index];
                            msg_send![control,sendAction:sel!(change:),to:&*target]
                        };
                        let saved = || {
                            crate::tile_rules::dictionary(
                                Retained::as_ptr(&defaults) as Obj,
                                ns_string!("activity.rules"),
                            )
                        };
                        if !select(apps, 1)
                            || !select(spaces, 1)
                            || saved().len() != 1
                            || !select(apps, 1)
                            || {
                                let i: isize = msg_send![spaces, indexOfSelectedItem];
                                i != 1
                            }
                            || !select(spaces, destinations - 1)
                            || !select(apps, 1)
                            || {
                                let i: isize = msg_send![spaces, indexOfSelectedItem];
                                i != destinations - 1
                            }
                            || !select(spaces, 0)
                            || !saved().is_empty()
                        {
                            return Err("Background activity rule did not round-trip.".into());
                        }
                        println!(
                            "PASS: saved, reselected and removed a desktop rule in the isolated suite."
                        );
                    }
                }
                if section == SettingsPage::Mosaic {
                    let content: Obj = msg_send![&panel, contentView];
                    let master: Obj = msg_send![content,viewWithTag:63isize];
                    let bounce: Obj = msg_send![content,viewWithTag:71isize];
                    if master.is_null() || bounce.is_null() {
                        return Err("Missing resize animation controls.".into());
                    }
                    let prefs = Retained::as_ptr(&defaults) as Obj;
                    for (control, value, enabled, saved) in [
                        (bounce, 1isize, true, 1),
                        (master, 0, false, 1),
                        (master, 1, true, 1),
                        (bounce, 0, true, 0),
                    ] {
                        let _: () = msg_send![control,setState:value];
                        let sent: bool = msg_send![control,sendAction:sel!(change:),to:&*target];
                        let active: bool = msg_send![bounce, isEnabled];
                        let checked: isize = msg_send![bounce, state];
                        if !sent
                            || active != enabled
                            || checked != saved
                            || crate::tile_manager::pref(prefs, crate::tile_manager::BOUNCE_PREF)
                                != saved
                        {
                            return Err(
                                "Resize bounce lost its preference or enabled state.".into()
                            );
                        }
                    }
                    println!(
                        "PASS: optional resize bounce survives disabling and re-enabling placement animations."
                    );
                    for (tag, layout) in [
                        (77isize, crate::tiling::Layout::CenteredWide),
                        (78isize, crate::tiling::Layout::ThreeBands),
                    ] {
                        let choice: Obj = msg_send![content, viewWithTag:tag];
                        if choice.is_null() {
                            return Err("Missing orientation default selector.".into());
                        }
                        let _: () = msg_send![choice, selectItemAtIndex:layout.selection_index()];
                        let delivered: bool =
                            msg_send![choice, sendAction:sel!(change:), to:&*target];
                        if !delivered
                            || crate::tile_manager::default_layout(
                                Retained::as_ptr(&defaults) as Obj,
                                tag == 78,
                            ) != layout
                            || APP.with(|cell| cell.borrow().as_ref().unwrap().tile_active)
                        {
                            return Err("Orientation defaults were not saved independently or started tiling.".into());
                        }
                    }
                    pump(0.08);
                    capture_window(
                        &panel,
                        &format!(".cache/locale-{code}-settings-defaults.png"),
                    )?;
                    let choice: Obj = msg_send![content, viewWithTag:77isize];
                    let document: Obj = msg_send![choice, superview];
                    let _: () = msg_send![document, scrollPoint:NSPoint::new(0., 0.)];
                    pump(0.08);
                    capture_window(
                        &panel,
                        &format!(".cache/locale-{code}-settings-tiling-bottom.png"),
                    )?;
                }
            }
            let jump = APP.with_borrow(|a| a.as_ref().unwrap().settings_jump);
            if jump.is_null() {
                return Err("Missing settings shortcut menu.".into());
            }
            let action: Sel = msg_send![jump, action];
            if action != sel!(jumpToSetting:) {
                return Err(
                    "Topic menu must have a dedicated action independent of scene controls.".into(),
                );
            }
            let menu: Obj = msg_send![jump, menu];
            for (i, &(section, tag, title)) in preferences::TOPICS.iter().enumerate() {
                let item: Obj = msg_send![menu, itemAtIndex:(i + 1) as isize];
                let label: Retained<NSString> = msg_send![item, title];
                if label.to_string() != crate::i18n::tr(title) {
                    return Err(format!("Incorrect topic {title}."));
                }
                let _: () = msg_send![menu, performActionForItemAtIndex:(i + 1) as isize];
                pump(0.01);
                let row: isize = msg_send![navigation, selectedRow];
                if SETTINGS_SECTIONS
                    .get(row as usize)
                    .is_none_or(|s| s.0 != section)
                {
                    return Err(format!("Topic {title} selected the wrong section ({row})."));
                }
                if tag == 0 {
                    continue;
                }
                let tabs = APP.with_borrow(|a| a.as_ref().unwrap().tabs);
                let tab: Obj = msg_send![tabs, selectedTabViewItem];
                let page: Obj = msg_send![tab, view];
                let control: Obj = msg_send![page, viewWithTag:tag];
                if control.is_null() {
                    return Err(format!("Missing topic {title}."));
                }
                let scroll: Obj = msg_send![control, enclosingScrollView];
                let clip: Obj = msg_send![scroll, contentView];
                let visible: NSRect = msg_send![clip, bounds];
                let frame: NSRect = msg_send![control, frame];
                if frame.origin.y < visible.origin.y - 0.5
                    || frame.origin.y + frame.size.height
                        > visible.origin.y + visible.size.height + 0.5
                {
                    return Err(format!(
                        "Topic {title} outside viewport {visible:?}, frame {frame:?}."
                    ));
                }
            }
            println!(
                "Settings: {} native menu destinations reached their controls.",
                preferences::TOPICS.len()
            );
            let first: Obj = msg_send![class!(NSIndexSet), indexSetWithIndex:0usize];
            let _: () = msg_send![navigation, selectRowIndexes:first, byExtendingSelection:false];
            let content: Obj = msg_send![&panel, contentView];
            let selector: Obj = msg_send![content, viewWithTag:120isize];
            if selector.is_null() {
                return Err("The language selector is missing from General.".into());
            }
            let initial: isize = msg_send![selector, indexOfSelectedItem];
            if initial != crate::i18n::preference(Retained::as_ptr(&defaults) as Obj) as isize {
                return Err("The language selector does not reflect the saved preference.".into());
            }
            let next = if language == crate::i18n::Language::Spanish {
                2isize
            } else {
                1
            };
            let _: () = msg_send![selector, selectItemAtIndex:next];
            let delivered: bool = msg_send![selector, sendAction:sel!(change:), to:&*target];
            let saved: Obj = msg_send![&defaults, persistentDomainForName:&*suite];
            let stored: *mut NSString = msg_send![saved, objectForKey:ns_string!("app.language")];
            let expected = if next == 1 { "es" } else { "en" };
            if !delivered
                || stored
                    .as_ref()
                    .is_none_or(|value| value.to_string() != expected)
                || crate::i18n::language() != language
                || APP.with(|cell| cell.borrow().as_ref().unwrap().tile_active)
            {
                return Err("Language selection failed to persist, changed the running language or started tiling.".into());
            }
            let document: Obj = msg_send![selector, superview];
            let _: () = msg_send![document, scrollPoint:NSPoint::new(0., 0.)];
            pump(0.08);
            capture_window(
                &panel,
                &format!(".cache/locale-{code}-settings-general-bottom.png"),
            )?;
            for page in 0..3usize {
                with_app(|app| app.show_guide_page(page));
                pump(0.08);
                let window = APP.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .unwrap()
                        .guide
                        .as_ref()
                        .unwrap()
                        .window()
                        .clone()
                });
                let visible: bool = msg_send![&window, isVisible];
                if !visible {
                    return Err("The owned help window is not visible.".into());
                }
                capture_window(&window, &format!(".cache/locale-{code}-help-{page}.png"))?;
            }
            with_app(App::show_feedback);
            pump(0.08);
            let window = APP.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .unwrap()
                    .feedback_panel
                    .as_ref()
                    .unwrap()
                    .window()
                    .clone()
            });
            let visible: bool = msg_send![&window, isVisible];
            if !visible {
                return Err("The owned feedback window is not visible.".into());
            }
            capture_window(&window, &format!(".cache/locale-{code}-feedback.png"))?;
            with_app(App::show_about);
            pump(0.08);
            let window = APP.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .unwrap()
                    .about
                    .as_ref()
                    .unwrap()
                    .clone()
            });
            let _: () = msg_send![&window, setLevel:3isize];
            let visible: bool = msg_send![&window, isVisible];
            if !visible {
                return Err("The owned about window is not visible.".into());
            }
            capture_window(&window, &format!(".cache/locale-{code}-about.png"))?;
            println!(
                "Localization {code}: five settings pages, three help pages, feedback and about captured; native bundle/Sparkle locale and deferred language preference verified."
            );
            Ok(())
        })();
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        if let Some(mut app) = APP.with(|cell| cell.borrow_mut().take()) {
            app.hide_flash();
            if let Some(guide) = app.guide.as_ref() {
                guide.hide();
            }
            let windows: Obj = msg_send![application, windows];
            let count: usize = msg_send![windows, count];
            for index in 0..count {
                let window: Obj = msg_send![windows, objectAtIndex:index];
                let _: () = msg_send![window, orderOut:ptr::null::<AnyObject>()];
            }
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        result
    }
}

/// Click the real controls in a nonactivating Settings window, not their controller actions.
pub(crate) fn check_settings_colors() -> Result<(), String> {
    // AppKit itself autosaves the shared color panel in the main executable's
    // defaults domain, independent of the suite passed to App. Give it its own
    // process name outside the production bundle, including for manual checks.
    const PREFIX: &str = "amspace.fixture.colorpanel.";
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = exe.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !name.starts_with(PREFIX) {
        let name = format!("{PREFIX}{}", std::process::id());
        let dir = std::env::temp_dir().join(&name);
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let copy = dir.join(name);
        let result = (|| {
            std::fs::hard_link(&exe, &copy)
                .or_else(|_| std::fs::copy(&exe, &copy).map(|_| ()))
                .map_err(|e| e.to_string())?;
            let status = std::process::Command::new(&copy)
                .args(std::env::args_os().skip(1))
                .status()
                .map_err(|e| e.to_string())?;
            status
                .success()
                .then_some(())
                .ok_or_else(|| format!("Fixture de colores: {status}"))
        })();
        let _ = std::fs::remove_file(copy);
        let _ = std::fs::remove_dir(dir);
        return result;
    }
    unsafe {
        let application: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![application, setActivationPolicy:1isize];
        let _: () = msg_send![application, finishLaunching];
        let suite = NSString::from_str(&format!("amspace.fixture.colors.{}", std::process::id()));
        let alloc: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![alloc, initWithSuiteName:&*suite];
        let prefs = Retained::as_ptr(&defaults) as Obj;
        crate::tile_manager::save(prefs, "barBackground", 6); // Historical Gray.
        let target = controller();
        let mut app = App::build(target.clone(), defaults.clone());
        app.sleeping = true;
        app.build_settings_for_screen(App::settings_screen());
        let host = app.settings.as_ref().unwrap().clone();
        let _: () = msg_send![&host, setLevel:3isize];
        let _: () = msg_send![&host, makeKeyAndOrderFront:ptr::null::<AnyObject>()];
        let _: () = msg_send![&host, orderFrontRegardless];
        let nav = app.settings_navigation;
        let root: Obj = msg_send![&host, contentView];
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let page = |index: usize| {
            let indexes: Obj = msg_send![class!(NSIndexSet), indexSetWithIndex:index];
            let _: () = msg_send![nav, selectRowIndexes:indexes, byExtendingSelection:false];
            pump(0.06);
        };
        let click = |tag: isize| -> Result<Obj, String> {
            let control: Obj = msg_send![root, viewWithTag:tag];
            if control.is_null() {
                return Err(format!("Falta el control de color {tag}."));
            }
            let bounds: NSRect = msg_send![control, bounds];
            let point: NSPoint = msg_send![control, convertPoint:NSPoint::new(bounds.size.width / 2., bounds.size.height / 2.), toView:ptr::null::<AnyObject>()];
            let number: isize = msg_send![&host, windowNumber];
            let process: Obj = msg_send![class!(NSProcessInfo), processInfo];
            let uptime: f64 = msg_send![process, systemUptime];
            for kind in [1usize, 2] {
                let event: Option<Retained<AnyObject>> = msg_send![class!(NSEvent), mouseEventWithType:kind, location:point, modifierFlags:0usize, timestamp:uptime, windowNumber:number, context:ptr::null::<AnyObject>(), eventNumber:kind as isize, clickCount:1isize, pressure:if kind == 1 { 1f32 } else { 0f32 }];
                let event = event.ok_or("AppKit no creó el clic local.")?;
                let _: () = msg_send![application, postEvent:&*event, atStart:false];
            }
            pump(0.12);
            Ok(control)
        };
        let result = (|| -> Result<(), String> {
            use settings_colors::{BORDER, CHOICES, CUSTOM, NONE, WIDGET};
            let menu_for = |tag: isize| -> Obj { msg_send![root, viewWithTag:CHOICES + tag] };
            let select = |tag: isize, choice: isize| -> Result<(), String> {
                let menu = menu_for(tag);
                if menu.is_null() || !msg_send![menu, selectItemWithTag:choice] {
                    return Err(format!("Falta el color {choice} del menú {tag}."));
                }
                let action: Sel = msg_send![menu, action];
                let to: Obj = msg_send![menu, target];
                if !msg_send![application, sendAction:action, to:to, from:menu] {
                    return Err("AppKit no entregó la selección de paleta.".into());
                }
                pump(0.06);
                Ok(())
            };
            let panel: Retained<AnyObject> = msg_send![class!(NSColorPanel), sharedColorPanel];
            let initial = APP.with_borrow(|a| a.as_ref().unwrap().rgb);
            let painted_widget = || {
                APP.with_borrow(|a| {
                    let button: Obj = msg_send![&a.as_ref().unwrap().status, button];
                    let layer: Obj = msg_send![button, layer];
                    let cg: *const CgColor = msg_send![layer, backgroundColor];
                    if cg.is_null() {
                        return None;
                    }
                    let ns: Obj = msg_send![class!(NSColor), colorWithCGColor:cg];
                    let rgb: [f64; 3] = [
                        msg_send![ns, redComponent],
                        msg_send![ns, greenComponent],
                        msg_send![ns, blueComponent],
                    ];
                    Some(crate::bar_background::encode(rgb))
                })
            };
            let widget = [18u8, 118, 212].map(|v| f64::from(v) / 255.);
            let accent = [221u8, 76, 35].map(|v| f64::from(v) / 255.);
            let packed = crate::bar_background::encode(widget);
            page(1);
            let historical: isize = msg_send![menu_for(WIDGET), selectedTag];
            if historical != 6 || crate::tile_manager::pref(prefs, "barBackground") != 6 {
                return Err("Abrir Ajustes modificó o no reconoció un color histórico.".into());
            }
            for (index, tag, rgb) in [(1, WIDGET, widget), (2, BORDER, accent)] {
                page(index);
                if msg_send![&panel, isVisible] {
                    return Err(
                        "El editor de color anterior siguió abierto al cambiar de sección.".into(),
                    );
                }
                // The old amber is not systemOrange or the default indigo.
                select(tag, 9)?;
                let amber = [0.94, 0.65, 0.27];
                if msg_send![&panel, isVisible]
                    || (tag == WIDGET
                        && painted_widget() != Some(crate::bar_background::encode(amber)))
                    || (tag == BORDER && APP.with_borrow(|a| a.as_ref().unwrap().rgb) != amber)
                {
                    return Err(format!(
                        "El predefinido naranja del control {tag} no se aplicó."
                    ));
                }
                if tag == BORDER {
                    capture_window(&host, ".cache/settings-colors-presets.png")?;
                }
                let well = click(tag)?;
                let parent: Obj = msg_send![&panel, parentWindow];
                let home: Obj = msg_send![&host, screen];
                let screen: Obj = msg_send![&panel, screen];
                let editor_id: isize = msg_send![&panel, windowNumber];
                let host_id: isize = msg_send![&host, windowNumber];
                if !ptr::eq(parent, Retained::as_ptr(&host))
                    || screen != home
                    || !msg_send![&panel, isVisible]
                    || !msg_send![well, isActive]
                    || msg_send![&panel, showsAlpha]
                    || ws::window_above(editor_id as u32, host_id as u32) != Some(true)
                {
                    return Err(format!(
                        "El clic {tag} no presentó un editor activo junto a Ajustes."
                    ));
                }
                // Change the shared editor, never the well. AppKit must route to
                // the correct owner, including delivery inside a borrowed App.
                with_app(|_| {
                    let _: () = msg_send![&panel, setColor:color(rgb[0], rgb[1], rgb[2], 1.)];
                });
                pump(0.08);
                let saved = APP.with_borrow(|a| a.as_ref().unwrap().rgb);
                let border = if tag == BORDER { accent } else { initial };
                if crate::bar_background::encode(saved) != crate::bar_background::encode(border)
                    || crate::tile_manager::pref(prefs, "barBackground") != packed
                    || painted_widget() != Some(packed)
                {
                    return Err(format!("El editor {tag} no cambió su color en exclusiva."));
                }
            }
            let _: () = msg_send![&host, close];
            if msg_send![&panel, isVisible] {
                return Err("Quedó un editor de color huérfano al cerrar Ajustes.".into());
            }
            let _: () = msg_send![&host, makeKeyAndOrderFront:ptr::null::<AnyObject>()];
            page(1);
            let well = click(WIDGET)?;
            let expected = color(widget[0], widget[1], widget[2], 1.);
            let displayed: Obj = msg_send![well, color];
            if !msg_send![displayed, isEqual:expected] {
                return Err("El widget no recuperó su muestra al volver a abrir Ajustes.".into());
            }
            capture_window(&panel, ".cache/settings-colors.png")?;
            let _: () = msg_send![&panel, setColor:color(0., 0., 0., 1.)];
            pump(0.06);
            if crate::tile_manager::pref(prefs, "barBackground")
                != crate::bar_background::encode([0.; 3])
            {
                return Err("El negro opaco del widget se confundió con «Sin color».".into());
            }
            select(WIDGET, 1)?;
            if crate::tile_manager::pref(prefs, "barBackground") != 1 {
                return Err("El azul histórico perdió su identificador de preferencia.".into());
            }
            select(WIDGET, CUSTOM)?;
            let previous: isize = msg_send![menu_for(WIDGET), selectedTag];
            let visible: bool = msg_send![&panel, isVisible];
            let stored = crate::tile_manager::pref(prefs, "barBackground");
            if !visible || previous != 1 || stored != 1 {
                return Err(format!(
                    "Personalizado tras azul: editor visible={visible}, selección={previous}, preferencia={stored}; se esperaba true/1/1."
                ));
            }
            select(WIDGET, NONE)?;
            let saved = ["red", "green", "blue"].map(|k| super::number(prefs, k));
            if crate::tile_manager::pref(prefs, "barBackground") != 0
                || painted_widget().is_some()
                || crate::bar_background::encode(saved) != crate::bar_background::encode(accent)
                || msg_send![&panel, isVisible]
            {
                return Err(
                    "Sin color no restauró la transparencia de forma independiente.".into(),
                );
            }
            println!(
                "PASS: paleta compartida, naranja histórico, índices heredados, Personalizado, clic en ambos selectores, colores independientes, reapertura y transparencia."
            );
            Ok(())
        })();
        let _: () = msg_send![&host, close];
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        if let Some(app) = APP.with(|cell| cell.borrow_mut().take()) {
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        let standard: Obj = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let _: () = msg_send![standard, removePersistentDomainForName:&*NSString::from_str(name)];
        result
    }
}

/// Reproduce the hidden Space case without moving the user's desktop or input.
/// On systems without the hidden-window bridge, leave the diagnostic
/// panel on a neighbouring desktop and return before testing the menu.
/// A separate flag is mandatory: the ordinary check never navigates.
fn park_settings_by_switching(panel: Obj, source: u64, destination: u64) -> Result<(), String> {
    let visit = |target| -> Result<(), String> {
        let mut switch = space_switch::Switch::start(target)?;
        while matches!(switch.step()?, space_switch::Progress::Waiting) {
            pump(0.02);
        }
        Ok(())
    };
    if crate::focus::secure_input() || crate::tile_mouse::primary_button_down() {
        return Err("La prueba necesita el escritorio libre.".into());
    }
    let away = visit(destination);
    if spaces::visible_desktops()
        .iter()
        .any(|&(_, id)| id == destination)
    {
        if away.is_ok() {
            unsafe {
                let _: () = msg_send![panel, orderOut:ptr::null::<AnyObject>()];
                let _: () = msg_send![panel, makeKeyAndOrderFront:ptr::null::<AnyObject>()];
                let _: () = msg_send![panel, orderFrontRegardless];
            }
            pump(0.18);
        }
        visit(source)?;
        pump(0.15);
    }
    away
}

pub(crate) fn check_settings_space() -> Result<(), String> {
    unsafe {
        let application: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![application, setActivationPolicy:1isize];
        let _: () = msg_send![application, finishLaunching];
        let name = NSString::from_str(&format!("amspace.ui.settings.{}", std::process::id()));
        let defaults: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![defaults, initWithSuiteName:&*name];
        let target = controller();
        let mut app = App::build(target.clone(), defaults.clone());
        app.border_enabled = false;
        app.sleeping = true;
        app.build_settings_for_screen(App::settings_screen());
        let panel = app.settings.as_ref().unwrap().clone();
        let button: Obj = msg_send![&app.status, button];
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let result = (|| {
            let active = spaces::visible_desktops();
            let check_active = || -> Result<(), String> {
                if spaces::visible_desktops() != active {
                    return Err("Se modificó el escritorio visible durante la reapertura.".into());
                }
                Ok(())
            };
            let foreground = || {
                let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
                let app: Obj = msg_send![workspace, frontmostApplication];
                let pid: i32 = msg_send![app, processIdentifier];
                pid
            };
            let front = foreground();
            let show = |control_click: bool, choose_settings: bool| -> Result<(), String> {
                // Deliver only in-process AppKit input; never navigate the user's Spaces.
                let kind = if control_click { 2usize } else { 4 };
                let flags = if control_click { 1usize << 18 } else { 0 };
                let click: Option<Retained<AnyObject>> = msg_send![class!(NSEvent),
                    mouseEventWithType:kind, location:NSPoint::ZERO, modifierFlags:flags,
                    timestamp:0f64, windowNumber:0isize, context:ptr::null::<AnyObject>(),
                    eventNumber:0isize, clickCount:1isize, pressure:0f32];
                let event = click.ok_or("No se pudo crear el clic contextual local.")?;
                let _: () = msg_send![application, postEvent:&*event, atStart:true];
                let now: Obj = msg_send![class!(NSDate), date];
                let event: Obj = msg_send![application, nextEventMatchingMask:1usize<<kind, untilDate:now, inMode:objc2_foundation::NSDefaultRunLoopMode, dequeue:true];
                let current: Obj = msg_send![application, currentEvent];
                if event.is_null() || event != current {
                    return Err("AppKit no entregó el clic contextual local.".into());
                }
                let panel_was_visible: bool = msg_send![&panel, isVisible];
                let panel = panel.clone();
                let target = target.clone();
                let tracked = std::rc::Rc::new(Cell::new(None));
                let tracked_in_menu = tracked.clone();
                let click_target = target.clone();
                let on_tracking = block2::RcBlock::new(move |notification: Obj| {
                    let menu: Retained<AnyObject> = msg_send![notification, object];
                    let index = |action: Sel| -> isize {
                        msg_send![&menu, indexOfItemWithTarget:&*click_target, andAction:action]
                    };
                    let settings = index(sel!(settings:));
                    if settings < 0 {
                        return;
                    }
                    let icons = index(sel!(setDesktopIcons:));
                    let widgets = index(sel!(setDesktopWidgets:));
                    let updates = index(sel!(checkUpdates:));
                    let quit = index(sel!(quit:));
                    let desktop = index(sel!(selectDesktop:));
                    let commands_ok = updates > settings
                        && quit > settings
                        && desktop < 0
                        && (!crate::desktop_icons::supported()
                            || (icons >= 0 && icons < widgets && widgets < settings));
                    let timer = block2::RcBlock::new({
                        let tracked = tracked_in_menu.clone();
                        let panel = panel.clone();
                        move |_: Obj| {
                            let visible: bool = msg_send![&panel, isVisible];
                            let valid = commands_ok && visible == panel_was_visible;
                            tracked.set(Some((
                                valid, icons, widgets, settings, updates, quit, desktop, visible,
                            )));
                            let _: () = msg_send![&menu, cancelTrackingWithoutAnimation];
                            if choose_settings && valid {
                                let _: () = msg_send![&menu, performActionForItemAtIndex:settings];
                            }
                        }
                    });
                    let timer: Retained<AnyObject> = msg_send![class!(NSTimer),
                        timerWithTimeInterval:0.03f64, repeats:false, block:&*timer];
                    let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
                    add_common_timer(run, &timer);
                });
                let center: Obj = msg_send![class!(NSNotificationCenter), defaultCenter];
                let observer: Retained<AnyObject> = msg_send![center, addObserverForName:ns_string!("NSMenuDidBeginTrackingNotification"),
                    object:ptr::null::<AnyObject>(), queue:ptr::null::<AnyObject>(), usingBlock:&*on_tracking];
                let action: Sel = msg_send![button, action];
                let delivered: bool =
                    msg_send![application, sendAction:action, to:&*target, from:button];
                if delivered {
                    pump(0.15);
                }
                let _: () = msg_send![center, removeObserver:&*observer];
                if !delivered || !tracked.get().is_some_and(|result| result.0) {
                    return Err(format!(
                        "Menú contextual (Control-clic={control_click}, Ajustes={choose_settings}): \
                         entrega={delivered}, seguimiento (válido, iconos, widgets, ajustes, \
                         actualizar, salir, escritorio, panel visible)={:?}",
                        tracked.get(),
                    ));
                }
                check_active()?;
                if foreground() != front {
                    return Err("El menú contextual activó otra aplicación.".into());
                }
                Ok(())
            };
            let border = APP.with(|cell| cell.borrow().as_ref().unwrap().border.clone());
            let _: () = msg_send![&border, orderFrontRegardless];
            show(false, false)?;
            if msg_send![&panel, isVisible] {
                return Err("Cerrar el menú sin elegir nada abrió Ajustes.".into());
            }
            show(false, true)?;
            if msg_send![&border, isVisible] {
                return Err("El borde externo siguió visible al abrir Ajustes.".into());
            }
            let id: isize = msg_send![&panel, windowNumber];
            let id = u32::try_from(id).map_err(|_| "Ajustes no obtuvo ventana nativa.")?;
            if let Some(other) = ws::front_window(front)
                && ws::window_above(id, other.id) != Some(true)
            {
                return Err("Ajustes quedó detrás de la ventana activa.".into());
            }
            let source = spaces::window_space(id).ok_or("Ajustes no obtuvo un Space inicial.")?;
            let switching = std::env::args().any(|arg| arg == "--switch-fixture");
            let destination = spaces::settings_desktops()
                .iter()
                .find(|desktop| {
                    !active.iter().any(|(_, space)| *space == desktop.id)
                        && (!switching
                            || [true, false]
                                .into_iter()
                                .any(|right| spaces::neighbor(source, right) == Some(desktop.id)))
                        && spaces::destination(desktop.id)
                            .is_some_and(|target| target.current == source)
                })
                .map(|desktop| desktop.id)
                .ok_or("Se necesita un segundo escritorio en el monitor del puntero.")?;
            if switching {
                park_settings_by_switching(Retained::as_ptr(&panel) as Obj, source, destination)?;
                check_active()?;
            } else if !crate::window_move::space_moves_available() {
                return Err("El puente de traslado no está disponible. Con el escritorio libre, añade --switch-fixture para visitar un escritorio contiguo y volver.".into());
            } else if !crate::window_move::park_diagnostic_fixture(
                std::process::id() as i32,
                id,
                destination,
            ) {
                return Err("No se pudo enviar el panel desechable al escritorio oculto.".into());
            }
            let await_space = |expected| -> Result<(), String> {
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    check_active()?;
                    if spaces::window_space(id) == Some(expected) {
                        return Ok(());
                    }
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "Space nativo de Ajustes: esperado {expected}, observado {:?}.",
                            spaces::window_space(id)
                        ));
                    }
                    pump(0.02);
                }
            };
            await_space(destination)?;
            let on_active: bool = msg_send![&panel, isOnActiveSpace];
            if on_active {
                return Err("El fixture no quedó oculto en el Space de origen.".into());
            }
            show(true, true)?;
            await_space(source)?;
            let key: bool = msg_send![&panel, isKeyWindow];
            let on_active: bool = msg_send![&panel, isOnActiveSpace];
            if !key || !on_active || foreground() != front {
                return Err("Ajustes no recibió el teclado local o activó otra aplicación.".into());
            }
            // The same window and its page survive a normal close/reopen.
            let tabs = APP.with(|cell| cell.borrow().as_ref().unwrap().tabs);
            let _: () = msg_send![tabs, selectTabViewItemAtIndex:3usize];
            let _: () = msg_send![&panel, close];
            show(false, true)?;
            await_space(source)?;
            let selected: Obj = msg_send![tabs, selectedTabViewItem];
            let index: isize = msg_send![tabs, indexOfTabViewItem:selected];
            let visible: bool = msg_send![&panel, isVisible];
            if index != 3 || !visible || foreground() != front {
                return Err("Reabrir Ajustes no conservó el panel y su pestaña.".into());
            }
            println!(
                "PASS: right-click and Control-click tracked the native menu. Reopening Settings brought the panel back from a hidden Space without changing desktops or activating AMSpace."
            );
            Ok(())
        })();
        let _: () = msg_send![&panel, orderOut:ptr::null::<AnyObject>()];
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        if let Some(mut app) = APP.with(|cell| cell.borrow_mut().take()) {
            if let Some(timer) = app.settings_timer.take() {
                let _: () = msg_send![&timer, invalidate];
            }
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*name];
        result
    }
}

pub(crate) fn check_deferred_callbacks() -> Result<(), String> {
    if APP.with(|cell| cell.borrow().is_some()) {
        return Err("El diagnóstico de entregas requiere una instancia de prueba aislada.".into());
    }
    unsafe {
        let suite = NSString::from_str(&format!("amspace.ui.delivery.{}", std::process::id()));
        let defaults: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![defaults, initWithSuiteName:&*suite];
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        let target = controller();
        let target_ptr = Retained::as_ptr(&target) as Obj;
        let mut app = App::build(target.clone(), defaults.clone());
        // Use the isolated suite and a fixed snapshot. No desktop switch
        // or external application is needed to exercise symbol attachments.
        let snapshot = |active, ids| spaces::Snapshot {
            title: "1".into(),
            detail: "Fixture".into(),
            desktops: ids,
            active: Some(active),
        };
        let _: () = msg_send![&defaults, setInteger:2isize, forKey:ns_string!("spaceStyle")];
        if !app.apply_space_snapshot(snapshot(0, vec![71, 72]), false)
            || (0..1000).any(|_| app.apply_space_snapshot(snapshot(0, vec![71, 72]), false))
            || !app.apply_space_snapshot(snapshot(1, vec![71, 72]), false)
            || !app.apply_space_snapshot(snapshot(1, vec![72, 71]), false)
        {
            return Err(
                "La barra no distinguió una activación repetida de un cambio de escritorio.".into(),
            );
        }
        let _: () = msg_send![&defaults, setInteger:4isize, forKey:ns_string!("spaceIcon.71")];
        if !app.apply_space_snapshot(snapshot(1, vec![72, 71]), false) {
            return Err("La barra no reflejó el cambio de icono.".into());
        }
        for key in ["spaceIcon.71", "spaceStyle"] {
            let _: () = msg_send![&defaults, removeObjectForKey:&*NSString::from_str(key)];
        }
        println!(
            "PASS: 1.000 activaciones idénticas sin reconstruir el indicador; cambio de selección, orden e icono detectados."
        );
        // Only our disposable target is ordered. A stale tracked frame must
        // neither position the border nor keep it visible after orderOut.
        let fixture = window(rect(120., 160., 260., 180.), 128);
        let _: () = msg_send![&fixture, setLevel:3isize];
        let _: () = msg_send![&fixture, setHidesOnDeactivate:false];
        let _: () = msg_send![&fixture, orderFrontRegardless];
        pump(0.06);
        let id: isize = msg_send![&fixture, windowNumber];
        app.tracked = Some(ws::Window {
            id: id as u32,
            frame: NSRect::ZERO,
            radius: 8.,
        });
        app.update_border_geometry();
        let visible: bool = msg_send![&app.border, isVisible];
        let actual: NSRect = msg_send![&app.border, frame];
        let expected: NSRect = msg_send![&fixture, frame];
        let _: () = msg_send![&fixture, orderOut:ptr::null::<AnyObject>()];
        pump(0.06);
        app.update_border_geometry();
        let stale: bool = msg_send![&app.border, isVisible];
        if !visible || actual != expected || stale {
            return Err(format!(
                "Border fixture: visible={visible} frame={actual:?} expected={expected:?} stale={stale}"
            ));
        }
        app.tracked = None;
        app.border_enabled = false;
        app.flash_enabled = true;
        app.sleeping = true;
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let result = (|| -> Result<(), String> {
            tiling_delivery::check_clock(target_ptr)?;
            motion_delivery::check_display_clock()?;
            let mut survived = false;
            with_app(|_| {
                mouse_delivery::enqueue(
                    target_ptr,
                    true,
                    NSPoint::new(100., 42.),
                    None,
                    crate::interaction_trace::begin(crate::interaction_trace::Source::Press, None),
                );
                mouse_delivery::enqueue(
                    target_ptr,
                    false,
                    NSPoint::new(800., 42.),
                    None,
                    crate::interaction_trace::begin(
                        crate::interaction_trace::Source::Release,
                        None,
                    ),
                );
                pump(0.08);
                survived =
                    mouse_delivery::pending_count() == 2 && PARKED_INPUT.get() == PARKED_MOUSE;
            });
            if !survived || PARKED_INPUT.get() != 0 {
                return Err("Las fronteras no esperaron a la salida de la reentrada.".into());
            }
            pump(0.035);
            if mouse_delivery::pending_count() != 0 {
                return Err("Deferred mouse boundaries did not drain after AX reentry.".into());
            }
            println!(
                "PASS: fronteras de ratón retenidas durante la reentrada y cola vacía al salir."
            );
            mouse_delivery::check_expired_boundary_wake(target_ptr)?;
            // Overflow must trace the lost press/release pairs as well as
            // the incoming release. No fixture owns a live gesture.
            with_app(|_| {
                for i in 0..9 {
                    let down = i < 8 && i % 2 == 0;
                    let source = if down {
                        crate::interaction_trace::Source::Press
                    } else {
                        crate::interaction_trace::Source::Release
                    };
                    mouse_delivery::enqueue(
                        target_ptr,
                        down,
                        NSPoint::ZERO,
                        None,
                        crate::interaction_trace::begin(source, None),
                    );
                }
            });
            pump(0.02);
            // Detached: no action in this fixture can activate or close a window.
            let button = alloc_view(class!(NSButton), NSRect::ZERO);
            let sender = Retained::as_ptr(&button) as Obj;
            let mut parked = false;
            with_app(|_| {
                tab_delivery::enqueue(
                    target_ptr,
                    sender,
                    tab_delivery::Action::Drag {
                        state: 1,
                        location: NSPoint::ZERO,
                        independent: false,
                    },
                );
                pump(0.38);
                tab_delivery::enqueue(target_ptr, sender, tab_delivery::Action::Close);
                parked = tab_delivery::pending_count() == 2 && PARKED_INPUT.get() == PARKED_TAB;
            });
            pump(0.035);
            if !parked || PARKED_INPUT.get() != 0 || tab_delivery::pending_count() != 0 {
                return Err("Una pestaña caducada no se canceló al salir de la reentrada.".into());
            }
            println!(
                "PASS: ratón y pestañas esperan el fin de la reentrada sin reintentar; la edad se comprueba al salir."
            );
            // A completed pan must not depend on another turn after AX returns.
            // Cover both a selector that already ran and one still awaiting delivery.
            for nested_turn in [true, false] {
                with_app(|_| {
                    for state in [1, 2, 3] {
                        tab_delivery::enqueue(
                            target_ptr,
                            sender,
                            tab_delivery::Action::Drag {
                                state,
                                location: NSPoint::ZERO,
                                independent: false,
                            },
                        );
                    }
                    if nested_turn {
                        pump(0.025);
                    }
                    parked = tab_delivery::pending_count() == 3;
                });
                if !parked || tab_delivery::pending_count() != 0 || PARKED_INPUT.get() != 0 {
                    return Err(format!(
                        "Pan pendiente al devolver la UI (turno anidado={nested_turn}, cola={}, aparcado={}).",
                        tab_delivery::pending_count(),
                        PARKED_INPUT.get()
                    ));
                }
            }
            println!("PASS: pan completo entregado al devolver la UI con y sin turno anidado.");
            tab_delivery::check_visual_fallback(target_ptr, sender)?;
            check_permission_recovery(target_ptr, &defaults)?;
            check_power_reentry(target_ptr, &defaults)?;
            // Use the real monitor/timer lifecycle, but never ask AX to focus
            // a personal window: the probe is parked before its first tick.
            with_app(|app| {
                app.start_hover_timer();
                app.park_hover();
            });
            if !APP.with_borrow(|a| {
                a.as_ref()
                    .is_some_and(|a| a.hover_wake.is_some() && a.hover_timer.is_none())
            }) {
                return Err("El foco en reposo dejó activo su reloj.".into());
            }
            resume_hover(target_ptr, sel!(resumeHover:), ptr::null_mut());
            let resumed = APP.with_borrow_mut(|a| {
                let a = a.as_mut().unwrap();
                let resumed = a.hover_timer.is_some() && a.hover_wake.is_none();
                a.hover_enabled = false;
                a.configure_hover();
                resumed
            });
            if !resumed {
                return Err("La entrega del puntero no reanudó el foco.".into());
            }
            APP.with(|cell| {
                let mut borrowed = cell.borrow_mut();
                let app = borrowed.as_mut().unwrap();
                app.desktop_preview.pending = Some((1, NSRect::ZERO));
                space_changed(target_ptr, sel!(spaceChanged:), ptr::null_mut());
                pump(0.025);
            });
            pump(0.035);
            if APP.with(|cell| {
                let borrowed = cell.borrow();
                borrowed.as_ref().unwrap().desktop_preview.pending.is_some()
            }) {
                return Err(
                    "La preview del escritorio anterior sobrevivió al cambio de Space.".into(),
                );
            }
            APP.with(|cell| {
                let mut borrowed = cell.borrow_mut();
                borrowed.as_mut().unwrap().screen_configuration.clear();
                screens_changed(target_ptr, sel!(screensChanged:), ptr::null_mut());
                pump(0.025);
            });
            pump(0.035);
            let actual = screen_configuration();
            if actual.is_empty()
                || APP.with(|cell| cell.borrow().as_ref().unwrap().screen_configuration != actual)
            {
                return Err(
                    "No se recuperó la topología de pantallas tras la reentrada AX.".into(),
                );
            }
            println!(
                "Topology callbacks: stale preview dismissed and screen configuration refreshed after nested delivery."
            );
            APP.with(|cell| {
                let mut borrowed = cell.borrow_mut();
                borrowed.as_mut().unwrap().sleeping = false;
                crate::desktop_mode::update(crate::desktop_mode::Mode::Desktop);
                pump(0.025);
            });
            pump(0.035);
            if APP.with(|cell| cell.borrow().as_ref().unwrap().presentation_timer.is_none()) {
                return Err(
                    "La entrada a Mostrar escritorio se perdió durante reentrada AX.".into(),
                );
            }
            APP.with(|cell| {
                let mut borrowed = cell.borrow_mut();
                // Never resume a real tiler/hover monitor in this isolated UI.
                borrowed.as_mut().unwrap().sleeping = true;
                crate::desktop_mode::update(crate::desktop_mode::Mode::Normal);
                pump(0.025);
            });
            pump(0.035);
            if APP.with(|cell| cell.borrow().as_ref().unwrap().presentation_timer.is_some()) {
                return Err("La salida de Mostrar escritorio dejó un reloj activo.".into());
            }
            APP.with(|cell| {
                let _borrowed = cell.borrow_mut();
                crate::desktop_mode::update(crate::desktop_mode::Mode::Desktop);
                pump(0.025);
                crate::desktop_mode::update(crate::desktop_mode::Mode::Normal);
            });
            pump(0.035);
            if APP.with(|cell| cell.borrow().as_ref().unwrap().presentation_timer.is_some()) {
                return Err(
                    "Una transición de presentación obsoleta se entregó tras la salida.".into(),
                );
            }
            println!(
                "Presentation delivery: entry/exit survive AX reentry; stale transitions do not restart the presentation clock."
            );
            let started = Instant::now();
            for _ in 0..16 {
                APP.with(|cell| {
                    let mut borrowed = cell.borrow_mut();
                    let app = borrowed.as_mut().unwrap();
                    app.flash_desktop(None);
                    app.settle_queued = true;
                    app.focus_target = Some((0, 1, Instant::now() - Duration::from_millis(500)));
                    let visible = app
                        .flash_panel
                        .as_ref()
                        .is_some_and(|panel| msg_send![&**panel, isVisible]);
                    assert!(visible, "A fresh confirmation must become visible again");
                    for _ in 0..250 {
                        settle(target_ptr, sel!(settle:), ptr::null_mut());
                        hide_flash(target_ptr, sel!(hideFlash:), ptr::null_mut());
                        ws::queue_accessibility_event(true);
                    }
                    // A nested AppKit loop fires the real deferred selectors
                    // while App is still borrowed, just as a synchronous AX call can.
                    pump(0.025);
                });
                pump(0.035);
                let (settle_pending, focus_pending, hidden) = APP.with(|cell| {
                    let borrowed = cell.borrow();
                    let app = borrowed.as_ref().unwrap();
                    let hidden = app.flash_panel.as_ref().is_some_and(|panel| {
                        let visible: bool = msg_send![&**panel, isVisible];
                        !visible
                    });
                    (app.settle_queued, app.focus_target.is_some(), hidden)
                });
                if settle_pending || focus_pending || !hidden {
                    return Err(format!(
                        "Entrega AX reentrante: settle pendiente={settle_pending}, foco pendiente={focus_pending}, confirmación oculta={hidden}."
                    ));
                }
            }
            println!(
                "UI delivery: 12000 callbacks in 16 reentrant bursts, focus refreshed and flash hidden; {:.3} s",
                started.elapsed().as_secs_f64()
            );

            let (height, _) = settings_tile_geometry(560.);
            let panel = window(rect(100., 200., 560., height), 128);
            let background: Obj = msg_send![class!(NSColor), windowBackgroundColor];
            let _: () = msg_send![&*panel, setBackgroundColor:background];
            let view: Obj = msg_send![&*panel, contentView];
            with_app(|app| app.build_tile_page(view, target_ptr));
            let toggle: Obj = msg_send![view, viewWithTag:68isize];
            if toggle.is_null() {
                return Err("No aparece el ajuste de la zona superior.".into());
            }
            let initial: isize = msg_send![toggle, state];
            if initial != 1 {
                return Err("La zona superior no comienza activada en preferencias nuevas.".into());
            }
            for state in [0isize, 1] {
                let _: () = msg_send![toggle, setState:state];
                let sent: bool = msg_send![toggle, sendAction:sel!(change:), to:target_ptr];
                if !sent
                    || crate::tile_manager::pref(Retained::as_ptr(&defaults) as Obj, "tile.shake")
                        != state
                {
                    return Err("El ajuste de la zona superior no guarda el estado elegido.".into());
                }
                if APP.with(|cell| cell.borrow().as_ref().unwrap().tile_clock.armed()) {
                    return Err(
                        "Cambiar un ajuste arrancó el temporizador con Mosaico desactivado.".into(),
                    );
                }
            }
            let live: Obj = msg_send![view, viewWithTag:69isize];
            let preview: Obj = msg_send![view, viewWithTag:61isize];
            if live.is_null() || preview.is_null() {
                return Err("No aparecen los controles independientes de guía y ventanas.".into());
            }
            let preview_state: isize = msg_send![preview, state];
            for state in [1isize, 0] {
                let _: () = msg_send![live, setState:state];
                let sent: bool = msg_send![live, sendAction:sel!(change:), to:target_ptr];
                let guide: isize = msg_send![preview, state];
                if !sent
                    || crate::tile_manager::pref(
                        Retained::as_ptr(&defaults) as Obj,
                        "tile.resize.live",
                    ) != state
                    || guide != preview_state
                    || APP.with(|c| c.borrow().as_ref().unwrap().tile_clock.armed())
                {
                    return Err(
                        "El modo en vivo cambió la guía, arrancó el reloj o no se guardó.".into(),
                    );
                }
            }
            let magnet: Obj = msg_send![view, viewWithTag:70isize];
            let initial: isize = if magnet.is_null() {
                0
            } else {
                msg_send![magnet, state]
            };
            if initial != 1 {
                return Err("Bordes magnéticos no aparece activado por omisión.".into());
            }
            for state in [0isize, 1] {
                let _: () = msg_send![magnet, setState:state];
                let sent: bool = msg_send![magnet, sendAction:sel!(change:), to:target_ptr];
                let guide: isize = msg_send![preview, state];
                let adjust: isize = msg_send![live, state];
                if !sent
                    || crate::tile_manager::pref_or(
                        Retained::as_ptr(&defaults) as Obj,
                        crate::tile_manager::MAGNET_PREF,
                        1,
                    ) != state
                    || guide != preview_state
                    || adjust != 0
                    || APP.with(|c| c.borrow().as_ref().unwrap().tile_clock.armed())
                {
                    return Err(
                        "El imán no se guardó o afectó a otra opción de redimensionado.".into(),
                    );
                }
            }
            println!(
                "PASS: Bordes magnéticos activo por omisión; apagado y reactivado en Ajustes AppKit sin arrancar el reloj."
            );
            let _: () = msg_send![&*panel, orderFrontRegardless];
            pump(0.06);
            let capture = capture_window(&panel, ".cache/float-drop-settings.png");
            let inspect: Obj = msg_send![view, viewWithTag:122isize];
            if inspect.is_null() {
                return Err("Falta el diagnóstico por ventana.".into());
            }
            // The settings document above is intentionally taller than a laptop
            // screen. Attach the sheet to a normally sized, owned host.
            let host = window(rect(0., 0., 520., 350.), 1 | 128);
            let _: () = msg_send![&host, center];
            let _: () = msg_send![&host, orderFrontRegardless];
            let previous =
                APP.with_borrow_mut(|a| a.as_mut().unwrap().settings.replace(host.clone()));
            let _: () = msg_send![inspect, performClick:ptr::null::<AnyObject>()];
            pump(0.32);
            let sheet: Obj = msg_send![&host, attachedSheet];
            if sheet.is_null() {
                return Err("El diagnóstico de ventana no abrió su hoja nativa.".into());
            }
            let content: Obj = msg_send![sheet, contentView];
            let proof = capture_view(content, ns_string!(".cache/window-diagnosis.png"));
            let _: () = msg_send![&host, endSheet:sheet, returnCode:1000isize];
            let _: () = msg_send![&host, orderOut:ptr::null::<AnyObject>()];
            APP.with_borrow_mut(|a| a.as_mut().unwrap().settings = previous);
            proof?;
            let _: () = msg_send![&*panel, orderOut:ptr::null::<AnyObject>()];
            capture?;
            println!(
                "Float drop setting: default enabled, disable/enable persisted in isolated suite; native Mosaic page rendered"
            );
            let open: Obj = msg_send![view, viewWithTag:130isize];
            if open.is_null() {
                return Err("Falta la entrada de escenas en Mosaico.".into());
            }
            let _: () = msg_send![open, performClick:ptr::null::<AnyObject>()];
            let scene = APP
                .with(|cell| {
                    cell.borrow()
                        .as_ref()?
                        .scenes
                        .as_ref()
                        .map(|p| p.window.clone())
                })
                .ok_or("El botón de escenas no abrió su panel.")?;
            let content: Obj = msg_send![&scene, contentView];
            let apply: Obj = msg_send![content, viewWithTag:135isize];
            if apply.is_null() || msg_send![apply, isEnabled] {
                return Err("Aplicar debe estar desactivado sin ventanas revisadas.".into());
            }
            pump(0.06);
            let capture = capture_window(&scene, ".cache/work-scenes.png");
            let _: () = msg_send![&scene, orderOut:ptr::null::<AnyObject>()];
            capture?;
            check_full_picker(Retained::as_ptr(&defaults) as Obj)?;
            Ok(())
        })();
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        crate::desktop_mode::update(crate::desktop_mode::Mode::Normal);
        mouse_delivery::clear(target_ptr);
        if let Some(mut app) = APP.with(|cell| cell.borrow_mut().take()) {
            app.stop_permission_watch();
            app.suspend_tile_sources();
            app.hide_flash();
            if let Some(timer) = app.presentation_timer.take() {
                let _: () = msg_send![&timer, invalidate];
            }
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&*defaults, removePersistentDomainForName:&*suite];
        result
    }
}

fn check_permission_recovery(target: Obj, defaults: &AnyObject) -> Result<(), String> {
    if !ax::trusted() {
        println!(
            "SKIP permission recovery: this diagnostic process has no Accessibility grant; TCC was not changed."
        );
        return Ok(());
    }
    unsafe {
        let _: () = msg_send![defaults, setBool:true, forKey:ns_string!("tile.enabled")];
        APP.with(|cell| -> Result<(), String> {
            let mut borrowed = cell.borrow_mut();
            let app = borrowed.as_mut().unwrap();
            app.sleeping = false;
            app.hover_enabled = false;
            app.permission_trusted = false;
            app.permission_deadline = Some(Instant::now() + Duration::from_secs(300));
            if !app.refresh_permission()
                || !app.permission_trusted
                || app.permission_deadline.is_some()
                || !app.tile_active
                || !app.tile_clock.armed()
                || app.tile_mouse.is_none()
            {
                return Err(
                    "Conceder AX no arrancó el motor/monitor sin actividad de ventanas.".into(),
                );
            }
            println!("Mouse stream: {}", app.tile_mouse.as_ref().unwrap().label());
            // Never run global reconciliation: cancel both the first-cycle
            // selector and clock before yielding this borrowed main-thread turn.
            app.tiling_paused = true;
            app.configure_tiling();
            if app.tile_active || app.tile_clock.armed() || app.tile_mouse.is_some() {
                return Err("Pausar tras conceder AX dejó el motor activo.".into());
            }
            app.permission_trusted = false;
            app.permission_deadline = Some(Instant::now() + Duration::from_secs(300));
            permission_changed(target, sel!(permissionChanged:), ptr::null_mut());
            pump(0.025);
            if app.permission_trusted {
                return Err("El callback de permisos atravesó un préstamo de APP.".into());
            }
            Ok(())
        })?;
        pump(0.035);
        APP.with(|cell| -> Result<(), String> {
            let mut borrowed = cell.borrow_mut();
            let app = borrowed.as_mut().unwrap();
            if !app.permission_trusted
                || app.permission_deadline.is_some()
                || app.tile_active
                || app.tile_clock.armed()
                || app.tile_mouse.is_some()
            {
                return Err("La entrega AX reentrante se perdió o ignoró la pausa.".into());
            }
            let _: () = msg_send![defaults, setBool:false, forKey:ns_string!("tile.enabled")];
            app.tiling_paused = false;
            app.permission_trusted = false;
            app.refresh_permission();
            if app.tile_active || app.tile_clock.armed() || app.tile_mouse.is_some() {
                return Err("Conceder AX activó Mosaico con su preferencia apagada.".into());
            }
            app.permission_deadline = Some(Instant::now() - Duration::from_secs(1));
            Ok(())
        })?;
        permission_tick(target, sel!(permissionTick:), ptr::null_mut());
        if APP.with(|cell| {
            cell.borrow()
                .as_ref()
                .unwrap()
                .permission_deadline
                .is_some()
        }) {
            return Err("El seguimiento temporal de permisos sobrevivió a su plazo.".into());
        }
        APP.with(|cell| {
            cell.borrow_mut().as_mut().unwrap().permission_deadline =
                Some(Instant::now() + Duration::from_secs(300));
        });
        sleep(target, sel!(sleep:), ptr::null_mut());
        if APP.with(|cell| {
            cell.borrow()
                .as_ref()
                .unwrap()
                .permission_deadline
                .is_some()
        }) {
            return Err("Dormir dejó pendiente el seguimiento de permisos.".into());
        }
    }
    println!(
        "Permission recovery: real AX authority with stale unauthorized cache starts clock/monitor without window activity; deferred delivery, pause/off, expiry and sleep checked. No TCC reset and no global placement tick executed."
    );
    Ok(())
}

fn check_power_reentry(target: Obj, defaults: &AnyObject) -> Result<(), String> {
    unsafe {
        let _: () = msg_send![defaults, setBool:false, forKey:ns_string!("tile.enabled")];
    }
    let make_switch = || -> Result<_, String> {
        if ax::trusted()
            && let Some((_, space)) = spaces::visible_desktops().first()
        {
            return space_switch::Switch::start(*space)
                .map(Some)
                .map_err(str::to_owned);
        }
        Ok(None)
    };
    let switch = make_switch()?;
    let had_switch = switch.is_some();
    APP.with(|cell| -> Result<(), String> {
        let mut borrowed = cell.borrow_mut();
        let app = borrowed.as_mut().unwrap();
        app.sleeping = false;
        app.hover_enabled = false;
        app.switching = switch;
        sleep(target, sel!(sleep:), ptr::null_mut());
        pump(0.025);
        if app.sleeping {
            return Err("Dormir atravesó el préstamo de APP durante reentrada AX.".into());
        }
        Ok(())
    })?;
    pump(0.035);
    APP.with(|cell| -> Result<(), String> {
        let mut borrowed = cell.borrow_mut();
        let app = borrowed.as_mut().unwrap();
        if !app.sleeping
            || app.switching.is_some()
            || app.pending_focus.is_some()
            || app.tile_active
            || app.tile_clock.armed()
            || app.hover_timer.is_some()
        {
            return Err("Dormir se perdió o dejó acciones/relojes anteriores activos.".into());
        }
        wake(target, sel!(wake:), ptr::null_mut());
        pump(0.025);
        if !app.sleeping {
            return Err("Despertar atravesó el préstamo de APP durante reentrada AX.".into());
        }
        Ok(())
    })?;
    pump(0.035);
    APP.with(|cell| -> Result<(), String> {
        let borrowed = cell.borrow();
        let app = borrowed.as_ref().unwrap();
        if app.sleeping
            || app.switching.is_some()
            || app.pending_focus.is_some()
            || app.tile_active
            || app.tile_clock.armed()
            || app.hover_timer.is_some()
        {
            return Err(
                "Despertar se perdió, reanudó una acción vieja o activó funciones deshabilitadas."
                    .into(),
            );
        }
        Ok(())
    })?;
    // A newer notification can arrive after APP is released but before
    // the older notification's 10 ms retry runs.
    let switch = make_switch()?;
    with_app(|app| app.switching = switch);
    for last_sleep in [false, true] {
        APP.with(|cell| {
            let _borrowed = cell.borrow_mut();
            if last_sleep {
                wake(target, sel!(wake:), ptr::null_mut());
            } else {
                sleep(target, sel!(sleep:), ptr::null_mut());
            }
        });
        if last_sleep {
            sleep(target, sel!(sleep:), ptr::null_mut());
        } else {
            wake(target, sel!(wake:), ptr::null_mut());
        }
        pump(0.035);
        let applied = APP.with(|cell| {
            let borrowed = cell.borrow();
            let app = borrowed.as_ref().unwrap();
            app.sleeping == last_sleep && app.switching.is_none()
        });
        if !applied {
            return Err("Orden de energía incorrecto o navegación antigua sin cancelar.".into());
        }
    }
    println!(
        "Power callbacks: local sleep/wake survive AX reentry; old navigation cancelled={had_switch}; disabled tiling/hover stay off. No physical sleep, Space switch or global input."
    );
    if !had_switch {
        println!(
            "SKIP in-flight Space cancellation: no Accessibility grant or normal native desktop available."
        );
    }
    Ok(())
}

pub(crate) fn check_tab_focus_click(
    manager: &mut crate::tile_manager::Manager,
    pid: i32,
    previous: u32,
    chosen: u32,
) -> Result<(), String> {
    unsafe {
        let suite = NSString::from_str(&format!("amspace.ui.tab-focus.{}", std::process::id()));
        let defaults: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![defaults, initWithSuiteName:&*suite];
        let _: () = msg_send![&defaults, setBool:true, forKey:ns_string!("tile.enabled")];
        let _: () = msg_send![&defaults, setBool:false, forKey:ns_string!("help.tips")];
        let target = controller();
        let target_ptr = Retained::as_ptr(&target) as Obj;
        let mut app = App::build(target.clone(), defaults.clone());
        app.border_enabled = false;
        app.tile_manager = std::mem::take(manager);
        app.focus_target = Some((pid, previous, Instant::now()));
        app.pending_focus = Some(PendingFocus {
            front_pid: pid,
            pid,
            id: previous,
            point: msg_send![class!(NSEvent), mouseLocation],
            verify: true,
            retries: 0,
        });
        APP.with(|cell| {
            assert!(cell.borrow().is_none());
            *cell.borrow_mut() = Some(app);
        });
        let panel = window(rect(100., 200., 160., 50.), 128);
        let root: Obj = msg_send![&*panel, contentView];
        let tab = button(
            root,
            rect(60., 8., 40., 32.),
            "Tab",
            target_ptr,
            chosen as isize,
        );
        let _: () = msg_send![&*panel, orderFrontRegardless];
        let earlier = button(
            root,
            rect(4., 8., 40., 32.),
            "Previous",
            target_ptr,
            previous as isize,
        );
        let _: bool = msg_send![earlier, sendAction:sel!(selectTileTab:), to:target_ptr];
        let _: bool = msg_send![tab, sendAction:sel!(selectTileTab:), to:target_ptr];
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let deadline = Instant::now() + Duration::from_millis(150);
        let focused = loop {
            let front: Obj = msg_send![workspace, frontmostApplication];
            let owner: i32 = msg_send![front, processIdentifier];
            if owner == pid && ax::focused_id(pid) == Some(chosen) {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }
            pump(0.01);
        };
        let mut app = APP.with(|cell| cell.borrow_mut().take().unwrap());
        let superseded =
            app.focus_target.is_none() && app.pending_focus.is_none() && !app.hover_probe.attempt();
        *manager = std::mem::take(&mut app.tile_manager);
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        tab_delivery::clear(target_ptr);
        let _: () = msg_send![&*panel, orderOut:ptr::null::<AnyObject>()];
        let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
        let _: () = msg_send![bar, removeStatusItem:&*app.status];
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        if !superseded {
            return Err("La pestaña no desplazó el objetivo anterior del puntero".into());
        }
        if !focused {
            return Err("La ventana elegida no llegó a recibir el foco de teclado".into());
        }
        Ok(())
    }
}

fn with_fixture_app(f: impl FnOnce(&mut App) -> Result<(), String>) -> Result<(), String> {
    let mut result = Err("El diagnóstico perdió el préstamo de su instancia UI.".into());
    with_app(|app| result = f(app));
    result
}

/// Exercise the production × callback against a disposable foreign window.
pub(crate) fn check_reentrant_close(
    manager: &mut crate::tile_manager::Manager,
    id: u32,
) -> Result<(), String> {
    if APP.with(|cell| cell.borrow().is_some()) {
        return Err("El diagnóstico de cierre requiere una instancia UI aislada.".into());
    }
    unsafe {
        let suite = NSString::from_str(&format!("amspace.ui.close.{}", std::process::id()));
        let defaults: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![defaults, initWithSuiteName:&*suite];
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        let _: () = msg_send![&defaults, setBool:true, forKey:ns_string!("tile.enabled")];
        let target = controller();
        let target_ptr = Retained::as_ptr(&target) as Obj;
        let mut app = App::build(target.clone(), defaults.clone());
        app.border_enabled = false;
        app.tile_manager = std::mem::take(manager);
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let panel = window(rect(100., 200., 160., 50.), 128);
        let _: () = msg_send![&*panel, setLevel:3isize];
        let root: Obj = msg_send![&*panel, contentView];
        let close = button(
            root,
            rect(60., 8., 40., 32.),
            "×",
            target_ptr,
            -(id as isize) - 2,
        );
        let _: () = msg_send![close, setAction:sel!(closeTileTab:)];
        let _: () = msg_send![&*panel, orderFrontRegardless];
        pump(0.05);
        let result = (|| -> Result<(), String> {
            // A destructive action must expire while AX keeps the UI busy.
            with_app(|_| {
                let _: bool = msg_send![close, sendAction:sel!(closeTileTab:), to:target_ptr];
                pump(0.38);
            });
            pump(0.035);
            if tab_delivery::pending_count() != 0 || ws::ordered_in(id) != Some(true) {
                return Err("Un cierre caducado se entregó o quedó pendiente.".into());
            }
            // Pausing after the click, before delivery, must keep the window open.
            with_app(|app| {
                let _: bool = msg_send![close, sendAction:sel!(closeTileTab:), to:target_ptr];
                app.tiling_paused = true;
            });
            pump(0.035);
            if tab_delivery::pending_count() != 0 || ws::ordered_in(id) != Some(true) {
                return Err("Un cierre encolado ignoró la pausa de Mosaico.".into());
            }
            with_fixture_app(|app| {
                app.tiling_paused = false;
                let _: bool = msg_send![close, sendAction:sel!(closeTileTab:), to:target_ptr];
                pump(0.025);
                if tab_delivery::pending_count() != 1 || ws::ordered_in(id) != Some(true) {
                    return Err(
                        "El clic de cierre se perdió o ejecutó durante reentrada AX.".into(),
                    );
                }
                Ok(())
            })?;
            pump(0.05);
            if tab_delivery::pending_count() != 0 {
                return Err("El clic de cierre no se entregó al liberar la UI.".into());
            }
            if APP.with(|cell| cell.borrow().as_ref().unwrap().notice.is_some()) {
                return Err(
                    "El cierre entregado mostró un aviso de error antes de confirmarse.".into(),
                );
            }
            Ok(())
        })();
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        tab_delivery::clear(target_ptr);
        let _: () = msg_send![&*panel, orderOut:ptr::null::<AnyObject>()];
        if let Some(mut app) = APP.with(|cell| cell.borrow_mut().take()) {
            *manager = std::mem::take(&mut app.tile_manager);
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&*defaults, removePersistentDomainForName:&*suite];
        result
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum TabPanDelivery {
    Immediate,
    Reentrant,
    Burst,
    Expired,
    ExpiredEnd,
    Paused,
    Cancelled,
    Modifiers { hover: bool, release: bool },
}

/// Drive the real pan recognizer and production controller, including nested AX
/// delivery. The caller owns every foreign window in this isolated manager.
pub(crate) fn check_tab_pan(
    manager: &mut crate::tile_manager::Manager,
    button: &AnyObject,
    destination: NSPoint,
    release_at: NSPoint,
    delivery: TabPanDelivery,
    floating_enabled: bool,
    inspect_preview: impl FnOnce(&crate::tile_manager::Manager) -> Result<(), String>,
) -> Result<(), String> {
    if APP.with(|cell| cell.borrow().is_some()) {
        return Err("El diagnóstico de arrastre requiere una instancia UI aislada.".into());
    }
    unsafe {
        let primary = primary_height().ok_or("Sin pantalla principal para el arrastre")?;
        let suite = NSString::from_str(&format!("amspace.ui.pan.{}", std::process::id()));
        let defaults: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![defaults, initWithSuiteName:&*suite];
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        let _: () = msg_send![&defaults, setBool:true, forKey:ns_string!("tile.enabled")];
        let _: () = msg_send![&defaults, setBool:floating_enabled, forKey:ns_string!("tile.shake")];
        let target = controller();
        let target_ptr = Retained::as_ptr(&target) as Obj;
        let mut app = App::build(target.clone(), defaults.clone());
        app.border_enabled = false;
        app.tile_manager = std::mem::take(manager);
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let gestures: Obj = msg_send![button, gestureRecognizers];
        let gesture: Obj = msg_send![gestures, objectAtIndex:0usize];
        let previous_target: Option<Retained<AnyObject>> = msg_send![gesture, target];
        let previous_button_target: Option<Retained<AnyObject>> = msg_send![button, target];
        let _: () = msg_send![gesture, setTarget:target_ptr];
        let _: () = msg_send![button, setTarget:target_ptr];
        let panel: Obj = msg_send![button, window];
        let number: isize = msg_send![panel, windowNumber];
        let bounds: NSRect = msg_send![button, bounds];
        let start: NSPoint = msg_send![button, convertPoint:NSPoint::new(bounds.size.width / 2., bounds.size.height / 2.), toView:ptr::null::<AnyObject>()];
        let end: NSPoint = msg_send![panel, convertPointFromScreen:NSPoint::new(destination.x, primary - destination.y)];
        let release: NSPoint = msg_send![panel, convertPointFromScreen:NSPoint::new(release_at.x, primary - release_at.y)];
        let native_app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let native_event = |kind: usize,
                            point: NSPoint,
                            independent: bool|
         -> Result<Retained<AnyObject>, String> {
            let process: Obj = msg_send![class!(NSProcessInfo), processInfo];
            let uptime: f64 = msg_send![process, systemUptime];
            let event: Option<Retained<AnyObject>> = msg_send![class!(NSEvent),
                mouseEventWithType:kind, location:point, modifierFlags:if independent { 1usize << 19 } else { 0 },
                timestamp:uptime, windowNumber:number, context:ptr::null::<AnyObject>(),
                eventNumber:0isize, clickCount:1isize, pressure:if kind == 2 { 0f32 } else { 1f32 }];
            event.ok_or_else(|| "No se pudo crear el evento local de arrastre".into())
        };
        let queue = |kind: usize, point: NSPoint, independent: bool| -> Result<(), String> {
            let event = native_event(kind, point, independent)?;
            let _: () = msg_send![native_app, postEvent:&*event, atStart:false];
            Ok(())
        };
        let result = (|| -> Result<(), String> {
            let reentrant = matches!(
                delivery,
                TabPanDelivery::Reentrant
                    | TabPanDelivery::Burst
                    | TabPanDelivery::Modifiers { .. }
            );
            let (hover, release_option) = match delivery {
                TabPanDelivery::Modifiers { hover, release } => (hover, release),
                _ => (false, false),
            };
            queue(1, start, false)?;
            queue(6, NSPoint::new(start.x + 10., start.y - 8.), hover)?;
            queue(6, end, hover)?;
            if matches!(delivery, TabPanDelivery::Immediate) {
                pump(0.035);
            } else {
                with_fixture_app(|app| {
                    pump(if matches!(delivery, TabPanDelivery::Expired) {
                        0.38
                    } else {
                        0.035
                    });
                    if reentrant {
                        let until = Instant::now() + Duration::from_millis(85);
                        while tab_delivery::pending_count() < 2 && Instant::now() < until {
                            pump(0.005);
                        }
                    }
                    if matches!(delivery, TabPanDelivery::Burst) {
                        // Stress reentrant delivery, not wall-clock throughput
                        // of Cocoa's synthetic-event queue. The recognizer is
                        // already moving from the real mouse sequence above.
                        let state: isize = msg_send![gesture, state];
                        if state != 2 {
                            return Err("La ráfaga requiere un pan nativo en movimiento.".into());
                        }
                        for _ in 0..256 {
                            let _: () = msg_send![target_ptr, dragTileTab:gesture];
                        }
                    }
                    if reentrant && tab_delivery::pending_count() < 2 {
                        return Err(
                            "El inicio/movimiento del pan se perdió durante reentrada AX.".into(),
                        );
                    }
                    if matches!(delivery, TabPanDelivery::Paused) {
                        app.tiling_paused = true;
                    }
                    if matches!(delivery, TabPanDelivery::Cancelled) {
                        let _: () = msg_send![gesture, setEnabled:false];
                    }
                    Ok(())
                })?;
                pump(0.035);
            }
            APP.with(|cell| inspect_preview(&cell.borrow().as_ref().unwrap().tile_manager))?;
            queue(2, release, release_option)?;
            if reentrant || matches!(delivery, TabPanDelivery::ExpiredEnd) {
                with_fixture_app(|_| {
                    pump(if matches!(delivery, TabPanDelivery::ExpiredEnd) {
                        0.38
                    } else {
                        0.025
                    });
                    if reentrant {
                        let until = Instant::now() + Duration::from_millis(85);
                        while tab_delivery::pending_count() == 0 && Instant::now() < until {
                            pump(0.005);
                        }
                    }
                    if tab_delivery::pending_count() == 0 {
                        return Err("El fin del pan se perdió durante reentrada AX.".into());
                    }
                    if matches!(delivery, TabPanDelivery::Modifiers { .. }) {
                        // Deliver a complete subsequent click to the recognizer
                        // alone. Leaving a synthetic press unmatched makes AppKit
                        // replay it into NSButton tracking on control reuse.
                        let subsequent = native_event(1, start, !release_option)?;
                        let _: () = msg_send![gesture, mouseDown:&*subsequent];
                        let subsequent_up = native_event(2, start, !release_option)?;
                        let _: () = msg_send![gesture, mouseUp:&*subsequent_up];
                        let live: usize = msg_send![gesture, dragModifierFlags];
                        if (live & (1 << 19) != 0) == release_option {
                            return Err(
                                "La prueba no modificó el reconocedor después de Ended.".into()
                            );
                        }
                    }
                    Ok(())
                })?;
            }
            if reentrant && tab_delivery::pending_count() != 0 {
                return Err(format!(
                    "Quedaron {} acciones antes del siguiente turno de AppKit ({delivery:?}).",
                    tab_delivery::pending_count()
                ));
            }
            pump(0.045);
            if tab_delivery::pending_count() != 0 {
                return Err("El arrastre dejó acciones pendientes al liberar la UI.".into());
            }
            Ok(())
        })();
        // Also release AppKit tracking on an assertion/error, never inject input
        // globally or leave a recognizer holding the next test's mouse sequence.
        let _: () = msg_send![gesture, setEnabled:false];
        let _ = queue(2, release, false);
        pump(0.02);
        let _: () = msg_send![gesture, setEnabled:true];
        let _: () = msg_send![gesture, setTarget:previous_target.as_deref().map_or(ptr::null_mut(), |target| target as *const AnyObject as Obj)];
        let _: () = msg_send![button, setTarget:previous_button_target.as_deref().map_or(ptr::null_mut(), |target| target as *const AnyObject as Obj)];
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        tab_delivery::clear(target_ptr);
        if let Some(mut app) = APP.with(|cell| cell.borrow_mut().take()) {
            *manager = std::mem::take(&mut app.tile_manager);
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&*defaults, removePersistentDomainForName:&*suite];
        result
    }
}

pub(crate) fn capture_window(panel: &AnyObject, path: &str) -> Result<(), String> {
    let number: isize = unsafe { msg_send![panel, windowNumber] };
    std::fs::create_dir_all(".cache").map_err(|error| error.to_string())?;
    // Native controls can be compositor-backed and absent from cacheDisplay.
    // Capture only this owned window, never the user's desktop.
    let output = std::process::Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-l", &number.to_string(), path])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "No se pudo capturar el panel propio: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub(super) unsafe fn capture_view(view: Obj, path: &NSString) -> Result<(), String> {
    unsafe {
        let _: () = msg_send![view, displayIfNeeded];
        let bounds: NSRect = msg_send![view, bounds];
        let bitmap: Option<Retained<AnyObject>> =
            msg_send![view, bitmapImageRepForCachingDisplayInRect:bounds];
        let bitmap = bitmap.ok_or("No se pudo capturar la vista nativa.")?;
        let _: () = msg_send![view, cacheDisplayInRect:bounds, toBitmapImageRep:&*bitmap];
        let properties: Obj = msg_send![class!(NSDictionary), dictionary];
        let png: Option<Retained<AnyObject>> =
            msg_send![&bitmap, representationUsingType:4usize, properties:properties];
        let png = png.ok_or("No se pudo codificar la captura.")?;
        std::fs::create_dir_all(".cache").map_err(|error| error.to_string())?;
        let saved: bool = msg_send![&png, writeToFile:path, atomically:true];
        if saved {
            Ok(())
        } else {
            Err("No se pudo guardar la captura.".into())
        }
    }
}

pub(super) fn send_picker_key(
    panel: Obj,
    code: u16,
    shift: bool,
    repeated: bool,
) -> Result<(), String> {
    unsafe {
        let number: isize = msg_send![panel, windowNumber];
        let time = crate::interaction_trace::uptime_ns() as f64 / 1e9;
        let event: Option<Retained<AnyObject>> = msg_send![class!(NSEvent),keyEventWithType:10usize,location:NSPoint::ZERO,modifierFlags:if shift{1usize<<17}else{0usize},timestamp:time,windowNumber:number,context:ptr::null::<AnyObject>(),characters:ns_string!(""),charactersIgnoringModifiers:ns_string!(""),isARepeat:repeated,keyCode:code];
        let event = event.ok_or("AppKit no creó el evento local.")?;
        let _: () = msg_send![panel,sendEvent:&*event];
        Ok(())
    }
}

unsafe fn check_full_picker(defaults: Obj) -> Result<(), String> {
    use crate::tiling::{Desktop, DropIntent, Layout};
    unsafe {
        let area = rect(0., 31., 1080., 1889.);
        let mut desktop = Desktop::configured(Layout::Spiral, None);
        desktop.reconcile_at(&[1, 2], area, 10., None);
        let distribution = desktop
            .save_distribution(area)
            .ok_or("Plantilla inválida.")?;
        for index in 0..64 {
            crate::custom_templates::save(
                defaults,
                &format!("Plantilla {index:02}"),
                distribution.clone(),
            )?;
        }
        let desktop = desktop
            .proposed_drop(3, DropIntent::Group(1), area, 10.)
            .ok_or("No se pudo preparar el grupo del selector.")?;
        let context = crate::tile_manager::PickerContext {
            workspace: (0, 0),
            area,
            desktop,
        };
        let mut picker = crate::tile_picker::Picker::with_pages(
            context.clone(),
            ptr::null_mut(),
            defaults,
            crate::tile_picker::Pages {
                templates: 7,
                scenes: 0,
            },
        )
        .ok_or("No se pudo abrir la última página de la biblioteca.")?;
        picker.select(1);
        if !matches!(
            picker.selection(),
            Some(crate::tile_picker::Selection::Custom(_))
        ) {
            return Err("La última plantilla guardada no se pudo seleccionar.".into());
        }
        picker.show();
        pump(0.06);
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let panel: Obj = msg_send![app, keyWindow];
        if panel.is_null() {
            return Err("La galería no recibió su ventana nativa.".into());
        }
        let view: Obj = msg_send![panel, contentView];
        let children: Obj = msg_send![view, subviews];
        let count: usize = msg_send![children, count];
        let scroll = (0..count)
            .find_map(|index| {
                let child: Obj = msg_send![children, objectAtIndex:index];
                let is_scroll: bool = msg_send![child, isKindOfClass:class!(NSScrollView)];
                is_scroll.then_some(child)
            })
            .ok_or("La biblioteca no permite desplazarse.")?;
        let document: Obj = msg_send![scroll, documentView];
        let selected: Obj = msg_send![document, viewWithTag:1isize];
        if selected.is_null() {
            return Err("Falta la última tarjeta de la biblioteca.".into());
        }
        let title: Retained<NSString> = msg_send![selected, accessibilityLabel];
        if !title.to_string().starts_with("2 · Plantilla 63") {
            return Err("La última tarjeta no conserva su propia tecla y título.".into());
        }
        let bounds: NSRect = msg_send![selected, bounds];
        let frame: NSRect = msg_send![document, convertRect:bounds, fromView:selected];
        let visible: NSRect = msg_send![document, visibleRect];
        if bounds.size.height < 100.
            || frame.origin.x < visible.origin.x - 1.
            || frame.origin.y < visible.origin.y - 1.
            || frame.origin.x + frame.size.width > visible.origin.x + visible.size.width + 1.
            || frame.origin.y + frame.size.height > visible.origin.y + visible.size.height + 1.
        {
            return Err("La última tarjeta se encoge o queda fuera del área desplazable.".into());
        }
        capture_view(view, ns_string!(".cache/picker-full-library.png"))?;
        println!(
            "Picker: 64 saved templates + 8 built-ins, portrait viewport, final page card fully visible at {:.0} × {:.0} pt",
            bounds.size.width, bounds.size.height
        );
        // Keep all input local to the currently displayed panel.
        drop(picker);
        let target = APP.with_borrow(|a| Retained::as_ptr(&a.as_ref().unwrap().target) as Obj);
        let picker = crate::tile_picker::Picker::new(context, target, defaults)
            .ok_or("No se pudo abrir la primera página de la biblioteca.")?;
        with_app(|a| {
            a.layout_picker = Some(picker);
            a.layout_picker.as_ref().unwrap().show();
        });
        pump(0.03);
        let key = |code: u16, shift: bool, repeated: bool| -> Result<(), String> {
            let native: Option<Retained<AnyObject>> = msg_send![app, keyWindow];
            let native = native.ok_or("Sin panel de prueba.")?;
            send_picker_key(Retained::as_ptr(&native) as Obj, code, shift, repeated)?;
            pump(0.025);
            Ok(())
        };
        for (code, shift, repeated, expected) in [
            (18, false, true, Layout::Spiral),
            (48, false, false, Layout::Grid),
            (48, true, false, Layout::Spiral),
            (36, false, true, Layout::Spiral),
        ] {
            key(code, shift, repeated)?;
            let deadline = Instant::now() + Duration::from_millis(350);
            loop {
                let chosen = APP.with_borrow(|a| {
                    a.as_ref()
                        .and_then(|a| a.layout_picker.as_ref())
                        .map(|p| p.selected)
                });
                if chosen.and_then(|n| Layout::ALL.get(n)).copied() == Some(expected) {
                    break;
                }
                if chosen.is_none() || Instant::now() >= deadline {
                    return Err(format!(
                        "Selector: tecla local {code}, mayús={shift}, repetición={repeated}, se esperaba {expected:?}; tarjeta actual={chosen:?}."
                    ));
                }
                pump(0.005);
            }
            if code != 48 {
                continue;
            }
            // AppKit can send this as the document scrolls underneath a
            // stationary pointer. Keyboard focus must keep the visible choice.
            let current: Obj = msg_send![app, keyWindow];
            let root: Obj = msg_send![current, contentView];
            let other: Obj = msg_send![root, viewWithTag:3isize];
            let _: () = msg_send![other,mouseEntered:ptr::null::<AnyObject>()];
            if !APP.with_borrow(|a| {
                a.as_ref()
                    .and_then(|a| a.layout_picker.as_ref())
                    .is_some_and(|p| Layout::ALL.get(p.selected) == Some(&expected))
            }) {
                return Err("Un hover inmóvil sustituyó la selección de teclado.".into());
            }
        }
        let first: Obj = msg_send![app, keyWindow];
        let first_number: isize = msg_send![first, windowNumber];
        key(121, false, false)?;
        let second: Obj = msg_send![app, keyWindow];
        if second.is_null() {
            return Err("Av Pág perdió el selector.".into());
        }
        let second_number: isize = msg_send![second, windowNumber];
        let root: Obj = msg_send![second, contentView];
        let card: Option<Retained<AnyObject>> = msg_send![root, viewWithTag:1isize];
        let card = card.ok_or("La segunda página no muestra su segunda tarjeta.")?;
        let label: Retained<NSString> = msg_send![&card, accessibilityLabel];
        if second_number == first_number || !label.to_string().starts_with("2 · Plantilla 03") {
            return Err(
                "Av Pág no cambió las acciones visibles del selector de plantillas.".into(),
            );
        }
        key(19, false, false)?;
        if APP.with_borrow(|a| a.as_ref().is_some_and(|a| a.layout_picker.is_some())) {
            return Err("La tecla 2 no eligió directamente la plantilla paginada.".into());
        }
        // Choosing from the synthetic workspace closes the picker safely;
        // the fixture is not a real placement destination.
        let context = crate::tile_manager::PickerContext {
            workspace: (0, 0),
            area,
            desktop: Desktop::configured(Layout::Spiral, None),
        };
        let picker = crate::tile_picker::Picker::with_pages(
            context,
            target,
            defaults,
            crate::tile_picker::Pages {
                templates: 7,
                scenes: 0,
            },
        )
        .ok_or("No se pudo reabrir el selector de prueba.")?;
        with_app(|a| {
            a.layout_picker = Some(picker);
            a.layout_picker.as_ref().unwrap().show();
        });
        key(19, false, false)?;
        if !APP.with_borrow(|a| a.as_ref().is_some_and(|a| a.layout_picker.is_some())) {
            return Err(
                "Una tecla de una tarjeta deshabilitada comprometió otra distribución.".into(),
            );
        }
        key(53, false, false)?;
        if APP.with_borrow(|a| a.as_ref().is_some_and(|a| a.layout_picker.is_some())) {
            return Err("Escape no cerró el selector.".into());
        }
        println!(
            "PASS: paginación, tecla directa, tarjeta deshabilitada, repetición, Tab/Mayús-Tab y Escape por NSPanel sin publicar eventos globales."
        );
        Ok(())
    }
}

/// Native visual inspection of the redesigned notice plate: one isolated
/// instance, four classifications, own-window captures and local mouse events.
/// Nonactivating transparent panels only. Never invoke LocalAuthentication,
/// request credentials, register a global shortcut or activate another app.
pub(crate) fn check_system_panels() -> Result<(), String> {
    use crate::desktop_mode::{self, Mode};
    if APP.with(|cell| cell.borrow().is_some()) || desktop_mode::active() {
        return Err("La prueba de paneles requiere un proceso aislado.".into());
    }
    unsafe {
        let native: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![native, setActivationPolicy:1isize];
        let _: () = msg_send![native, finishLaunching];
        let before = activity::front();
        let suite = NSString::from_str(&format!("amspace.ui.panels.{}", std::process::id()));
        let allocated: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![allocated, initWithSuiteName:&*suite];
        let mut app = App::build(controller(), defaults);
        let flash = window(rect(0., 0., 10., 10.), 128);
        let clear: Obj = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![&flash, setBackgroundColor:clear];
        let _: () = msg_send![&flash, setOpaque:false];
        let _: () = msg_send![&flash, setHasShadow:false];
        let _: () = msg_send![&flash, setIgnoresMouseEvents:true];
        let _: () = msg_send![&flash, setHidesOnDeactivate:false];
        app.flash_panel = Some(flash.clone());
        let border = app.border.clone();
        let visible = |w: &AnyObject| -> bool { msg_send![w, isVisible] };
        let arm = |a: &mut App| -> Result<(), String> {
            a.border_suppressed = false;
            a.pending_focus = Some(PendingFocus {
                front_pid: 0,
                pid: 0,
                id: 1,
                point: NSPoint::ZERO,
                verify: false,
                retries: 0,
            });
            a.focus_target = Some((0, 1, Instant::now()));
            a.desktop_preview.pending = Some((1, NSRect::ZERO));
            for panel in [&*flash, &*border] {
                let _: () = msg_send![panel, setAlphaValue:1f64];
                let _: () = msg_send![panel, orderFrontRegardless];
                if !visible(panel) {
                    return Err("No se pudo preparar el panel de prueba.".into());
                }
            }
            Ok(())
        };
        let withdrawn = |a: &App| {
            a.pending_focus.is_none()
                && a.focus_target.is_none()
                && a.desktop_preview.pending.is_none()
                && a.border_suppressed
                && !visible(&border)
                && !visible(&flash)
        };
        for id in [
            "com.apple.AppStore",
            "com.apple.SecurityAgent",
            "com.apple.appkit.xpc.openAndSavePanelService",
            "com.apple.coreservices.uiagent",
            "com.apple.quicklook.QuickLookUIService",
        ] {
            arm(&mut app)?;
            if app.protect_panel_host("com.apple.finder")
                || !visible(&border)
                || !app.protect_panel_host(id)
                || !withdrawn(&app)
            {
                return Err(format!("Protección incorrecta al simular {id}."));
            }
            app.finish_focus();
            app.update_border_geometry();
            if !withdrawn(&app) {
                return Err("Una entrega tardía reactivó un panel retirado.".into());
            }
        }
        // Exercise the same queued delivery when the front application does
        // not change. The timer must be removed on exit. Keep the fixture
        // asleep for resume so that no user shortcut or observer is installed.
        arm(&mut app)?;
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        desktop_mode::observe_compositor(Mode::Authentication);
        pump(0.035);
        let mut paused = false;
        with_app(|a| {
            paused = withdrawn(a)
                && a.presentation_timer.is_some()
                && a.shortcut_config
                    .as_ref()
                    .is_some_and(|(items, _)| items.is_empty());
            a.sleeping = true;
        });
        desktop_mode::observe_compositor(Mode::Normal);
        pump(0.035);
        let app = APP
            .with(|cell| cell.borrow_mut().take())
            .ok_or("Falta la instancia de prueba.")?;
        if !paused
            || desktop_mode::active()
            || app.presentation_timer.is_some()
            || !withdrawn(&app)
            || activity::front() != before
        {
            return Err("Falló la suspensión, la reanudación o la conservación del foco.".into());
        }
        println!(
            "PASS: 5 hosts simulados, retirada de paneles AppKit, foco pendiente cancelado, pausa remota y reanudación sin cambiar la app frontal."
        );
    }
    Ok(())
}

pub(crate) fn check_notice() -> Result<(), String> {
    if APP.with(|cell| cell.borrow().is_some()) {
        return Err("La inspección de avisos requiere una instancia aislada.".into());
    }
    unsafe {
        let application: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![application, setActivationPolicy:1isize];
        let _: () = msg_send![application, finishLaunching];
        let suite = NSString::from_str(&format!("amspace.ui.notice.{}", std::process::id()));
        let allocated: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![allocated, initWithSuiteName:&*suite];
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        let target = controller();
        let mut app = App::build(target.clone(), defaults.clone());
        app.border_enabled = false;
        app.sleeping = true;
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        let kinds = [
            (
                crate::discovery::NoticeKind::Success,
                "checkmark.circle.fill",
                "Completado",
                "Mosaico reanudado.",
            ),
            (
                crate::discovery::NoticeKind::Work,
                "arrow.triangle.2.circlepath",
                "En curso",
                "Abriendo aplicaciones y esperando sus ventanas…",
            ),
            (
                crate::discovery::NoticeKind::Info,
                "info.circle",
                "Información",
                "Mosaico está en pausa. Pulsa Reanudar Mosaico antes de cambiar la distribución.",
            ),
            (
                crate::discovery::NoticeKind::Error,
                "exclamationmark.triangle.fill",
                "No se pudo completar",
                "No hay una ventana activa.",
            ),
        ];
        let result = (|| -> Result<(), String> {
            let mut first_panel = None;
            let mut initial_height = 0.;
            for (index, (kind, symbol, title, message)) in kinds.into_iter().enumerate() {
                let message = crate::i18n::tr(message);
                APP.with(|cell| {
                    let mut borrowed = cell.borrow_mut();
                    let app = borrowed.as_mut().unwrap();
                    app.show_notice(message, kind);
                });
                pump(0.03);
                let state = APP.with(|cell| {
                    let borrowed = cell.borrow();
                    let app = borrowed.as_ref().unwrap();
                    let notice = app.notice.as_ref().ok_or("Falta la placa de avisos.")?;
                    Ok::<_, String>(notice.observed())
                })?;
                if state.style != 128 {
                    return Err(format!(
                        "Aviso {index}: estilo de panel {} en lugar de nonactivating.",
                        state.style
                    ));
                }
                let (panel, close) = APP.with(|cell| {
                    let borrowed = cell.borrow();
                    let notice = borrowed.as_ref().unwrap().notice.as_ref().unwrap();
                    (notice.window().clone(), notice.close_button())
                });
                let can_key: bool = msg_send![&panel, canBecomeKeyWindow];
                let can_main: bool = msg_send![&panel, canBecomeMainWindow];
                if !state.visible || state.ignores_mouse || state.key || can_key || can_main {
                    return Err(format!(
                        "Aviso {index}: visible={} ignores_mouse={} key={}.",
                        state.visible, state.ignores_mouse, state.key
                    ));
                }
                if !state.has_image
                    || state.message != message
                    || state.title != crate::i18n::tr(title)
                {
                    return Err(format!(
                        "Aviso {index}: imagen={} texto={:?}.",
                        state.has_image, state.message
                    ));
                }
                let close_name: Retained<NSString> = msg_send![close, accessibilityLabel];
                if close_name.to_string() != crate::i18n::tr("Cerrar aviso") {
                    return Err("El botón no anuncia el cierre en el idioma activo.".into());
                }
                let panel_id = Retained::as_ptr(&panel);
                if *first_panel.get_or_insert(panel_id) != panel_id {
                    return Err("Un cambio de aviso reconstruyó el panel.".into());
                }
                let frame: NSRect = msg_send![&panel, frame];
                if index == 0 {
                    initial_height = frame.size.height;
                } else if index == 2 && frame.size.height <= initial_height {
                    return Err("El aviso largo no aumentó su altura.".into());
                }
                for (theme, name) in [
                    ("light", "NSAppearanceNameAqua"),
                    ("dark", "NSAppearanceNameDarkAqua"),
                ] {
                    let appearance: Obj =
                        msg_send![class!(NSAppearance), appearanceNamed:&*NSString::from_str(name)];
                    let _: () = msg_send![&panel, setAppearance:appearance];
                    pump(0.03);
                    capture_window(
                        &panel,
                        &format!(".cache/notice-{theme}-{symbol}-{index}.png"),
                    )?;
                }
            }
            let visible = || -> bool {
                APP.with(|cell| {
                    let borrowed = cell.borrow();
                    let panel = borrowed.as_ref().unwrap().notice.as_ref().unwrap().window();
                    msg_send![panel, isVisible]
                })
            };
            // An older expiration must not remove a replacement. Drive a
            // near-term deadline in the fixture, not a second production timer.
            let target_ptr = Retained::as_ptr(&target) as Obj;
            schedule_app_callback(target_ptr, sel!(hideNotice:), 0.03);
            APP.with(|cell| {
                let mut borrowed = cell.borrow_mut();
                let app = borrowed.as_mut().unwrap();
                for _ in 0..128 {
                    app.show_notice("Último aviso", crate::discovery::NoticeKind::Info);
                }
            });
            pump(0.06);
            if !visible() {
                return Err("El cierre anterior ocultó el último aviso.".into());
            }
            schedule_app_callback(target_ptr, sel!(hideNotice:), 0.02);
            APP.with(|cell| {
                let _borrowed = cell.borrow_mut();
                pump(0.06);
            });
            pump(0.04);
            if visible() {
                return Err("El aviso no se ocultó después de reentrada.".into());
            }
            let show = || {
                APP.with(|cell| {
                    cell.borrow_mut()
                        .as_mut()
                        .unwrap()
                        .show_notice("Aviso de prueba", crate::discovery::NoticeKind::Info);
                });
            };
            show();
            let (panel, close) = APP.with(|cell| {
                let borrowed = cell.borrow();
                let notice = borrowed.as_ref().unwrap().notice.as_ref().unwrap();
                (notice.window().clone(), notice.close_button())
            });
            let old_key: Obj = msg_send![application, keyWindow];
            let old_main: Obj = msg_send![application, mainWindow];
            let base: NSRect = msg_send![&panel, frame];
            let press = NSPoint::new(base.origin.x + 100., base.origin.y + 24.);
            let mouse = |kind: usize, point: NSPoint| -> Result<Retained<AnyObject>, String> {
                let local: NSPoint = msg_send![&panel, convertPointFromScreen:point];
                let number: isize = msg_send![&panel, windowNumber];
                let process: Obj = msg_send![class!(NSProcessInfo), processInfo];
                let uptime: f64 = msg_send![process, systemUptime];
                let event: Option<Retained<AnyObject>> = msg_send![class!(NSEvent),
                    mouseEventWithType:kind, location:local, modifierFlags:0usize,
                    timestamp:uptime, windowNumber:number, context:ptr::null::<AnyObject>(),
                    eventNumber:0isize, clickCount:1isize, pressure:if kind == 2 { 0f32 } else { 1f32 }];
                event.ok_or_else(|| "No se pudo crear el evento local del aviso.".into())
            };
            let send = |kind, point| -> Result<(), String> {
                let event = mouse(kind, point)?;
                let _: () = msg_send![application, sendEvent:&*event];
                Ok(())
            };
            for (dx, dy) in [(0., 0.), (0., 20.), (96., 20.), (0., -70.)] {
                let end = NSPoint::new(press.x + dx, press.y + dy);
                send(1, press)?;
                send(6, end)?;
                let moved: NSRect = msg_send![&panel, frame];
                let alpha: f64 = msg_send![&panel, alphaValue];
                if dy == 20. && dx == 0. && (moved.origin.y <= base.origin.y || alpha >= 1.) {
                    return Err("El aviso no acompañó al puntero durante el arrastre.".into());
                }
                send(2, end)?;
                let current: NSRect = msg_send![&panel, frame];
                let alpha: f64 = msg_send![&panel, alphaValue];
                if !visible() || current != base || alpha != 1. {
                    return Err(
                        "Un gesto corto, lateral o hacia abajo descartó o desplazó el aviso."
                            .into(),
                    );
                }
            }
            let up = NSPoint::new(press.x, press.y + 68.);
            send(1, press)?;
            send(6, up)?;
            show();
            send(2, up)?;
            let replacement: NSRect = msg_send![&panel, frame];
            if !visible() || replacement != base {
                return Err("Un gesto anterior afectó al aviso que lo reemplazó.".into());
            }
            send(1, press)?;
            send(6, up)?;
            send(2, up)?;
            if visible() {
                return Err("El arrastre hacia arriba no ocultó el aviso.".into());
            }
            show();
            let close_frame: NSRect = msg_send![close, frame];
            let center = NSPoint::new(
                base.origin.x + close_frame.origin.x + close_frame.size.width / 2.,
                base.origin.y + close_frame.origin.y + close_frame.size.height / 2.,
            );
            // NSButton tracks its release inside AppKit's event loop.
            for kind in [1, 2] {
                let event = mouse(kind, center)?;
                let _: () = msg_send![application, postEvent:&*event, atStart:false];
            }
            pump(0.12);
            let key: Obj = msg_send![application, keyWindow];
            let main: Obj = msg_send![application, mainWindow];
            if visible() || key != old_key || main != old_main {
                return Err("El botón no ocultó el aviso o el panel cambió el foco.".into());
            }
            println!(
                "PASS: four notices in light/dark, wrapping, reusable nonactivating panel, local close click, upward drag, cancellation, in-flight replacement and expiration across reentry."
            );
            Ok(())
        })();
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*target];
        if let Some(app) = APP.with(|cell| cell.borrow_mut().take()) {
            if let Some(notice) = app.notice.as_ref() {
                notice.hide();
            }
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![bar, removeStatusItem:&*app.status];
        }
        let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        result
    }
}

/// Two disposable AppKit panels in a separate owner, like a real target app.
pub(crate) fn run_border_fixture() -> Result<(), String> {
    unsafe {
        let native: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![native, setActivationPolicy:1isize];
        let _: () = msg_send![native, finishLaunching];
        let screens: Obj = msg_send![class!(NSScreen), screens];
        let screen: Obj = msg_send![screens, firstObject];
        if screen.is_null() {
            return Err("No hay pantalla para el diagnóstico de borde.".into());
        }
        let area: NSRect = msg_send![screen, visibleFrame];
        let frame = rect(area.origin.x + 100., area.origin.y + 100., 320., 220.);
        let backing: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
        let backing: Retained<AnyObject> = msg_send![backing,
            initWithContentRect:frame, styleMask:0usize, backing:2usize, defer:false];
        let _: () = msg_send![&backing, setReleasedWhenClosed:false];
        let cover = window(frame, 128);
        let _: () = msg_send![&cover, setOpaque:false];
        // Both fixture windows must stay above regular windows, and only the
        // transparent cover should be above the target in the clipping pass.
        let _: () = msg_send![&backing, setLevel:2isize];
        let _: () = msg_send![&cover, setLevel:3isize];
        let _: () = msg_send![&cover, setBackgroundColor:color(0.1, 0.1, 0.1, 0.02)];
        for panel in [&backing, &cover] {
            let _: () = msg_send![panel, setIgnoresMouseEvents:true];
            let _: () = msg_send![panel, orderFrontRegardless];
        }
        pump(0.08);
        let target: isize = msg_send![&backing, windowNumber];
        let cover_id: isize = msg_send![&cover, windowNumber];
        println!("{target} {cover_id}");
        std::io::Write::flush(&mut std::io::stdout()).map_err(|e| e.to_string())?;
        pump(15.);
        Ok(())
    }
}

pub(crate) fn check_border() -> Result<(), String> {
    use std::io::BufRead;
    use std::process::{Child, Command, Stdio};
    struct Fixture(Child);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut child = Fixture(
        Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--border-fixture")
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    let mut line = String::new();
    std::io::BufReader::new(child.0.stdout.take().ok_or("Sin salida del fixture.")?)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let (target, cover) = line
        .trim()
        .split_once(' ')
        .ok_or("Faltan ventanas del fixture.")?;
    let target = target.parse::<u32>().map_err(|e| e.to_string())?;
    let cover = cover.parse::<u32>().map_err(|e| e.to_string())?;
    unsafe {
        let native: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![native, setActivationPolicy:1isize];
        let _: () = msg_send![native, finishLaunching];
        let suite = NSString::from_str(&format!("amspace.ui.border.{}", std::process::id()));
        let allocated: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let defaults: Retained<AnyObject> = msg_send![allocated, initWithSuiteName:&*suite];
        let mut app = App::build(controller(), defaults);
        let border: isize = msg_send![&app.border, windowNumber];
        if ws::window_above(cover, target) != Some(true) {
            return Err("WindowServer no muestra ambas ventanas con la cubierta encima.".into());
        }
        let ordered = ws::transition_windows().ok_or("Sin inventario del compositor.")?;
        let frame_of = |id| ordered.iter().find(|w| w.id == id).and_then(|w| w.frame);
        let cover_frame = frame_of(cover);
        let target_frame = frame_of(target);
        if cover_frame.is_none() || cover_frame != target_frame {
            return Err("La cubierta no ocupa toda la ventana de prueba.".into());
        }
        let frame = target_frame.ok_or("La ventana de prueba no tiene geometría.")?;
        app.tracked = Some(ws::Window {
            id: target,
            frame,
            radius: 10.,
        });
        app.update_border_geometry();
        let visible: bool = msg_send![&app.border, isVisible];
        let key: bool = msg_send![&app.border, isKeyWindow];
        let observed = ws::visible_border_regions(target, border as u32);
        if !visible
            || key
            || !matches!(observed, Some((r, ref paths)) if r == frame && paths.as_slice() == [r])
        {
            return Err(format!(
                "Borde oculto, desalineado o con foco: {observed:?}."
            ));
        }
        let capture = capture_window(&app.border, ".cache/border-under-overlay.png");
        app.hide_border();
        capture?;
        println!(
            "PASS: borde visible y encajado, sin foco, bajo una cubierta que deja pasar clics."
        );
        Ok(())
    }
}
