//! AppKit and AX run on the main thread. Idle mode has no recurring timer.
use crate::{
    accessibility as ax, focus, model, native::*, space_style, space_switch, spaces,
    updater::Updater, window_server as ws,
};
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained, autoreleasepool},
    runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
    sel,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use std::{
    cell::{Cell, RefCell},
    ptr,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

#[path = "ui_activity.rs"]
pub(crate) mod activity;
#[path = "ui_diagnostics.rs"]
pub(crate) mod diagnostics;
#[path = "ui_keyboard.rs"]
mod keyboard;
#[path = "ui_motion.rs"]
mod motion_delivery;
pub(crate) use motion_delivery::check_geometry_drag;
#[path = "ui_mouse.rs"]
mod mouse_delivery;
#[path = "ui_settings.rs"]
mod preferences;
#[path = "ui_scenes.rs"]
mod scenes;
#[path = "ui_colors.rs"]
mod settings_colors;
#[path = "ui_smart.rs"]
mod smart;
#[path = "ui_stack.rs"]
mod stack_popup;
pub(crate) use stack_popup::{check_stack_popup, focused_tile};
#[path = "ui_tabs.rs"]
mod tab_delivery;
#[path = "ui_tiling.rs"]
mod tiling_delivery;
#[path = "ui_window_diagnosis.rs"]
mod window_diagnosis;
pub(crate) use keyboard::{
    ShortcutOrigin, cancel_layout_picker, focus_changed as keyboard_focus_changed,
    layout_picker_key, queue_shortcut,
};
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}
thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; }

// Public AppKit flags: a panel can take keyboard input without activating the
// entire app; ordering it in moves the window, not the user's desktop.
const SETTINGS_NONACTIVATING: usize = 1 << 7;
const SETTINGS_COLLECTION_BEHAVIOR: usize = (1 << 1) | (1 << 8); // MoveToActiveSpace, FullScreenAuxiliary.

// A selector that hits a nested AX run loop parks until the outer App
// mutation returns. It must not schedule itself while the borrow is live.
const PARKED_MOUSE: u8 = 1;
const PARKED_TAB: u8 = 2;
const PARKED_COLOR: u8 = 4;
thread_local! { static PARKED_INPUT: Cell<u8> = const { Cell::new(0) }; }

fn resume_parked_input(target: Obj) {
    let pending = PARKED_INPUT.replace(0);
    if pending & PARKED_MOUSE != 0 {
        schedule_app_callback(target, sel!(tileMouseEvent:), 0.);
    }
    if pending & PARKED_TAB != 0 {
        tab_delivery::resume(target);
    }
    if pending & PARKED_COLOR != 0 {
        schedule_app_callback(target, sel!(applySettingsColors:), 0.);
    }
}

// These notifications can arrive inside synchronous AX IPC, before App can
// process them. Invalidate authority immediately, not after the deferred turn.
const SPACE_BARRIER: u8 = 1;
const SCREEN_BARRIER: u8 = 2;
thread_local! { static TOPOLOGY_BARRIERS: Cell<u8> = const { Cell::new(0) }; }
pub(crate) fn geometry_barrier_pending() -> bool {
    TOPOLOGY_BARRIERS.get() != 0 || PENDING_POWER.get().is_some()
}
pub(crate) fn input_boundary_pending() -> bool {
    geometry_barrier_pending()
        || mouse_delivery::pending_count() != 0
        || crate::desktop_mode::active()
}
static SEND_QUEUED: AtomicU64 = AtomicU64::new(0);
static SEND_DELIVERED: AtomicU64 = AtomicU64::new(0);
static SEND_EXPIRED: AtomicU64 = AtomicU64::new(0);
static SEND_RETRIED: AtomicU64 = AtomicU64::new(0);
pub(crate) fn check_carbon_delivery() -> Result<(), String> {
    if APP.with_borrow(Option::is_some) {
        return Err("La prueba de Carbon necesita un proceso aislado.".into());
    }
    unsafe {
        let _: Obj = msg_send![class!(NSApplication), sharedApplication];
    }
    crate::tile_hotkey::check_local_delivery(|| SEND_QUEUED.load(Ordering::Relaxed))
}
#[derive(Debug, PartialEq)]
enum ShortcutDelivery {
    Done,
    Busy,
    Expired,
    Changed,
    Inactive,
}
fn deliver_shortcut<T, A>(
    state: &RefCell<Option<T>>,
    queued: Instant,
    generation: u64,
    current: u64,
    action: A,
    run: impl FnOnce(&mut T, A),
) -> ShortcutDelivery {
    if generation != current {
        return ShortcutDelivery::Changed;
    }
    if queued.elapsed() > Duration::from_millis(350) {
        return ShortcutDelivery::Expired;
    }
    let Ok(mut state) = state.try_borrow_mut() else {
        return ShortcutDelivery::Busy;
    };
    let Some(app) = state.as_mut() else {
        return ShortcutDelivery::Inactive;
    };
    run(app, action);
    ShortcutDelivery::Done
}
// NSWindowCollectionBehavior: transient panels are hidden by Mission Control.
// Stationary panels remain visible like the desktop and must not be used here.
const BORDER_COLLECTION_BEHAVIOR: usize = (1 << 0) | (1 << 3) | (1 << 6) | (1 << 8);
#[derive(Clone, Copy, PartialEq)]
struct BorderPaint {
    width: f64,
    rgb: [f64; 3],
    radius: f64,
    scale: f64,
}
unsafe fn apply_border_clip(layer: Obj, target: NSRect, regions: &[NSRect]) {
    unsafe extern "C" {
        fn CGPathCreateMutable() -> *mut std::ffi::c_void;
        fn CGPathAddRect(
            path: *mut std::ffi::c_void,
            transform: *const std::ffi::c_void,
            rect: NSRect,
        );
        fn CGPathRelease(path: *mut std::ffi::c_void);
    }
    unsafe {
        if regions == [target] {
            let _: () = msg_send![layer, setMask:ptr::null::<AnyObject>()];
            return;
        }
        let path = CGPathCreateMutable();
        if path.is_null() {
            return;
        }
        for r in regions {
            CGPathAddRect(
                path,
                ptr::null(),
                rect(
                    r.origin.x - target.origin.x,
                    target.size.height - (r.origin.y - target.origin.y) - r.size.height,
                    r.size.width,
                    r.size.height,
                ),
            );
        }
        let mask: Obj = msg_send![class!(CAShapeLayer), layer];
        let _: () = msg_send![mask, setFrame:rect(0.,0.,target.size.width,target.size.height)];
        let _: () = msg_send![mask, setPath:path];
        let black = color(0., 0., 0., 1.);
        let cg: *const crate::native::CgColor = msg_send![black, CGColor];
        let _: () = msg_send![mask, setFillColor:cg];
        let _: () = msg_send![layer, setMask:mask];
        CGPathRelease(path);
    }
}
struct PendingFocus {
    front_pid: i32,
    pid: i32,
    id: u32,
    point: NSPoint,
    verify: bool,
    retries: u8,
}
struct TabMenuState {
    context: crate::tile_manager::TabContext,
    actions: Vec<crate::tile_manager::TabAction>,
    selected: Option<crate::tile_manager::TabAction>,
}
struct App {
    tile_manager: crate::tile_manager::Manager,
    tile_active: bool,
    tile_clock: tiling_delivery::Clock,
    tile_observers: ax::TilingObservers,
    tile_observer_queued: bool,
    tile_ws_covered: bool,
    tile_fallback_at: Option<Instant>,
    tile_mouse: Option<crate::tile_mouse::Stream>,
    tiling_paused: bool,
    pause_button: Obj,
    tab_menu: Option<TabMenuState>,
    guide: Option<crate::discovery::Guide>,
    feedback_panel: Option<crate::discovery::Feedback>,
    notice: Option<crate::discovery::Notice>,
    tab_shortcuts_switch: Obj,
    shortcuts: crate::shortcuts::Service,
    shortcut_config: Option<(Vec<crate::shortcuts::Binding>, bool)>,
    shortcut_status: Obj,
    shortcut_fields: Vec<(Obj, String, bool, isize)>,
    activity: activity::Activity,
    transfer: Option<crate::window_move::Pending>,
    transfer_history: std::collections::VecDeque<String>,
    transfer_feedback_at: Option<Instant>,
    last_tiling_feedback: String,
    layout_picker: Option<crate::tile_picker::Picker>,
    picker_settings: Option<Retained<AnyObject>>,
    picker_hint: Obj,
    picker_mods: Obj,
    picker_keys: Obj,
    picker_suggestions: Obj,
    picker_apply: Obj,
    suggested_shortcuts: Vec<(usize, usize)>,
    tile_space: Option<u64>,
    tile_controls: Vec<Obj>,
    tile_choices: Vec<(Obj, Obj)>,
    tile_preview_portrait: Option<bool>,
    tile_grid_window: Option<Retained<AnyObject>>,
    scenes: Option<scenes::Panel>,
    scene_restore: Option<scenes::Restore>,
    scene_prompt_open: bool,
    tile_grid_fields: Vec<Obj>,
    tile_grid_status: Obj,
    tile_grid_toggle: Obj,
    custom_name: Obj,
    custom_menu: Obj,
    custom_preview: Obj,
    custom_info: Obj,
    custom_apply: Obj,
    custom_delete: Obj,
    custom_display: Option<u32>,
    custom_templates: Vec<crate::custom_templates::Template>,
    tile_rules_window: Option<Retained<AnyObject>>,
    tile_rules_scroll: Obj,
    tile_rule_ids: Vec<String>,
    target: Retained<AnyObject>,
    status: Retained<AnyObject>,
    status_buttons: Vec<Retained<AnyObject>>,
    status_ids: Vec<u64>,
    desktop_preview: crate::desktop_preview::Preview,
    desktop_privacy: crate::desktop_privacy::Backdrop,
    switching: Option<space_switch::Switch>,
    hover_resume: Instant,
    explicit_focus_point: Option<NSPoint>,
    border: Retained<AnyObject>,
    defaults: Retained<AnyObject>,
    settings: Option<Retained<AnyObject>>,
    settings_timer: Option<Retained<AnyObject>>,
    about: Option<Retained<AnyObject>>,
    updater: Option<Updater>,
    updates_switch: Obj,
    tabs: Obj,
    settings_navigation: Obj,
    settings_jump: Obj,
    page_title: Obj,
    page_subtitle: Obj,
    border_sample: Obj,
    space_page: Obj,
    space_scroll: Obj,
    space_rows: Vec<spaces::SettingsDesktop>,
    space_controls: Vec<Obj>,
    border_enabled: bool,
    flash_enabled: bool,
    flash: crate::border::Flash,
    flash_panel: Option<Retained<AnyObject>>,
    flash_switch: Obj,
    animate_switch: Obj,
    bounce_switch: Obj,
    hover_enabled: bool,
    raise_enabled: bool,
    pending_focus: Option<PendingFocus>,
    focus_target: Option<(i32, u32, Instant)>,
    raise_switch: Obj,
    width: f64,
    rgb: [f64; 3],
    observer: Option<ax::Observer>,
    desktop_observer: Option<ax::DesktopObserver>,
    presentation_timer: Option<Retained<AnyObject>>,
    observed_window: Option<ax::Owned>,
    observed_pid: i32,
    tracked: Option<ws::Window>,
    border_suppressed: bool,
    border_space_pause: crate::border::SpacePause,
    border_paint: Option<BorderPaint>,
    border_clip: Option<(u32, NSRect, Vec<NSRect>)>,
    border_retry_pending: bool,
    settle_queued: bool,
    hover_timer: Option<Retained<AnyObject>>,
    hover_wake: Option<[crate::tile_mouse::Monitor; 2]>,
    hover_monitor_unavailable: bool,
    last_mouse: NSPoint,
    mouse_since: Instant,
    hover_probe: focus::ProbeBudget,
    sleeping: bool,
    last_title: String,
    status_detail: String,
    status_appearance: Option<space_style::Appearance>,
    screen_configuration: Vec<ScreenGeometry>,
    permission: Obj,
    capture_status: Obj,
    permission_trusted: bool,
    permission_deadline: Option<Instant>,
    width_label: Obj,
    login: Obj,
    preview: Obj,
    feedback: Obj,
    border_switch: Obj,
    hover_switch: Obj,
    slider: Obj,
}
fn try_with_app(f: impl FnOnce(&mut App)) -> bool {
    APP.with(|cell| {
        let Ok(mut state) = cell.try_borrow_mut() else {
            return false;
        };
        if let Some(app) = state.as_mut() {
            f(app);
            let target = Retained::as_ptr(&app.target) as Obj;
            drop(state);
            resume_parked_input(target);
        }
        true
    })
}
fn with_app(f: impl FnOnce(&mut App)) {
    try_with_app(f);
}

/// One-shot callbacks must survive AX running a nested loop while App is
/// borrowed. Replace only this selector's pending delivery, never queue copies.
fn schedule_app_callback(target: Obj, selector: Sel, delay: f64) {
    unsafe {
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:target, selector:selector, object:ptr::null::<AnyObject>()];
        let modes: Obj =
            msg_send![class!(NSArray), arrayWithObject:objc2_foundation::NSRunLoopCommonModes];
        let _: () = msg_send![target, performSelector:selector, withObject:ptr::null::<AnyObject>(), afterDelay:delay, inModes:modes];
    }
}

fn with_app_deferred(target: Obj, selector: Sel, f: impl FnOnce(&mut App)) {
    if !try_with_app(f) {
        schedule_app_callback(target, selector, 0.01);
    }
}
unsafe fn value(defaults: Obj, key: &str) -> bool {
    unsafe { msg_send![defaults, boolForKey:&*NSString::from_str(key)] }
}
unsafe fn number(defaults: Obj, key: &str) -> f64 {
    unsafe { msg_send![defaults, doubleForKey:&*NSString::from_str(key)] }
}
pub(crate) unsafe fn window(frame: NSRect, style: usize) -> Retained<AnyObject> {
    unsafe {
        let w: Allocated<AnyObject> = msg_send![class!(NSPanel), alloc];
        let w: Retained<AnyObject> =
            msg_send![w, initWithContentRect:frame, styleMask:style, backing:2usize, defer:false];
        let _: () = msg_send![&w, setReleasedWhenClosed:false];
        w
    }
}
pub(crate) unsafe fn button(
    parent: Obj,
    frame: NSRect,
    title: &str,
    target: Obj,
    tag: isize,
) -> Obj {
    unsafe {
        let b = alloc_view(class!(NSButton), frame);
        let _: () = msg_send![&b, setTitle:&*NSString::from_str(title)];
        let _: () = msg_send![&b, setBezelStyle:1usize];
        let _: () = msg_send![&b, setTarget:target];
        let _: () = msg_send![&b, setAction:sel!(change:)];
        let _: () = msg_send![&b, setTag:tag];
        let _: () = msg_send![parent, addSubview:&*b];
        Retained::as_ptr(&b) as Obj
    }
}
unsafe fn popup(parent: Obj, frame: NSRect, items: &[&str], target: Obj, tag: isize) -> Obj {
    unsafe {
        let b: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
        let b: Retained<AnyObject> = msg_send![b, initWithFrame:frame, pullsDown:false];
        for item in items {
            let _: () = msg_send![&b, addItemWithTitle:&*NSString::from_str(item)];
        }
        let _: () = msg_send![&b, setTarget:target];
        let _: () = msg_send![&b, setAction:sel!(change:)];
        let _: () = msg_send![&b, setTag:tag];
        let _: () = msg_send![parent, addSubview:&*b];
        Retained::as_ptr(&b) as Obj
    }
}
unsafe fn toggle(
    parent: Obj,
    x: f64,
    y: f64,
    title: &str,
    target: Obj,
    tag: isize,
    on: bool,
) -> Obj {
    unsafe {
        let s = alloc_view(class!(NSSwitch), rect(x, y, 38., 24.));
        let _: () = msg_send![&s, setTarget:target];
        let _: () = msg_send![&s, setAction:sel!(change:)];
        let _: () = msg_send![&s, setTag:tag];
        let _: () = msg_send![&s, setState:if on {1isize} else {0isize}];
        let _: () = msg_send![&s, setAccessibilityLabel:&*NSString::from_str(title)];
        let _: () = msg_send![parent, addSubview:&*s];
        Retained::as_ptr(&s) as Obj
    }
}
pub(crate) unsafe fn card(parent: Obj, frame: NSRect) {
    unsafe {
        let b = alloc_view(class!(NSBox), frame);
        let _: () = msg_send![&b, setBoxType:4usize]; // NSBoxCustom
        let _: () = msg_send![&b, setTransparent:false];
        let _: () = msg_send![&b, setTitlePosition:0usize];
        let edge: Obj = msg_send![class!(NSColor), separatorColor];
        let _: () = msg_send![&b, setBorderColor:edge];
        let _: () = msg_send![&b, setBorderWidth:0.5f64];
        let _: () = msg_send![&b, setCornerRadius:12f64];
        let c: Obj = msg_send![class!(NSColor), controlBackgroundColor];
        let _: () = msg_send![&b, setFillColor:c];
        let _: () = msg_send![parent, addSubview:&*b];
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    General,
    MenuBar,
    Windows,
    Mosaic,
    Shortcuts,
}

const SETTINGS_SECTIONS: [(SettingsPage, &str, &str); 5] = [
    (SettingsPage::General, "General", "gearshape"),
    (SettingsPage::MenuBar, "Barra de menús", "menubar.rectangle"),
    (SettingsPage::Windows, "Ventanas", "macwindow"),
    (SettingsPage::Mosaic, "Mosaico", "rectangle.split.2x2"),
    (SettingsPage::Shortcuts, "Atajos", "keyboard"),
];
const SETTINGS_ACTIONS: [(&str, &str); 2] = [("Acerca de", "info.circle"), ("Salir", "power")];
unsafe fn build_navigation(parent: Obj, frame: NSRect, target: Obj, footer: bool) -> Obj {
    unsafe {
        let table = alloc_view(
            class!(NSTableView),
            rect(0., 0., frame.size.width, frame.size.height),
        );
        let column: Allocated<AnyObject> = msg_send![class!(NSTableColumn), alloc];
        let column: Retained<AnyObject> =
            msg_send![column, initWithIdentifier:&*NSString::from_str("section")];
        let _: () = msg_send![&column, setWidth:frame.size.width];
        let _: () = msg_send![&table, addTableColumn:&*column];
        let _: () = msg_send![&table, setHeaderView:ptr::null::<AnyObject>()];
        let _: () = msg_send![&table, setStyle:3isize]; // NSTableViewStyleSourceList
        let _: () = msg_send![&table, setRowHeight:36f64];
        let _: () = msg_send![&table, setIntercellSpacing:NSSize::new(0., 4.)];
        let clear: Obj = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![&table, setBackgroundColor:clear];
        let _: () = msg_send![&table, setTag:if footer {1isize} else {0isize}];
        let _: () = msg_send![&table, setAllowsEmptySelection:footer];
        let _: () = msg_send![&table, setDataSource:target];
        let _: () = msg_send![&table, setDelegate:target];
        let _: () = msg_send![&table, setAccessibilityLabel:&*NSString::from_str(if footer {crate::i18n::tr("Aplicación")} else {crate::i18n::tr("Secciones de ajustes")})];
        let scroll = alloc_view(class!(NSScrollView), frame);
        let _: () = msg_send![&scroll, setDrawsBackground:false];
        let _: () = msg_send![&scroll, setHasVerticalScroller:false];
        let _: () = msg_send![&scroll, setHasHorizontalScroller:false];
        let _: () = msg_send![&scroll, setDocumentView:&*table];
        let _: () = msg_send![parent, addSubview:&*scroll];
        if !footer {
            let indices: Obj = msg_send![class!(NSIndexSet), indexSetWithIndex:0usize];
            let _: () = msg_send![&table, selectRowIndexes:indices, byExtendingSelection:false];
        }
        Retained::as_ptr(&table) as Obj
    }
}
extern "C-unwind" fn navigation_rows(_: Obj, _: Sel, table: Obj) -> isize {
    unsafe {
        let footer: isize = msg_send![table, tag];
        if footer == 1 {
            SETTINGS_ACTIONS.len() as isize
        } else {
            SETTINGS_SECTIONS.len() as isize
        }
    }
}
extern "C-unwind" fn navigation_view(_: Obj, _: Sel, table: Obj, _: Obj, row: isize) -> Obj {
    unsafe {
        let footer: isize = msg_send![table, tag];
        let (title, symbol) = if footer == 1 {
            SETTINGS_ACTIONS[row as usize]
        } else {
            let (_, title, symbol) = SETTINGS_SECTIONS[row as usize];
            (title, symbol)
        };
        let title = crate::i18n::tr(title);
        let cell = alloc_view(class!(NSTableCellView), rect(0., 0., 184., 36.));
        let field = label(
            Retained::as_ptr(&cell) as Obj,
            rect(40., 7., 132., 22.),
            title,
            13.,
            0.,
            false,
        );
        let _: () = msg_send![&cell, setTextField:field];
        if footer != 1 {
            preferences::badge(Retained::as_ptr(&cell) as Obj, 7., 6., symbol, row as usize);
        } else {
            let image = alloc_view(class!(NSImageView), rect(10., 9., 18., 18.));
            let icon: Obj = msg_send![class!(NSImage), imageWithSystemSymbolName:&*NSString::from_str(symbol), accessibilityDescription:&*NSString::from_str(title)];
            let _: () = msg_send![&image, setImage:icon];
            let tint: Obj = msg_send![class!(NSColor), secondaryLabelColor];
            let _: () = msg_send![&image, setContentTintColor:tint];
            let _: () = msg_send![&cell, addSubview:&*image];
            let _: () = msg_send![&cell, setImageView:&*image];
        }
        msg_send![Retained::into_raw(cell), autorelease]
    }
}
extern "C-unwind" fn navigation_selected(_: Obj, _: Sel, notification: Obj) {
    unsafe {
        let table: Obj = msg_send![notification, object];
        let row: isize = msg_send![table, selectedRow];
        if row < 0 {
            return;
        }
        let footer: isize = msg_send![table, tag];
        if footer == 1 {
            let _: () = msg_send![table, deselectAll:ptr::null::<AnyObject>()];
            if row == 0 {
                with_app(|a| a.show_about());
            } else {
                quit(ptr::null_mut(), sel!(quit:), ptr::null_mut());
            }
        } else {
            with_app(|a| {
                // A notification from an old sidebar can arrive after a reflow.
                if table == a.settings_navigation {
                    a.settings_page(row as usize);
                }
            });
        }
    }
}
const SETTINGS_CHROME_HEIGHT: f64 = 180.;
fn permission_extra_height() -> f64 {
    if crate::window_move::interactive_moves() {
        30.
    } else {
        0.
    }
}
fn capture_status_text(granted: bool, enabled: bool) -> &'static str {
    match (granted, enabled) {
        (true, true) => "● Grabación de pantalla autorizada",
        (true, false) => "● Grabación permitida · efecto desactivado",
        (false, true) => "○ Falta permiso para ocultar el recorrido",
        (false, false) => "○ Grabación de pantalla opcional",
    }
}
fn settings_shortcuts_height() -> f64 {
    if crate::window_move::interactive_moves() {
        826.
    } else {
        740.
    }
}
const SETTINGS_WINDOWS_HEIGHT: f64 = 548. + 366.;
const SETTINGS_GENERAL_HEIGHT: f64 = 548.;

fn settings_tile_height(width: f64) -> f64 {
    let columns = if width >= 560. { 4 } else { 3 };
    let rows = crate::tiling::Layout::ALL.len().div_ceil(columns);
    smart::HEIGHT + 1236. + rows.saturating_sub(2) as f64 * 108.
}

fn settings_origin(visible: NSRect, frame: NSRect) -> NSPoint {
    let fit = |start: f64, length: f64, origin: f64, size: f64| {
        let room = (length - size).max(0.);
        if (start..start + length).contains(&(origin + size / 2.)) {
            origin.clamp(start, start + room)
        } else {
            start + room / 2.
        }
    };
    NSPoint::new(
        fit(
            visible.origin.x,
            visible.size.width,
            frame.origin.x,
            frame.size.width,
        ),
        fit(
            visible.origin.y,
            visible.size.height,
            frame.origin.y,
            frame.size.height,
        ),
    )
}
fn settings_window_size(visible: NSSize) -> NSSize {
    NSSize::new(
        (visible.width - 48.).clamp(700., 940.),
        (visible.height - 44.).clamp(568., 744.),
    )
}

// Preserve native point sizes and top alignment, even when a page is shorter
// than its viewport. Only genuine overflow needs scrolling.
unsafe fn finish_settings_scroll(scroll: Obj, document: Obj) {
    unsafe {
        let clip: Obj = msg_send![scroll, contentView];
        let viewport: NSRect = msg_send![clip, bounds];
        let mut frame: NSRect = msg_send![document, frame];
        let extra = (viewport.size.height - frame.size.height).max(0.);
        if extra > 0. {
            frame.size.height += extra;
            let _: () = msg_send![document, setFrame:frame];
            let children: Obj = msg_send![document, subviews];
            let count: usize = msg_send![children, count];
            for i in 0..count {
                let child: Obj = msg_send![children, objectAtIndex:i];
                let mut frame: NSRect = msg_send![child, frame];
                frame.origin.y += extra;
                let _: () = msg_send![child, setFrame:frame];
            }
        }
        let _: () = msg_send![scroll, setDocumentView:document];
        let _: () = msg_send![clip, scrollToPoint:NSPoint::new(0., (frame.size.height - viewport.size.height).max(0.))];
        let _: () = msg_send![scroll, reflectScrolledClipView:clip];
    }
}

fn settings_tile_geometry(width: f64) -> (f64, Vec<NSRect>) {
    let columns = if width >= 560. { 4 } else { 3 };
    let height = settings_tile_height(width);
    let card_width = (width - 16. - (columns - 1) as f64 * 16.) / columns as f64;
    let cards = (0..crate::tiling::Layout::ALL.len())
        .map(|i| {
            rect(
                8. + (i % columns) as f64 * (card_width + 16.),
                height - smart::HEIGHT - 477. - (i / columns) as f64 * 108.,
                card_width,
                90.,
            )
        })
        .collect();
    (height, cards)
}
unsafe fn primary_height() -> Option<f64> {
    unsafe {
        let screens: Obj = msg_send![class!(NSScreen), screens];
        let screen: Obj = msg_send![screens, firstObject];
        if screen.is_null() {
            return None;
        }
        let frame: NSRect = msg_send![screen, frame];
        (frame.size.height.is_finite() && frame.size.height > 0.).then_some(frame.size.height)
    }
}
impl App {
    fn refresh_workspace(&mut self) {
        self.ensure_desktop_observer();
        self.update_tile_timer();
        // The retained settings panel can be closed for days. Only a visible
        // panel needs to solve all eight layout choices on app activation.
        let visible = self.settings_visible();
        if visible {
            self.refresh_tile_controls();
        }
        self.refresh_space_display(visible);
        self.refresh_permission();
        self.update_window();
        self.settle_focus();
    }

    fn dismiss_layout_picker(&mut self) {
        self.layout_picker = None;
        self.hover_resume = Instant::now() + Duration::from_millis(300);
        self.update_tile_timer();
    }

    unsafe fn new(target: Retained<AnyObject>) -> Self {
        unsafe {
            let defaults: Retained<AnyObject> =
                msg_send![class!(NSUserDefaults), standardUserDefaults];
            let mut app = Self::build(target, defaults);
            app.updater = Updater::new();
            app.ensure_desktop_observer();
            crate::desktop_mode::refresh();
            app.tile_manager
                .set_presentation(crate::desktop_mode::current());
            app.paint_bar_background(app.bar_background());
            app.refresh_spaces();
            app.update_window();
            app.configure_hover();
            app.configure_tiling();
            if !app.permission_trusted && app.wants_accessibility() {
                app.watch_permission();
            }
            app
        }
    }
    unsafe fn build(target: Retained<AnyObject>, defaults: Retained<AnyObject>) -> Self {
        unsafe {
            let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
            let status: Retained<AnyObject> = msg_send![bar, statusItemWithLength:-1f64];
            let b: Obj = msg_send![&status, button];
            let font: Obj =
                msg_send![class!(NSFont), monospacedDigitSystemFontOfSize:13f64, weight:0.23f64];
            let _: () = msg_send![b, setFont:font];
            let _: () = msg_send![b, setTarget:&*target];
            let _: () = msg_send![b, setAction:sel!(statusClick:)];
            let _: usize = msg_send![b, sendActionOn:((1usize << 2) | (1usize << 4))];
            let _: () = msg_send![b, setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr("AMSpace · menú de acciones"))];
            let border = window(rect(0., 0., 100., 100.), 128);
            let clear: Obj = msg_send![class!(NSColor), clearColor];
            let _: () = msg_send![&border, setBackgroundColor:clear];
            let _: () = msg_send![&border, setOpaque:false];
            let _: () = msg_send![&border, setHasShadow:false];
            let _: () = msg_send![&border, setIgnoresMouseEvents:true];
            let _: () = msg_send![&border, setLevel:3isize];
            let _: () = msg_send![&border, setCollectionBehavior:BORDER_COLLECTION_BEHAVIOR];
            let _: () = msg_send![&border, setHidesOnDeactivate:false];
            let _: () = msg_send![&border, setAnimationBehavior:2isize];
            let v: Obj = msg_send![&border, contentView];
            let _: () = msg_send![v, setWantsLayer:true];
            let saved: Obj = msg_send![&defaults, objectForKey:&*NSString::from_str("width")];
            let width = if saved.is_null() {
                2.
            } else {
                model::thickness(number(Retained::as_ptr(&defaults) as Obj, "width"))
            };
            let saved_color: Obj = msg_send![&defaults, objectForKey:&*NSString::from_str("red")];
            let rgb = if saved_color.is_null() {
                [0.42, 0.48, 0.95]
            } else {
                ["red", "green", "blue"].map(|k| {
                    let n = number(Retained::as_ptr(&defaults) as Obj, k);
                    if n.is_finite() { n.clamp(0., 1.) } else { 0.5 }
                })
            };
            // The strip follows the very same persisted border color, so one
            // preference read seeds both the border layer and the tabs.
            let mut tile_manager = crate::tile_manager::Manager::with_tab_target(target.clone());
            tile_manager.set_tab_accent(rgb);
            tile_manager.set_resize_bounce(
                crate::tile_manager::pref(
                    Retained::as_ptr(&defaults) as Obj,
                    crate::tile_manager::BOUNCE_PREF,
                ) == 1,
            );
            Self {
                border_enabled: value(Retained::as_ptr(&defaults) as Obj, "border"),
                border_paint: None,
                status_detail: String::new(),
                status_appearance: None,
                screen_configuration: screen_configuration(),
                border_clip: None,
                border_retry_pending: false,
                flash_enabled: crate::tile_manager::pref_or(
                    Retained::as_ptr(&defaults) as Obj,
                    "flash",
                    1,
                ) != 0,
                flash_switch: ptr::null_mut(),
                animate_switch: ptr::null_mut(),
                bounce_switch: ptr::null_mut(),
                flash: Default::default(),
                flash_panel: None,
                hover_enabled: value(Retained::as_ptr(&defaults) as Obj, "hover"),
                raise_enabled: value(Retained::as_ptr(&defaults) as Obj, "raise"),
                tile_manager,
                tile_active: false,
                tile_clock: tiling_delivery::Clock::new(target.clone()),
                tile_observers: Default::default(),
                tile_observer_queued: false,
                tile_ws_covered: false,
                tile_fallback_at: None,
                tile_mouse: None,
                tiling_paused: false,
                pause_button: ptr::null_mut(),
                tab_menu: None,
                guide: None,
                feedback_panel: None,
                notice: None,
                tab_shortcuts_switch: ptr::null_mut(),
                shortcuts: Default::default(),
                shortcut_config: None,
                shortcut_status: ptr::null_mut(),
                shortcut_fields: vec![],
                activity: activity::Activity::default(),
                transfer: None,
                transfer_history: Default::default(),
                transfer_feedback_at: None,
                last_tiling_feedback: String::new(),
                layout_picker: None,
                picker_settings: None,
                picker_hint: ptr::null_mut(),
                picker_mods: ptr::null_mut(),
                picker_keys: ptr::null_mut(),
                picker_suggestions: ptr::null_mut(),
                picker_apply: ptr::null_mut(),
                suggested_shortcuts: Vec::new(),
                tile_space: None,
                tile_controls: vec![],
                tile_choices: vec![],
                tile_preview_portrait: None,
                tile_grid_window: None,
                scenes: None,
                scene_restore: None,
                scene_prompt_open: false,
                tile_grid_fields: vec![],
                tile_grid_status: ptr::null_mut(),
                tile_grid_toggle: ptr::null_mut(),
                custom_name: ptr::null_mut(),
                custom_menu: ptr::null_mut(),
                custom_preview: ptr::null_mut(),
                custom_info: ptr::null_mut(),
                custom_apply: ptr::null_mut(),
                custom_delete: ptr::null_mut(),
                custom_display: None,
                custom_templates: vec![],
                tile_rules_window: None,
                tile_rules_scroll: ptr::null_mut(),
                tile_rule_ids: vec![],
                pending_focus: None,
                focus_target: None,
                raise_switch: ptr::null_mut(),
                defaults,
                target,
                status,
                status_buttons: vec![],
                status_ids: vec![],
                desktop_preview: Default::default(),
                desktop_privacy: Default::default(),
                switching: None,
                hover_resume: Instant::now(),
                explicit_focus_point: None,
                border,
                settings: None,
                settings_timer: None,
                about: None,
                updater: None,
                updates_switch: ptr::null_mut(),
                tabs: ptr::null_mut(),
                settings_navigation: ptr::null_mut(),
                settings_jump: ptr::null_mut(),
                page_title: ptr::null_mut(),
                page_subtitle: ptr::null_mut(),
                border_sample: ptr::null_mut(),
                space_page: ptr::null_mut(),
                space_scroll: ptr::null_mut(),
                space_rows: vec![],
                space_controls: vec![],
                width,
                rgb,
                observer: None,
                desktop_observer: None,
                presentation_timer: None,
                observed_window: None,
                observed_pid: 0,
                tracked: None,
                border_suppressed: false,
                border_space_pause: Default::default(),
                settle_queued: false,
                hover_timer: None,
                hover_wake: None,
                hover_monitor_unavailable: false,
                last_mouse: NSPoint::new(-1., -1.),
                mouse_since: Instant::now(),
                hover_probe: Default::default(),
                sleeping: false,
                last_title: String::new(),
                permission: ptr::null_mut(),
                capture_status: ptr::null_mut(),
                permission_trusted: ax::trusted(),
                permission_deadline: None,
                width_label: ptr::null_mut(),
                login: ptr::null_mut(),
                preview: ptr::null_mut(),
                feedback: ptr::null_mut(),
                border_switch: ptr::null_mut(),
                hover_switch: ptr::null_mut(),
                slider: ptr::null_mut(),
            }
        }
    }
    fn save(&self) {
        unsafe {
            for (k, v) in [
                ("border", self.border_enabled),
                ("hover", self.hover_enabled),
                ("raise", self.raise_enabled),
                ("flash", self.flash_enabled),
            ] {
                let _: () = msg_send![&self.defaults, setBool:v, forKey:&*NSString::from_str(k)];
            }
            let _: () = msg_send![&self.defaults, setDouble:self.width, forKey:ns_string!("width")];
        }
    }
    fn ensure_desktop_observer(&mut self) {
        if !ax::trusted() {
            return;
        }
        let pid = ax::DesktopObserver::dock_pid();
        if self
            .desktop_observer
            .as_ref()
            .is_some_and(|observer| Some(observer.pid) == pid)
        {
            return;
        }
        self.desktop_observer = None;
        self.desktop_observer = pid.and_then(ax::DesktopObserver::new);
    }
    fn update_presentation_timer(&mut self) {
        unsafe {
            if !crate::desktop_mode::active() || self.sleeping {
                if let Some(timer) = self.presentation_timer.take() {
                    let _: () = msg_send![&timer, invalidate];
                }
                return;
            }
            if self.presentation_timer.is_some() {
                return;
            }
            // Only while presentation mode is active. Ordinary tiling/focus
            // reuses its existing compositor snapshots to detect entry.
            let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval:0.2f64, target:&*self.target, selector:sel!(presentationTick:), userInfo:ptr::null::<AnyObject>(), repeats:true];
            let _: () = msg_send![&timer, setTolerance:0.03f64];
            let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
            add_common_timer(run, &timer);
            self.presentation_timer = Some(timer);
        }
    }
    fn settings_visible(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|w| unsafe { msg_send![w, isVisible] })
    }
    fn refresh_spaces(&mut self) {
        self.refresh_space_display(self.settings_visible());
    }
    fn refresh_space_display(&mut self, settings: bool) {
        self.apply_space_snapshot(spaces::snapshot(), settings);
    }
    fn apply_space_snapshot(&mut self, s: spaces::Snapshot, settings: bool) -> bool {
        if let Some(id) = s.active.and_then(|i| s.desktops.get(i))
            && self.activity.marks.remove(id).is_some()
        {
            self.status_appearance = None;
        }
        unsafe {
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let show_tooltips = value(defaults, "desktopPreview.disabled");
            let appearance = space_style::Appearance::read(&s, defaults, show_tooltips);
            if settings && !self.preview.is_null() {
                let title = space_style::render(&s, Retained::as_ptr(&self.defaults) as Obj);
                let current: Obj = msg_send![self.preview, attributedStringValue];
                let equal: bool = msg_send![current, isEqualToAttributedString:&*title];
                if !equal {
                    let _: () = msg_send![self.preview, setAttributedStringValue:&*title];
                }
            }
            if settings {
                self.refresh_space_rows(false);
            }
            // App activation often leaves the menu identical. AppKit symbol
            // attachments have object identity, so comparing attributed titles
            // after rebuilding them still triggers avoidable redraws.
            if self.status_ids == s.desktops
                && self.last_title == s.title
                && self.status_detail == s.detail
                && self.status_appearance.as_ref() == Some(&appearance)
            {
                return false;
            }
            self.refresh_status_buttons(&s, show_tooltips);
            self.last_title = s.title;
            self.status_appearance = Some(appearance);
            let b: Obj = msg_send![&self.status, button];
            if show_tooltips {
                let _: () = msg_send![b, setToolTip:&*NSString::from_str(&s.detail)];
            } else {
                let _: () = msg_send![b, setToolTip:ptr::null::<AnyObject>()];
            }
            let _: () = msg_send![b, setAccessibilityLabel:&*NSString::from_str(&crate::tr_format!("{} · clic derecho para el menú", "{} · right-click for the menu", s.detail))];
            self.status_detail = s.detail;
            true
        }
    }
    fn refresh_status_buttons(&mut self, snapshot: &spaces::Snapshot, show_tooltips: bool) {
        unsafe {
            let parent: Obj = msg_send![&self.status, button];
            let compact = snapshot.desktops.len() > 9 || snapshot.desktops.is_empty();
            let count = if compact { 1 } else { snapshot.desktops.len() };
            let width = if compact { 70. } else { 24. };
            let frame: NSRect = msg_send![parent, bounds];
            if self.status_ids != snapshot.desktops || self.status_buttons.len() != count {
                self.desktop_preview.hide();
                for button in self.status_buttons.drain(..) {
                    let _: () = msg_send![&button, removeFromSuperview];
                }
                self.status_ids = snapshot.desktops.clone();
                let _: () = msg_send![parent, setTitle:&*NSString::from_str("")];
                let _: () = msg_send![&self.status, setLength:width * count as f64];
                let desktops: &[u64] = if compact { &[0] } else { &snapshot.desktops };
                for (index, &desktop) in desktops.iter().enumerate() {
                    let button = alloc_view(
                        desktop_button_class(),
                        rect(index as f64 * width, 0., width, frame.size.height.max(22.)),
                    );
                    let _: () = msg_send![&button, setBordered:false];
                    let _: () = msg_send![&button, setRefusesFirstResponder:true];
                    let _: () = msg_send![&button, setFocusRingType:1usize];
                    let _: () = msg_send![&button, setAutoresizingMask:16usize];
                    let _: () = msg_send![&button, setTarget:&*self.target];
                    let _: () = msg_send![&button, setAction:if compact {sel!(desktopMenu:)} else {sel!(selectDesktop:)}];
                    let _: () = msg_send![&button, setTag:desktop as isize];
                    let _: () = msg_send![parent, addSubview:&*button];
                    let bounds: NSRect = msg_send![&button, bounds];
                    let info: Obj = msg_send![class!(NSNumber), numberWithUnsignedLongLong:desktop];
                    let tracking: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
                    let tracking: Retained<AnyObject> = msg_send![tracking, initWithRect:bounds, options:(1usize|128usize|512usize), owner:&*self.target, userInfo:info];
                    let _: () = msg_send![&button, addTrackingArea:&*tracking];
                    self.status_buttons.push(button);
                }
            }
            for (index, button) in self.status_buttons.iter().enumerate() {
                let title = if compact {
                    space_style::render(snapshot, Retained::as_ptr(&self.defaults) as Obj)
                } else {
                    space_style::render_desktop(
                        snapshot,
                        Retained::as_ptr(&self.defaults) as Obj,
                        index,
                    )
                };
                let current: Obj = msg_send![button, attributedTitle];
                let equal: bool = msg_send![current, isEqualToAttributedString:&*title];
                if !equal {
                    let _: () = msg_send![button, setAttributedTitle:&*title];
                }
                let dot = self.activity.dot(
                    if compact { 0 } else { snapshot.desktops[index] },
                    &snapshot.desktops,
                );
                let marker = match dot {
                    2 => ns_string!("••"),
                    1 => ns_string!("•"),
                    _ => ns_string!(""),
                };
                let old: Obj = msg_send![button, alternateTitle];
                let same: bool = msg_send![old,isEqualToString:marker];
                if !same {
                    let _: () = msg_send![button,setAlternateTitle:marker];
                    let _: () = msg_send![button,setNeedsDisplay:true];
                }
                let mut label = if compact {
                    crate::i18n::tr("Elegir escritorio").into()
                } else {
                    crate::tr_format!(
                        "Ir al escritorio {}{}",
                        "Go to desktop {}{}",
                        index + 1,
                        if snapshot.active == Some(index) {
                            crate::i18n::tr(", activo")
                        } else {
                            ""
                        }
                    )
                };
                if dot != 0 {
                    label.push_str(crate::i18n::tr(", actividad pendiente"));
                }
                let _: () = msg_send![button, setAccessibilityLabel:&*NSString::from_str(&label)];
                if show_tooltips {
                    let tip = NSString::from_str(&crate::tr_format!(
                        "{label} · clic derecho para el menú",
                        "{label} · right-click for the menu"
                    ));
                    let _: () = msg_send![button, setToolTip:&*tip];
                } else {
                    let _: () = msg_send![button, setToolTip:ptr::null::<AnyObject>()];
                }
            }
        }
    }
    fn desktop_privacy_enabled(&self) -> bool {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        crate::tile_manager::pref(defaults, "desktop.privacy") != 0
    }

    fn refresh_desktop_privacy(&mut self) {
        let enabled = self.desktop_privacy_enabled();
        self.desktop_privacy
            .update(enabled, &self.screen_configuration);
    }

    fn status_menu(&self, include_desktops: bool) -> Retained<AnyObject> {
        use crate::{desktop_icons, i18n::tr};

        unsafe {
            let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
            let _: () = msg_send![&menu, setAutoenablesItems:false];
            let separator = || {
                let item: Retained<AnyObject> = msg_send![class!(NSMenuItem), separatorItem];
                let _: () = msg_send![&menu, addItem:&*item];
            };
            let add = |title: &str, action: Sel, enabled: bool| -> Retained<AnyObject> {
                let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
                let item: Retained<AnyObject> = msg_send![item, initWithTitle:&*NSString::from_str(tr(title)), action:action, keyEquivalent:ns_string!("")];
                let _: () = msg_send![&item, setTarget:&*self.target];
                let _: () = msg_send![&item, setEnabled:enabled];
                let _: () = msg_send![&menu, addItem:&*item];
                item
            };
            if include_desktops {
                let target = Retained::as_ptr(&self.target) as Obj;
                let menu_ptr = Retained::as_ptr(&menu) as Obj;
                desktop_menu_update(target, sel!(menuNeedsUpdate:), menu_ptr);
                let count: isize = msg_send![&menu, numberOfItems];
                if count != 0 {
                    separator();
                }
            }
            let private = self.desktop_privacy_enabled();
            let desktop_controls = desktop_icons::supported();
            if desktop_controls {
                use desktop_icons::{Error, Item};
                let header: Retained<AnyObject> = msg_send![
                    class!(NSMenuItem), sectionHeaderWithTitle:&*NSString::from_str(tr("Visibilidad habitual del escritorio"))
                ];
                let _: () = msg_send![&menu, addItem:&*header];
                for (item, state) in desktop_icons::visibility() {
                    let (title, action) = match item {
                        Item::Icons => (
                            match state {
                                Ok(_) => "Ocultar iconos de Finder",
                                Err(Error::Managed) => "Iconos de Finder (ajuste gestionado)",
                                Err(Error::Unavailable) => "Iconos de Finder (no disponible)",
                            },
                            sel!(setDesktopIcons:),
                        ),
                        Item::Widgets => (
                            match state {
                                Ok(_) => "Ocultar widgets del escritorio",
                                Err(Error::Managed) => "Widgets del escritorio (ajuste gestionado)",
                                Err(Error::Unavailable) => "Widgets del escritorio (no disponible)",
                            },
                            sel!(setDesktopWidgets:),
                        ),
                    };
                    let row = add(title, action, state.is_ok());
                    let _: () = msg_send![&row, setTag:isize::from(matches!(state, Ok(false)))];
                    let _: () = msg_send![&row, setState:isize::from(matches!(state, Ok(true)))];
                }
                if !private && desktop_items_temporarily_revealed() {
                    let note: Retained<AnyObject> = msg_send![
                        class!(NSMenuItem), sectionHeaderWithTitle:&*NSString::from_str(tr("«Mostrar escritorio» revela los elementos"))
                    ];
                    let _: () = msg_send![&menu, addItem:&*note];
                }
                separator();
            }
            let privacy = add(
                "Escritorio privado para grabar",
                sel!(setDesktopPrivacy:),
                true,
            );
            let _: () = msg_send![&privacy, setState:isize::from(private)];
            let _: () = msg_send![&privacy, setTag:isize::from(!private)];
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let mosaic = crate::tile_manager::pref(defaults, "tile.enabled") != 0;
            if mosaic {
                add(
                    if self.tiling_paused {
                        "Reanudar Mosaico"
                    } else {
                        "Pausar Mosaico"
                    },
                    sel!(toggleMosaicPause:),
                    true,
                );
            }
            separator();
            add("Ajustes…", sel!(settings:), true);
            add(
                "Buscar actualizaciones…",
                sel!(checkUpdates:),
                self.updater.is_some(),
            );
            add("Instalación y ayuda…", sel!(showGuide:), true);
            separator();
            add("Salir de AMSpace", sel!(quit:), true);
            menu
        }
    }
    fn select_desktop(&mut self, id: u64) {
        if self.sleeping {
            return;
        }
        if self.scene_owns_geometry() {
            return;
        }
        if self.transfer.is_some() {
            self.show_notice(
                crate::i18n::tr(
                    "Espera a que termine el cambio de escritorio o el traslado anterior.",
                ),
                crate::discovery::NoticeKind::Work,
            );
            return;
        }
        if std::env::var_os("AMSPACE_TRACE_SPACES").is_some() {
            eprintln!("spaces: click={id} pending={}", self.switching.is_some());
        }
        if let Some(switch) = self.switching.as_mut() {
            if let Err(error) = switch.retarget(id) {
                self.feedback(error);
            }
            return;
        }
        if let Some(destination) = spaces::destination(id)
            && destination.current == id
        {
            // Confirm on the destination display, not the focused screen.
            self.flash_desktop(Some(destination.display));
            return;
        }
        match space_switch::Switch::start(id) {
            Ok(switch) => self.start_desktop_switch(switch),
            Err(error) => {
                self.show_settings();
                self.feedback(error);
            }
        }
    }
    fn start_desktop_switch(&mut self, switch: space_switch::Switch) {
        self.switching = Some(switch);
        self.layout_picker = None;
        self.tile_manager.space_changed();
        self.pause_border_for_space();
        self.schedule_switch_step();
    }
    fn schedule_switch_step(&self) {
        schedule_switch_timer(Retained::as_ptr(&self.target) as Obj);
    }
    fn step_switch(&mut self) {
        let Some(switch) = self.switching.as_mut() else {
            return;
        };
        match switch.step() {
            Ok(space_switch::Progress::Waiting) => self.schedule_switch_step(),
            result => {
                self.switching = None;
                self.pause_border_for_space();
                self.tile_manager.space_changed();
                self.update_tile_timer();
                self.hover_resume = Instant::now() + Duration::from_millis(400);
                self.refresh_spaces();
                self.update_window();
                if let Err(error) = result {
                    if std::env::var_os("AMSPACE_TRACE_SPACES").is_some() {
                        eprintln!("spaces: {error}");
                    }
                    self.show_settings();
                    self.feedback(error);
                }
            }
        }
    }
    fn pause_border_for_space(&mut self) {
        self.border_space_pause.begin(Instant::now());
        self.pending_focus = None;
        self.focus_target = None;
        self.tracked = None;
        self.observed_window = None;
        self.observer = None;
        self.observed_pid = 0;
        self.border_suppressed = true;
        ws::stop();
        self.hide_border();
        // One replaceable delivery, independent of tiling being enabled.
        let target = Retained::as_ptr(&self.target) as Obj;
        schedule_app_callback(
            target,
            sel!(resumeSpaceBorder:),
            crate::border::SpacePause::DELAY.as_secs_f64(),
        );
    }
    fn hide_border(&self) {
        unsafe {
            let _: () = msg_send![&self.border, orderOut:ptr::null::<AnyObject>()];
        }
    }
    fn clear_panel_overlays(&mut self) {
        // A transparent NSPanel is still a full-size, higher-level window.
        // Remove it from the window list, including any queued focus claim.
        self.supersede_pointer_focus();
        self.border_suppressed = true;
        self.hide_border();
        self.hide_flash();
        self.desktop_preview.hide();
        self.dismiss_notice();
    }
    fn protect_panel_host(&mut self, bundle: &str) -> bool {
        if !crate::system_panels::protected_host(bundle) {
            return false;
        }
        self.clear_panel_overlays();
        self.observer = None;
        self.observed_window = None;
        self.observed_pid = 0;
        self.tracked = None;
        ws::stop();
        true
    }
    fn overlays_blocked() -> bool {
        crate::desktop_mode::current() == crate::desktop_mode::Mode::Authentication
            || focus::secure_input()
            || activity::front()
                .and_then(crate::tile_rules::application_id)
                .as_deref()
                .is_some_and(crate::system_panels::protected_host)
    }
    /// Soft full-screen frame for a reselected desktop. One lazily created
    /// panel, two replaceable one-shot deliveries and no polling timer.
    fn flash_desktop(&mut self, display: Option<u32>) {
        if !self.flash_enabled || Self::overlays_blocked() {
            return;
        }
        unsafe {
            let screen: Obj = if let Some(display) = display {
                let screens: Obj = msg_send![class!(NSScreen), screens];
                let count: usize = msg_send![screens, count];
                let Some(screen) = (0..count).find_map(|index| {
                    let screen: Obj = msg_send![screens, objectAtIndex:index];
                    let description: Obj = msg_send![screen, deviceDescription];
                    let number: Obj =
                        msg_send![description, objectForKey:ns_string!("NSScreenNumber")];
                    let id: u32 = msg_send![number, unsignedIntValue];
                    (id == display).then_some(screen)
                }) else {
                    return;
                };
                screen
            } else {
                msg_send![class!(NSScreen), mainScreen]
            };
            if screen.is_null() {
                return;
            }
            let now = Instant::now();
            let fresh = !self.flash.pending(now);
            self.flash.begin(now);
            // Keep all four sides below the system menu bar.
            let frame: NSRect = msg_send![screen, visibleFrame];
            let panel = self.flash_panel.get_or_insert_with(|| {
                let panel: Allocated<AnyObject> = msg_send![class!(NSPanel), alloc];
                let panel: Retained<AnyObject> = msg_send![panel, initWithContentRect:frame, styleMask:128usize, backing:2usize, defer:false];
                let _: () = msg_send![&panel, setReleasedWhenClosed:false];
                let _: () = msg_send![&panel, setOpaque:false];
                let clear: Obj = msg_send![class!(NSColor), clearColor];
                let _: () = msg_send![&panel, setBackgroundColor:clear];
                let _: () = msg_send![&panel, setLevel:3isize];
                let _: () = msg_send![&panel, setCollectionBehavior:BORDER_COLLECTION_BEHAVIOR];
                let _: () = msg_send![&panel, setIgnoresMouseEvents:true];
                let _: () = msg_send![&panel, setHasShadow:false];
                let _: () = msg_send![&panel, setHidesOnDeactivate:false];
                let v: Obj = msg_send![&panel, contentView];
                let _: () = msg_send![v, setWantsLayer:true];
                let layer: Obj = msg_send![v, layer];
                let rgb = crate::border::Flash::RGB;
                let c = color(rgb[0], rgb[1], rgb[2], 0.9);
                let cg: *const crate::native::CgColor = msg_send![c, CGColor];
                let _: () = msg_send![layer, setBorderColor:cg];
                let _: () = msg_send![layer, setBorderWidth:crate::border::Flash::WIDTH];
                let _: () = msg_send![layer, setCornerRadius:crate::border::Flash::CORNER];
                panel
            });
            let _: () = msg_send![class!(CATransaction), begin];
            let _: () = msg_send![class!(CATransaction), setDisableActions:true];
            let _: () = msg_send![&**panel, setFrame:frame, display:true];
            let _: () = msg_send![class!(CATransaction), commit];
            let _: () = msg_send![class!(CATransaction), flush];
            let target = Retained::as_ptr(&self.target) as Obj;
            if fresh {
                let _: () = msg_send![&**panel, setAlphaValue:0f64];
                let _: () = msg_send![&**panel, orderFrontRegardless];
                let _: () = msg_send![class!(NSAnimationContext), beginGrouping];
                let context: Obj = msg_send![class!(NSAnimationContext), currentContext];
                let _: () = msg_send![context, setDuration:crate::border::Flash::FADE_IN];
                let animator: Obj = msg_send![&**panel, animator];
                let _: () = msg_send![animator, setAlphaValue:1f64];
                let _: () = msg_send![class!(NSAnimationContext), endGrouping];
            }
            let fade_at = crate::border::Flash::HOLD.as_secs_f64() - crate::border::Flash::FADE_OUT;
            schedule_app_callback(target, sel!(fadeFlash:), fade_at);
            schedule_app_callback(
                target,
                sel!(hideFlash:),
                crate::border::Flash::HOLD.as_secs_f64(),
            );
        }
    }
    fn fade_flash(&self) {
        let Some(panel) = &self.flash_panel else {
            return;
        };
        unsafe {
            let _: () = msg_send![class!(NSAnimationContext), beginGrouping];
            let context: Obj = msg_send![class!(NSAnimationContext), currentContext];
            let _: () = msg_send![context, setDuration:crate::border::Flash::FADE_OUT];
            let animator: Obj = msg_send![&**panel, animator];
            let _: () = msg_send![animator, setAlphaValue:0f64];
            let _: () = msg_send![class!(NSAnimationContext), endGrouping];
        }
    }
    fn hide_flash(&mut self) {
        self.flash = Default::default();
        if let Some(panel) = &self.flash_panel {
            unsafe {
                let _: () = msg_send![&**panel, setAlphaValue:0f64];
                let _: () = msg_send![&**panel, orderOut:ptr::null::<AnyObject>()];
            }
        }
    }
    fn update_window(&mut self) {
        // Disabled/suspended tracking has no consumer for a pending focus
        // claim. A late geometry/settle delivery must not carry it into wake.
        if self.sleeping || (!self.border_enabled && !self.hover_enabled) {
            self.focus_target = None;
        }
        if self.border_space_pause.pending(Instant::now()) {
            self.hide_border();
            return;
        }
        if crate::desktop_mode::active() {
            self.hide_border();
            return;
        }
        if self.switching.is_some() {
            self.hide_border();
            return;
        }
        let front = activity::front();
        let bundle = front.and_then(crate::tile_rules::application_id);
        if bundle
            .as_deref()
            .is_some_and(|id| self.protect_panel_host(id))
        {
            // XPC panels sometimes activate before publishing a compositor row.
            if bundle.as_deref().is_some_and(crate::system_panels::agent) {
                crate::desktop_mode::refresh();
            }
            return;
        }
        self.border_suppressed = false;
        if self.sleeping || !self.border_enabled || !ax::trusted() || front.is_none() {
            self.observer = None;
            self.observed_window = None;
            self.observed_pid = 0;
            self.tracked = None;
            ws::stop();
            self.hide_border();
            return;
        }
        {
            let pid = front.unwrap();
            // Application activation can temporarily report its former key
            // window. Keep the existing border until the bounded focus delivery
            // finishes, rather than flashing a border on that intermediate one.
            if self
                .pending_focus
                .as_ref()
                .is_some_and(|pending| pending.pid == pid)
            {
                if focus::secure_input() || ax::protected_focus_elements(pid, false) {
                    self.clear_panel_overlays();
                    return;
                }
                self.update_border_geometry();
                return;
            }
            if pid == std::process::id() as i32 {
                self.tracked = None;
                ws::stop();
                self.hide_border();
                return;
            }
            if self.focus_target.is_some_and(|(owner, _, _)| owner != pid) {
                self.focus_target = None;
            }
            let Some(mut candidates) =
                ws::focus_windows(pid, self.focus_target.map(|(_, id, _)| id))
            else {
                // One bounded retry for a failed compositor query, preserving
                // a same-process border instead of hiding/showing it immediately.
                if self.observed_pid == pid && self.tracked.is_some() && !self.border_retry_pending
                {
                    self.border_retry_pending = true;
                    self.settle_focus();
                } else {
                    self.border_suppressed = true;
                    self.hide_border();
                }
                return;
            };
            self.border_retry_pending = false;
            let mut selected = None;
            let mut selected_element = None;
            // Finder can own the desktop without any key window. Its frontmost
            // visible window (possibly on a different display) is not evidence
            // of keyboard focus when the user clicks the wallpaper or an icon.
            if bundle.as_deref() == Some("com.apple.finder") {
                let focused = ax::focused_id(pid);
                candidates.retain(|window| Some(window.id) == focused);
            }
            for mut candidate in candidates {
                if self.observed_pid == pid && self.tracked.is_some_and(|w| w.id == candidate.id) {
                    candidate.radius = self.tracked.unwrap().radius;
                    selected = Some(candidate);
                    break;
                }
                let element = ax::window_for_id(pid, candidate.id);
                // Missing/unknown subroles occur on real browser windows. Only
                // a positively identified auxiliary role excludes a candidate.
                if element
                    .as_ref()
                    .and_then(|w| ax::attr(w.0, "AXRole"))
                    .is_some_and(|role| ax::auxiliary_window_role(role.0))
                {
                    continue;
                }
                candidate.radius = ws::corner_radius(candidate.id);
                selected = Some(candidate);
                selected_element = element;
                break;
            }
            ws::track_target(selected.map_or(0, |w| w.id));
            let changed =
                self.observed_pid != pid || self.tracked.map(|w| w.id) != selected.map(|w| w.id);
            self.tracked = selected;
            let geometry_fallback = !ws::native_tracking();
            if changed
                || self
                    .observer
                    .as_ref()
                    .is_none_or(|o| o.geometry_fallback != geometry_fallback)
            {
                self.observer = None;
                self.observed_window = selected_element
                    .or_else(|| selected.and_then(|w| ax::window_for_id(pid, w.id)));
                self.observer = ax::Observer::new(
                    pid,
                    self.observed_window.as_ref().map(|w| w.0),
                    geometry_fallback,
                );
                self.observed_pid = pid;
            }
            // Keep the AX observer for the sheet's dismissal. Even a reused
            // window ID can acquire a modal child or a secure focused field.
            if crate::desktop_mode::active()
                || focus::secure_input()
                || ax::protected_focus_elements(pid, false)
            {
                self.clear_panel_overlays();
                return;
            }
            if self
                .observed_window
                .as_ref()
                .is_some_and(|w| ax::flag(w.0, "AXFullScreen") || ax::flag(w.0, "AXMinimized"))
            {
                self.border_suppressed = true;
                self.hide_border();
                return;
            }
            self.update_border_geometry();
        }
    }
    // Hot path: compositor geometry only, no app IPC, no fixed delay or animation.
    fn update_border_geometry(&mut self) {
        if crate::desktop_mode::active() || focus::secure_input() {
            self.hide_border();
            return;
        }
        if self.settings.as_ref().is_some_and(|host| unsafe {
            if !msg_send![host, isVisible] {
                return false;
            }
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let key: Obj = msg_send![app, keyWindow];
            let own = Retained::as_ptr(host) as Obj;
            if key.is_null() || key == own {
                return key == own;
            }
            let parent: Obj = msg_send![key, parentWindow];
            parent == own
        }) {
            self.hide_border();
            return;
        }
        if self.border_suppressed || self.border_space_pause.pending(Instant::now()) {
            self.hide_border();
            return;
        }
        let Some(mut target) = self.tracked else {
            self.hide_border();
            return;
        };
        unsafe {
            let id: isize = msg_send![&self.border, windowNumber];
            ws::set_border(id as u32);
            let Some((bounds, regions)) = ws::visible_border_regions(target.id, id as u32) else {
                self.hide_border();
                return;
            };
            target.frame = bounds;
            self.tracked = Some(target);
            if regions.is_empty() {
                self.hide_border();
                return;
            }
            let p = target.frame.origin;
            let s = target.frame.size;
            // Stroke is entirely INSIDE the real window boundary: no outer gap.
            let Some(height) = primary_height() else {
                self.hide_border();
                return;
            };
            let frame = rect(p.x, height - p.y - s.height, s.width, s.height);
            let geometry_changed = ws::bounds(id as u32) != Some(target.frame);
            let clip_changed = self
                .border_clip
                .as_ref()
                .is_none_or(|(window, frame, old)| {
                    // Unoccluded windows all use the same nil layer mask.
                    // The overlay can follow a move without a CA commit just
                    // to clear a mask that was already absent.
                    if old.as_slice() == [*frame] && regions.as_slice() == [target.frame] {
                        return false;
                    }
                    *window != target.id || *frame != target.frame || *old != regions
                });
            if geometry_changed {
                let _: () = msg_send![class!(CATransaction), begin];
                let _: () = msg_send![class!(CATransaction), setDisableActions:true];
                let _: () = msg_send![&self.border, setFrame:frame, display:true];
            }
            let scale: f64 = msg_send![&self.border, backingScaleFactor];
            let paint = BorderPaint {
                width: self.width,
                rgb: self.rgb,
                radius: target.radius,
                scale,
            };
            let paint_changed = self.border_paint != Some(paint);
            if paint_changed {
                if !geometry_changed {
                    let _: () = msg_send![class!(CATransaction), begin];
                    let _: () = msg_send![class!(CATransaction), setDisableActions:true];
                }
                let view: Obj = msg_send![&self.border, contentView];
                let layer: Obj = msg_send![view, layer];
                let c = color(self.rgb[0], self.rgb[1], self.rgb[2], 0.95);
                let cg: *const crate::native::CgColor = msg_send![c, CGColor];
                let _: () = msg_send![layer, setBorderColor:cg];
                let _: () = msg_send![layer, setBorderWidth:self.width];
                let _: () = msg_send![layer, setCornerRadius:target.radius];
                let _: () = msg_send![layer, setCornerCurve:&*NSString::from_str("continuous")];
                let _: () = msg_send![layer, setContentsScale:scale];
                self.border_paint = Some(paint);
            }
            if clip_changed {
                if !geometry_changed && !paint_changed {
                    let _: () = msg_send![class!(CATransaction), begin];
                    let _: () = msg_send![class!(CATransaction), setDisableActions:true];
                }
                let view: Obj = msg_send![&self.border, contentView];
                let layer: Obj = msg_send![view, layer];
                apply_border_clip(layer, target.frame, &regions);
                self.border_clip = Some((target.id, target.frame, regions));
            }
            if geometry_changed || paint_changed || clip_changed {
                let _: () = msg_send![class!(CATransaction), commit];
                let _: () = msg_send![class!(CATransaction), flush];
            }
            let visible: bool = msg_send![&self.border, isVisible];
            if !visible {
                let _: () = msg_send![&self.border, orderFrontRegardless];
            }
        }
    }
    fn supersede_pointer_focus(&mut self) {
        self.pending_focus = None;
        self.focus_target = None;
        self.hover_resume = Instant::now() + Duration::from_millis(600);
        self.last_mouse = unsafe { msg_send![class!(NSEvent), mouseLocation] };
        self.explicit_focus_point = Some(self.last_mouse);
        self.hover_probe.complete();
    }
    fn settle_focus(&mut self) {
        if self.settle_queued || !self.border_enabled || self.sleeping {
            return;
        }
        self.settle_queued = true;
        // One bounded reconciliation after creation/activation, not a poll.
        schedule_app_callback(Retained::as_ptr(&self.target) as Obj, sel!(settle:), 0.08);
    }
    fn configure_hover(&mut self) {
        self.ensure_desktop_observer();
        self.hover_wake = None;
        self.hover_monitor_unavailable = false;
        unsafe {
            if let Some(t) = self.hover_timer.take() {
                let _: () = msg_send![&t, invalidate];
            }
            let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*self.target, selector:sel!(focusPending:), object:ptr::null::<AnyObject>()];
            self.pending_focus = None;
            self.mouse_since = Instant::now();
            self.hover_probe.reset();
            if self.hover_enabled
                && ax::trusted()
                && !self.sleeping
                && !crate::desktop_mode::active()
            {
                self.start_hover_timer();
            }
        }
    }
    fn start_hover_timer(&mut self) {
        unsafe {
            let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval:0.08f64, target:&*self.target, selector:sel!(hover:), userInfo:ptr::null::<AnyObject>(), repeats:true];
            let _: () = msg_send![&timer, setTolerance:0.03f64];
            let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
            add_common_timer(run, &timer);
            self.hover_timer = Some(timer);
        }
    }
    fn park_hover(&mut self) {
        let target = Retained::as_ptr(&self.target) as Obj;
        if self.hover_timer.is_none() || self.hover_monitor_unavailable {
            return;
        }
        // During continuous motion the timer bounds work; after dwell there
        // are no periodic wakeups. Keep the timer if either monitor is absent.
        let scheduled = std::cell::Cell::new(false);
        self.hover_wake = crate::tile_mouse::Monitor::hover_wake(move || {
            if !scheduled.replace(true) {
                schedule_app_callback(target, sel!(resumeHover:), 0.);
            }
        });
        if self.hover_wake.is_none() {
            self.hover_monitor_unavailable = true;
        } else if let Some(timer) = self.hover_timer.take() {
            unsafe {
                let _: () = msg_send![&timer, invalidate];
            }
        }
    }
    fn hover(&mut self) {
        if !self.hover_enabled
            || self.sleeping
            || self.layout_picker.is_some()
            || self.tab_menu.is_some()
            || self.transfer.is_some()
            || self.switching.is_some()
            || Instant::now() < self.hover_resume
            || self.border_space_pause.pending(Instant::now())
            || crate::desktop_mode::active()
        {
            return;
        }
        if focus::secure_input() {
            // Protected entry can last hours. Resume only on fresh pointer
            // activity, with the usual dwell and secure-state checks.
            self.park_hover();
            return;
        }
        unsafe {
            let point: NSPoint = msg_send![class!(NSEvent), mouseLocation];
            if self.explicit_focus_point == Some(point) {
                self.park_hover();
                return;
            }
            self.explicit_focus_point = None;
            let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
            let flags: usize = msg_send![class!(NSEvent), modifierFlags];
            if buttons != 0 {
                self.focus_target = None;
            }
            if buttons != 0 || flags & (1usize << 19) != 0 {
                self.mouse_since = Instant::now();
                self.hover_probe.reset();
                return;
            }
            if point != self.last_mouse {
                self.last_mouse = point;
                self.mouse_since = Instant::now();
                self.hover_probe.reset();
                return;
            }
            if self.pending_focus.is_some()
                || self.mouse_since.elapsed() < Duration::from_millis(240)
            {
                return;
            }
            if !self.hover_probe.attempt() {
                self.park_hover();
                return;
            }
            if !ax::trusted() {
                self.configure_hover();
                self.hide_border();
                return;
            }
            // Hit-testing excludes our own windows. Having settings active must
            // not block focusing another app after the pointer leaves settings.
            let Some(height) = primary_height() else {
                return;
            };
            let point_ax = NSPoint::new(point.x, height - point.y);
            if self.tile_manager.tab_strip_at(point_ax) {
                return;
            }
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let front: Obj = msg_send![workspace, frontmostApplication];
            let front_pid: i32 = msg_send![front, processIdentifier];
            let Some((w, pid)) = ax::window_at(point_ax, front_pid) else {
                return;
            };
            if (pid != front_pid && ax::pointer_focus_is_protected(front_pid))
                || focus::secure_input()
            {
                return;
            }
            let current: Obj = msg_send![workspace, frontmostApplication];
            let current_pid: i32 = msg_send![current, processIdentifier];
            if front_pid != current_pid {
                return;
            }
            let Some(id) = ax::window_id(w.0) else {
                return;
            };
            if !focus::available() {
                if self.raise_enabled {
                    ax::focus(w.0, pid);
                }
                return;
            }
            let focused = (front_pid == pid).then(|| ax::focused_id(pid)).flatten();
            if !focus::activation_needed(front_pid, focused, pid, id) {
                self.hover_probe.complete();
                self.focus_target = Some((pid, id, Instant::now()));
                self.update_window();
                return;
            }
            let previous = focused.filter(|old| *old != id);
            if let Some(previous) = previous {
                focus::deactivate(pid, previous);
            }
            self.pending_focus = Some(PendingFocus {
                front_pid,
                pid,
                id,
                point,
                verify: false,
                retries: 0,
            });
            let delay = if front_pid == pid { 0.04f64 } else { 0.0f64 };
            schedule_app_callback(
                Retained::as_ptr(&self.target) as Obj,
                sel!(focusPending:),
                delay,
            );
        }
    }
    fn finish_focus(&mut self) {
        let Some(mut pending) = self.pending_focus.take() else {
            return;
        };
        // Reconcile the border after success, cancellation or exhausted retries.
        self.settle_focus();
        unsafe {
            let point: NSPoint = msg_send![class!(NSEvent), mouseLocation];
            let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
            let flags: usize = msg_send![class!(NSEvent), modifierFlags];
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let front: Obj = msg_send![workspace, frontmostApplication];
            let front_pid: i32 = msg_send![front, processIdentifier];
            if self.switching.is_some()
                || self.transfer.is_some()
                || Instant::now() < self.hover_resume
                || self.border_space_pause.pending(Instant::now())
                || !self.hover_enabled
                || !ax::trusted()
                || self.sleeping
                || front_pid != pending.front_pid
                || point != pending.point
                || buttons != 0
                || flags & (1usize << 19) != 0
                || focus::secure_input()
                || crate::desktop_mode::active()
            {
                // Cancellation cannot activate or reorder the previous window.
                return;
            }
            let Some(height) = primary_height() else {
                return;
            };
            let point_ax = NSPoint::new(point.x, height - point.y);
            if self.tile_manager.tab_strip_at(point_ax) {
                return;
            }
            let Some((window, pid)) = ax::window_at(point_ax, front_pid) else {
                return;
            };
            if pid != pending.pid || ax::window_id(window.0) != Some(pending.id) {
                // A floating window or layout may have moved under a stationary
                // pointer during the delay. Never activate the obsolete surface.
                self.hover_probe.reset();
                self.mouse_since = Instant::now();
                return;
            }
            if (pid != front_pid && ax::pointer_focus_is_protected(front_pid))
                || focus::secure_input()
            {
                return;
            }
            let current: Obj = msg_send![workspace, frontmostApplication];
            let current_pid: i32 = msg_send![current, processIdentifier];
            if front_pid != current_pid {
                return;
            }
            if pending.verify {
                let reported = ax::focused_id(pending.pid);
                if reported == Some(pending.id) {
                    self.hover_probe.complete();
                    self.focus_target = Some((pending.pid, pending.id, Instant::now()));
                    self.update_window();
                    return;
                }
                // Activating a background application may restore its previous
                // key window after the first request. Repair that sibling switch
                // only while the original pointer target remains valid.
                if pending.retries >= 2 {
                    return;
                }
                if let Some(previous) = reported {
                    focus::deactivate(pending.pid, previous);
                }
                pending.verify = false;
                pending.retries += 1;
                self.pending_focus = Some(pending);
                schedule_app_callback(
                    Retained::as_ptr(&self.target) as Obj,
                    sel!(focusPending:),
                    0.04,
                );
                return;
            }
            let activated =
                focus::activate(pending.pid, pending.id, pending.front_pid == pending.pid);
            if activated {
                if self.raise_enabled {
                    ax::raise(window.0);
                }
                // A successful event post is not confirmation of keyboard focus.
                // Wait for application activation to settle before checking it.
                pending.front_pid = pending.pid;
                pending.verify = true;
                self.settle_focus();
            }
            if std::env::var_os("AMSPACE_TRACE_FOCUS").is_some() {
                eprintln!(
                    "hover: pid={} target={} keyboard={} raise={} AXFocused={:?}",
                    pending.pid,
                    pending.id,
                    activated,
                    self.raise_enabled,
                    ax::focused_id(pending.pid)
                );
            }
            if activated {
                self.pending_focus = Some(pending);
                schedule_app_callback(
                    Retained::as_ptr(&self.target) as Obj,
                    sel!(focusPending:),
                    0.08,
                );
            }
        }
    }
    fn show_settings(&mut self) {
        self.desktop_preview.hide();
        unsafe {
            let visible = Self::settings_screen();
            let size = settings_window_size(visible.size);
            if self.settings.as_ref().is_none_or(|panel| {
                let frame: NSRect = msg_send![panel, frame];
                frame.size != size
            }) {
                self.build_settings_for_screen(visible);
            } else {
                self.refresh_tile_controls();
            }
            self.refresh_permission();
            self.refresh_login();
            self.refresh_activity_rules();
            self.refresh_space_display(true);
            self.show_capture_status();
            self.start_settings_refresh();
            let panel = self.settings.as_ref().unwrap();
            let frame: NSRect = msg_send![panel, frame];
            // Keep the entire title bar and all actions reachable after
            // changing monitor, Dock position, resolution or menu bar.
            let origin = settings_origin(visible, frame);
            if origin != frame.origin {
                let _: () = msg_send![panel, setFrameOrigin:origin];
            }
            let _: () = msg_send![panel, makeKeyAndOrderFront:ptr::null::<AnyObject>()];
            // A nonactivating panel can be key within AMSpace but remain
            // behind the active app. Raise it once, not as an always-on-top HUD.
            let _: () = msg_send![panel, orderFrontRegardless];
            self.hide_border();
        }
    }
    fn start_settings_refresh(&mut self) {
        if self.settings_timer.is_some() {
            return;
        }
        unsafe {
            let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval:1f64, target:&*self.target, selector:sel!(settingsRefresh:), userInfo:ptr::null::<AnyObject>(), repeats:true];
            let _: () = msg_send![&timer, setTolerance:0.2f64];
            let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
            add_common_timer(run, &timer);
            self.settings_timer = Some(timer);
        }
    }
    fn settings_screen() -> NSRect {
        unsafe {
            let pointer: NSPoint = msg_send![class!(NSEvent), mouseLocation];
            let screens: Obj = msg_send![class!(NSScreen), screens];
            let count: usize = msg_send![screens, count];
            for index in 0..count {
                let screen: Obj = msg_send![screens, objectAtIndex:index];
                let frame: NSRect = msg_send![screen, frame];
                if (frame.origin.x..frame.origin.x + frame.size.width).contains(&pointer.x)
                    && (frame.origin.y..frame.origin.y + frame.size.height).contains(&pointer.y)
                {
                    return msg_send![screen, visibleFrame];
                }
            }
            let screen: Obj = msg_send![class!(NSScreen), mainScreen];
            if screen.is_null() {
                rect(0., 0., 1440., 900.)
            } else {
                msg_send![screen, visibleFrame]
            }
        }
    }
    fn center_settings(visible: NSRect, size: NSSize) -> NSPoint {
        NSPoint::new(
            visible.origin.x + (visible.size.width - size.width).max(0.) / 2.,
            visible.origin.y + (visible.size.height - size.height).max(0.) / 2.,
        )
    }
    unsafe fn build_settings_for_screen(&mut self, visible: NSRect) {
        unsafe {
            let size = settings_window_size(visible.size);
            let width = size.width;
            let height = size.height;
            let content_width = width - 260.;
            let extra = permission_extra_height();
            let tab_height = height - SETTINGS_CHROME_HEIGHT - extra;
            // The fields in App borrow views from the panel. Keep the old
            // hierarchy alive until the last field has been rebound.
            let _old_content: Option<Retained<AnyObject>> =
                self.settings.as_ref().map(|w| msg_send![w, contentView]);
            let mut selected = 0isize;
            let w = if let Some(window) = &self.settings {
                selected = msg_send![self.settings_navigation, selectedRow];
                settings_colors::dismiss(Retained::as_ptr(window) as Obj);
                self.shortcut_fields.clear();
                self.tile_choices.clear();
                self.tile_preview_portrait = None;
                self.tile_controls.clear();
                self.tabs = ptr::null_mut();
                let content = alloc_view(class!(NSView), rect(0., 0., width, height));
                let _: () = msg_send![window, setContentView:&*content];
                let _: () = msg_send![window, setContentSize:size];
                window.clone()
            } else {
                window(
                    rect(0., 0., width, height),
                    1 | 2 | 4 | 32768 | SETTINGS_NONACTIVATING,
                )
            };
            let _: () =
                msg_send![&w, setTitle:&*NSString::from_str(crate::i18n::tr("Ajustes de AMSpace"))];
            let _: () = msg_send![&w, setTitleVisibility:1isize];
            let _: () = msg_send![&w, setTitlebarAppearsTransparent:true];
            let _: () = msg_send![&w, setHidesOnDeactivate:false];
            let _: () = msg_send![&w, setCollectionBehavior:SETTINGS_COLLECTION_BEHAVIOR];
            let _: () = msg_send![&w, setBecomesKeyOnlyIfNeeded:false];
            let _: () = msg_send![&w, setDelegate:&*self.target];
            let frame: NSRect = msg_send![&w, frame];
            let _: () = msg_send![&w, setFrameOrigin:Self::center_settings(visible, frame.size)];
            let root: Obj = msg_send![&w, contentView];
            let target = Retained::as_ptr(&self.target) as Obj;
            self.settings_chrome(root, target, size);
            let tabs = alloc_view(
                class!(NSTabView),
                rect(232., 76. + extra, content_width, tab_height),
            );
            let _: () = msg_send![&tabs, setTabViewType:6usize];
            for (section, _, _) in SETTINGS_SECTIONS {
                let view = alloc_view(class!(NSView), rect(0., 0., content_width, tab_height));
                let page = Retained::as_ptr(&view) as Obj;
                match section {
                    SettingsPage::General => self.build_application_page(page, target),
                    SettingsPage::MenuBar => self.build_space_page(page, target),
                    SettingsPage::Windows => self.build_window_page(page, target),
                    SettingsPage::Mosaic => self.build_tile_page(page, target),
                    SettingsPage::Shortcuts => self.build_shortcuts_page(page, target),
                }
                let item: Retained<AnyObject> = msg_send![class!(NSTabViewItem), new];
                let _: () = msg_send![&item, setView:&*view];
                let _: () = msg_send![&tabs, addTabViewItem:&*item];
            }
            let _: () = msg_send![root, addSubview:&*tabs];
            self.tabs = Retained::as_ptr(&tabs) as Obj;
            self.permission = label(
                root,
                rect(232., 37. + extra, content_width - 204., 21.),
                "",
                11.,
                0.,
                true,
            );
            button(
                root,
                rect(width - 224., 32. + extra, 190., 30.),
                crate::i18n::tr("Accesibilidad…"),
                target,
                6,
            );
            self.capture_status = ptr::null_mut();
            if extra > 0. {
                self.capture_status = label(
                    root,
                    rect(232., 37., content_width - 204., 21.),
                    "",
                    11.,
                    0.,
                    true,
                );
                button(
                    root,
                    rect(width - 224., 32., 190., 30.),
                    crate::i18n::tr("Grabación de pantalla…"),
                    target,
                    126,
                );
            }
            self.feedback = label(
                root,
                rect(232., 3., content_width - 8., 30.),
                "",
                11.,
                0.,
                true,
            );
            let _: () = msg_send![self.feedback, setMaximumNumberOfLines:2isize];
            let _: () = msg_send![self.feedback,setSelectable:true];
            self.settings = Some(w);
            if selected > 0 {
                let indices: Obj =
                    msg_send![class!(NSIndexSet), indexSetWithIndex:selected as usize];
                let _: () = msg_send![self.settings_navigation, selectRowIndexes:indices, byExtendingSelection:false];
                self.settings_page(selected as usize);
            }
            self.show_permission_status(self.permission_trusted);
            self.show_capture_status();
            self.refresh_pause_button();
        }
    }
    unsafe fn build_window_page(&mut self, root: Obj, target: Obj) {
        unsafe {
            let bounds: NSRect = msg_send![root, bounds];
            let scroll = alloc_view(class!(NSScrollView), bounds);
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setAutohidesScrollers:true];
            let _: () = msg_send![&scroll, setDrawsBackground:false];
            let _: () = msg_send![root, addSubview:&*scroll];
            let width = bounds.size.width - 16.;
            let document = alloc_view(class!(NSView), rect(0., 0., width, SETTINGS_WINDOWS_HEIGHT));
            let root = Retained::as_ptr(&document) as Obj;
            self.build_border_sample(root, width);
            card(root, rect(0., 546., width, 180.));
            preferences::divider(root, 18., 670., width - 36.);
            preferences::divider(root, 18., 613., width - 36.);
            label(
                root,
                rect(18., 685., width - 122., 24.),
                crate::i18n::tr("Borde de la ventana activa"),
                14.,
                0.3,
                false,
            );
            self.border_switch = toggle(
                root,
                width - 58.,
                685.,
                crate::i18n::tr("Borde de la ventana activa"),
                target,
                1,
                self.border_enabled,
            );
            label(
                root,
                rect(18., 631., 90., 22.),
                crate::i18n::tr("Color"),
                13.,
                0.,
                false,
            );
            settings_colors::picker(
                root,
                target,
                width - 67.,
                626.,
                settings_colors::BORDER,
                crate::i18n::tr("Color del borde"),
                Some(self.rgb),
            );
            label(
                root,
                rect(18., 578., 90., 22.),
                crate::i18n::tr("Grosor"),
                13.,
                0.,
                false,
            );
            self.width_label = label(
                root,
                rect(width - 72., 578., 58., 22.),
                &format!("{:.1} pt", self.width),
                12.,
                0.,
                true,
            );
            let slider = alloc_view(class!(NSSlider), rect(105., 577., width - 202., 24.));
            let _: () = msg_send![&slider, setMinValue:1f64];
            let _: () = msg_send![&slider, setMaxValue:6f64];
            let _: () = msg_send![&slider, setDoubleValue:self.width];
            let _: () = msg_send![&slider, setContinuous:true];
            let _: () = msg_send![&slider, setTarget:target];
            let _: () = msg_send![&slider, setAction:sel!(change:)];
            let _: () = msg_send![&slider, setTag:4isize];
            let _: () = msg_send![&slider, setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr("Grosor del borde en puntos"))];
            let _: () = msg_send![root, addSubview:&*slider];
            self.slider = Retained::as_ptr(&slider) as Obj;
            card(root, rect(0., 386., width, 144.));
            label(
                root,
                rect(18., 488., width - 122., 24.),
                crate::i18n::tr("Enfocar al pasar el cursor"),
                14.,
                0.3,
                false,
            );
            self.hover_switch = toggle(
                root,
                width - 58.,
                488.,
                crate::i18n::tr("Enfocar al pasar el cursor"),
                target,
                2,
                self.hover_enabled,
            );
            label(
                root,
                rect(18., 443., width - 122., 22.),
                crate::i18n::tr("Traer al primer plano"),
                13.,
                0.,
                false,
            );
            self.raise_switch = toggle(
                root,
                width - 58.,
                443.,
                crate::i18n::tr("Traer al primer plano"),
                target,
                11,
                self.raise_enabled,
            );
            let _: () = msg_send![self.raise_switch, setEnabled:self.hover_enabled];
            label(
                root,
                rect(18., 402., width - 47., 18.),
                crate::i18n::tr("Mantén ⌥ para pausar el foco automático."),
                11.,
                0.,
                true,
            );
            self.build_activity(root, width, target);
            finish_settings_scroll(Retained::as_ptr(&scroll) as Obj, root);
        }
    }
    fn shortcut_action(&mut self, action: crate::tile_hotkey::Action) {
        use crate::tile_hotkey::Action;
        // A remote panel may not have changed the front PID. Recheck at
        // delivery even when both automatic focus and tiling are disabled.
        if !self.sleeping && !crate::desktop_mode::active() {
            crate::desktop_mode::refresh();
        }
        if matches!(
            action,
            Action::SendSpace(_) | Action::MonitorLeft | Action::MonitorRight
        ) {
            self.record_transfer(&format!("Atajo {action:?}; disponible={} pausa={} traslado={} entrada_segura={} presentación={}",self.shortcuts.available(action),self.sleeping,self.transfer.is_some(),focus::secure_input(),crate::desktop_mode::active()),false);
        }
        if !self.shortcuts.available(action)
            || self.sleeping
            || self.transfer.is_some()
            || self.tab_menu.is_some()
            || focus::secure_input()
            || geometry_barrier_pending()
            || crate::desktop_mode::active()
        {
            crate::interaction_trace::mark(crate::interaction_trace::Stage::Rejected);
            return;
        }
        if self.scene_owns_geometry() {
            crate::interaction_trace::mark(crate::interaction_trace::Stage::Rejected);
            return;
        }
        if matches!(
            action,
            Action::Float
                | Action::DetachTab
                | Action::UndoOrganization
                | Action::SendSpace(_)
                | Action::MonitorLeft
                | Action::MonitorRight
        ) && self.tile_manager.gesture_captured()
        {
            crate::interaction_trace::mark(crate::interaction_trace::Stage::Rejected);
            return;
        }
        self.desktop_preview.hide();
        match action {
            Action::Desktop(index) => {
                if let Some(id) = spaces::shortcut_desktop(index as usize) {
                    self.select_desktop(id);
                } else {
                    crate::interaction_trace::mark(crate::interaction_trace::Stage::Rejected);
                    self.feedback(crate::i18n::tr(
                        "Ese escritorio no existe en la pantalla principal.",
                    ));
                }
            }
            Action::Float => {
                if !self.tiling_paused && self.switching.is_none() && self.layout_picker.is_none() {
                    match self
                        .tile_manager
                        .toggle_float(Retained::as_ptr(&self.defaults) as Obj)
                    {
                        Ok(()) => self.update_tile_timer(),
                        Err(reason) => {
                            self.show_notice(reason, crate::discovery::NoticeKind::Error)
                        }
                    }
                }
            }
            Action::Layouts => self.toggle_picker(),
            Action::UndoOrganization => self.undo_organization(),
            Action::Scene(slot) => {
                let defaults = Retained::as_ptr(&self.defaults) as Obj;
                if let Some(id) = crate::shortcuts::scene::id(defaults, slot) {
                    self.dismiss_layout_picker();
                    self.restore_scene(&id);
                }
            }
            Action::PreviousTab | Action::NextTab | Action::DetachTab => {
                if let Some(reason) = self.tab_block_reason() {
                    crate::interaction_trace::mark(crate::interaction_trace::Stage::Rejected);
                    self.show_notice(reason, crate::discovery::NoticeKind::Info);
                    return;
                }
                let result = if action == Action::DetachTab {
                    self.tile_manager.detach_active_tab()
                } else {
                    self.tile_manager.cycle_tab(action == Action::NextTab)
                };
                match result {
                    Ok(()) => {
                        self.supersede_pointer_focus();
                        self.update_tile_timer();
                        self.settle_focus();
                    }
                    Err(reason) => self.show_notice(reason, crate::discovery::NoticeKind::Error),
                }
            }
            Action::SendSpace(index) => {
                self.start_transfer(crate::window_move::Destination::Space(index as usize))
            }
            Action::MonitorLeft => {
                self.start_transfer(crate::window_move::Destination::Monitor(false))
            }
            Action::MonitorRight => {
                self.start_transfer(crate::window_move::Destination::Monitor(true))
            }
        }
    }
    fn start_transfer(&mut self, destination: crate::window_move::Destination) {
        if self.scene_owns_geometry() {
            return;
        }
        if self.tiling_paused {
            self.show_notice(
                crate::i18n::tr("Reanuda Mosaico antes de trasladar una ventana."),
                crate::discovery::NoticeKind::Info,
            );
            return;
        }
        if self.switching.is_some() || self.layout_picker.is_some() || self.transfer.is_some() {
            self.record_transfer(
                crate::i18n::tr(
                    "Espera a que termine el cambio de escritorio o el traslado anterior.",
                ),
                true,
            );
            return;
        }
        self.record_transfer(crate::i18n::tr("Preparando traslado de ventana…"), true);
        match crate::window_move::Pending::start(
            &mut self.tile_manager,
            Retained::as_ptr(&self.defaults) as Obj,
            destination,
        ) {
            Ok(pending) => {
                self.record_transfer(&format!("Solicitud nativa: pid={} ventana={} origen={:?} destino={:?} objetivo={:?}",pending.pid,pending.id,pending.plan.source,pending.plan.destination,pending.plan.target),false);
                self.pending_focus = None;
                self.focus_target = None;
                self.hide_border();
                self.transfer = Some(pending);
                self.schedule_transfer_tick();
            }
            Err(message) => {
                self.record_transfer(message, true);
                if !transfer_flashes(message) {
                    self.show_notice(message, crate::discovery::NoticeKind::Error);
                }
                // A reselection of the current desktop produces no native
                // slide, so the soft frame is the only visible confirmation.
                if transfer_flashes(message) {
                    self.flash_desktop(None);
                }
            }
        }
    }
    fn schedule_transfer_tick(&self) {
        schedule_app_callback(
            Retained::as_ptr(&self.target) as Obj,
            sel!(transferTick:),
            self.transfer
                .as_ref()
                .map_or(0.05, crate::window_move::Pending::tick_interval),
        );
    }
    fn step_transfer(&mut self) {
        if self.sleeping {
            self.transfer = None;
            self.tile_manager.invalidate();
            return;
        }
        let Some(mut pending) = self.transfer.take() else {
            return;
        };
        if pending.automatic
            && (!self.activity.allow_late
                || geometry_barrier_pending()
                || self.switching.is_some()
                || self.scene_owns_geometry()
                || crate::desktop_mode::active()
                || focus::secure_input()
                || {
                    let visible = spaces::visible_desktops();
                    !visible.contains(&pending.plan.source)
                        || visible
                            .iter()
                            .any(|&(_, s)| s == pending.plan.destination.1)
                })
        {
            self.activity.cancel();
            self.tile_manager.invalidate();
            self.update_tile_timer();
            return;
        }
        match pending.poll() {
            crate::window_move::Progress::Waiting => {
                self.transfer = Some(pending);
                self.schedule_transfer_tick();
            }
            result => {
                // Diagnostic AX reads can run a nested event loop. Finish them
                // before the final native check and model commit.
                let observed_frame = ax::geometry(pending.element.0);
                let observed_space = spaces::window_space(pending.id);
                let arrived =
                    matches!(result, crate::window_move::Progress::Arrived) && pending.arrived();
                crate::interaction_trace::mark_for(
                    pending.cause,
                    if arrived {
                        crate::interaction_trace::Stage::Confirmed
                    } else {
                        crate::interaction_trace::Stage::Rejected
                    },
                );
                let follow = pending.follow && arrived;
                let destination = pending.plan.destination.1;
                let capacity_fallback = pending.plan.floats_for_capacity();
                self.record_transfer(&format!("Confirmación {result:?}; llegada={arrived}; ventana={} native={:?} AX={:?} transición={}",pending.id,observed_space,observed_frame,pending.covered()),false);
                if arrived {
                    self.tile_manager.commit_keyboard_transfer(
                        pending.plan,
                        pending.pid,
                        pending.id,
                        pending.element,
                        pending.original,
                    );
                } else {
                    self.tile_manager.invalidate();
                }
                self.hover_resume = Instant::now() + Duration::from_millis(400);
                self.update_tile_timer();
                self.update_window();
                self.finish_activity(
                    arrived && pending.automatic,
                    destination,
                    (pending.pid, pending.id),
                );
                if pending.automatic {
                    return;
                }
                if let crate::window_move::Progress::Failed(message) = result {
                    self.record_transfer(message, true);
                    self.show_notice(message, crate::discovery::NoticeKind::Error);
                } else if arrived {
                    let message = if capacity_fallback {
                        crate::i18n::tr(
                            "Ventana enviada como flotante: no cabe en el mosaico de destino.",
                        )
                    } else {
                        crate::i18n::tr("Ventana enviada al destino.")
                    };
                    self.record_transfer(message, true);
                } else {
                    self.record_transfer(
                        crate::i18n::tr(
                            "La ventana cambió de ubicación antes de confirmar el traslado.",
                        ),
                        true,
                    );
                }
                if follow {
                    self.select_desktop(destination);
                }
            }
        }
    }
    fn edit_shortcuts(&mut self, edits: &[(&str, isize)]) {
        if crate::shortcuts::edit(Retained::as_ptr(&self.defaults) as Obj, edits) {
            self.configure_shortcuts();
        } else {
            self.feedback(crate::i18n::tr("Esa combinación coincide con otro atajo de AMSpace. Se conservan los ajustes anteriores."));
        }
        self.refresh_shortcut_fields();
    }
    fn configure_shortcuts(&mut self) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let tiling = crate::tile_manager::pref(defaults, "tile.enabled") != 0
            && ax::trusted()
            && !crate::desktop_mode::active()
            && !self.tiling_paused;
        let mut bindings = if self.sleeping
            || crate::desktop_mode::current() == crate::desktop_mode::Mode::Authentication
        {
            vec![]
        } else {
            crate::shortcuts::bindings(defaults, tiling)
        };
        if bindings
            .iter()
            .any(|binding| matches!(binding.action, crate::tile_hotkey::Action::SendSpace(_)))
            && !crate::window_move::manual_moves_available()
        {
            bindings.retain(|b| !matches!(b.action, crate::tile_hotkey::Action::SendSpace(_)));
        }
        let priority = crate::tile_manager::pref(defaults, "shortcuts.priority") != 0;
        let config = (bindings.clone(), priority);
        let retry = priority && !self.shortcuts.priority && ax::trusted();
        if self.shortcut_config.as_ref() != Some(&config) || retry {
            self.shortcuts = Default::default(); // Release old Carbon reservations before replacing them.
            self.shortcuts = crate::shortcuts::Service::new(bindings, priority);
            self.shortcut_config = Some(config);
        }
        self.refresh_shortcut_status();
        self.refresh_picker_hint();
    }
    fn refresh_shortcut_fields(&self) {
        unsafe {
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            if !self.tab_shortcuts_switch.is_null() {
                let _: () = msg_send![self.tab_shortcuts_switch, setState:crate::tile_manager::pref(defaults, "tile.tabs.enabled").clamp(0, 1)];
            }
            if !self.picker_mods.is_null() {
                let _: () = msg_send![self.picker_mods,selectItemAtIndex:crate::tile_hotkey::modifier_index(crate::tile_manager::pref(defaults,"tile.picker.mods")) as isize];
                let _: () = msg_send![self.picker_keys,selectItemAtIndex:crate::tile_hotkey::key_index(crate::tile_manager::pref_or(defaults,"tile.picker.key",2)) as isize];
            }
            for (field, key, is_key, fallback) in &self.shortcut_fields {
                let value = crate::tile_manager::pref_or(
                    Retained::as_ptr(&self.defaults) as Obj,
                    key,
                    *fallback,
                );
                let index = if *is_key {
                    crate::tile_hotkey::key_index(value)
                } else {
                    crate::tile_hotkey::modifier_index(value)
                };
                let _: () = msg_send![*field,selectItemAtIndex:index as isize];
            }
        }
    }
    fn refresh_shortcut_status(&self) {
        if self.shortcut_status.is_null() {
            return;
        }
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let enabled = crate::tile_manager::pref(defaults, "shortcuts.enabled") != 0;
        let priority = crate::tile_manager::pref(defaults, "shortcuts.priority") != 0;
        let mut status = if priority && self.shortcuts.priority_active() {
            crate::i18n::tr("Prioridad activa").to_string()
        } else if priority && self.shortcuts.priority {
            crate::i18n::tr("Prioridad suspendida; vuelve a activar el check para reintentar")
                .to_string()
        } else if priority {
            crate::i18n::tr("Prioridad no disponible; se usan reservas normales").to_string()
        } else {
            crate::i18n::tr("Prioridad desactivada").to_string()
        };
        if !enabled {
            status.push_str(crate::i18n::tr(" · navegación desactivada"));
        }
        if !self.shortcuts.unavailable.is_empty() {
            status.push_str(&crate::tr_format!(
                " · {} combinaciones no disponibles",
                " · {} shortcuts unavailable",
                self.shortcuts.unavailable.len()
            ));
        }
        if !crate::window_move::manual_moves_available() {
            status.push_str(crate::i18n::tr(
                "\nEl envío entre escritorios no está disponible en este macOS.",
            ));
        }
        unsafe {
            text(self.shortcut_status, &status);
        }
    }
    unsafe fn build_shortcuts_page(&mut self, root: Obj, target: Obj) {
        unsafe {
            let bounds: NSRect = msg_send![root, bounds];
            let scroll = alloc_view(class!(NSScrollView), bounds);
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setAutohidesScrollers:true];
            let _: () = msg_send![&scroll, setDrawsBackground:false];
            let _: () = msg_send![root, addSubview:&*scroll];
            let document = alloc_view(
                class!(NSView),
                rect(0., 0., bounds.size.width - 16., settings_shortcuts_height()),
            );
            let root = Retained::as_ptr(&document) as Obj;
            let width = bounds.size.width - 16.;
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let extra = settings_shortcuts_height() - 740.;
            card(root, rect(0., 539., width, 201. + extra));
            preferences::divider(root, 18., 649. + extra, width - 36.);
            card(root, rect(0., 3., width, 522.));
            for y in [365., 287., 170., 94.] {
                preferences::divider(root, 18., y, width - 36.);
            }
            label(
                root,
                rect(18., 700. + extra, width - 90., 24.),
                crate::i18n::tr("Navegación y traslado de ventanas"),
                14.,
                0.3,
                false,
            );
            toggle(
                root,
                width - 58.,
                700. + extra,
                crate::i18n::tr("Activar atajos de navegación y traslado"),
                target,
                90,
                crate::tile_manager::pref(defaults, "shortcuts.enabled") != 0,
            );
            label(
                root,
                rect(18., 662. + extra, width - 36., 28.),
                crate::i18n::tr("Los atajos cambian los escritorios de la pantalla principal."),
                11.,
                0.,
                true,
            );
            let priority = button(
                root,
                rect(18., 614. + extra, width - 36., 26.),
                crate::i18n::tr("Dar prioridad a los atajos de AMSpace"),
                target,
                91,
            );
            let _: () = msg_send![priority,setButtonType:3usize];
            let _: () = msg_send![priority,setState:crate::tile_manager::pref(defaults,"shortcuts.priority").clamp(0,1)];
            label(
                root,
                rect(18., 586. + extra, width - 36., 22.),
                crate::i18n::tr(
                    "macOS, otras herramientas de teclado y la entrada segura pueden limitarla.",
                ),
                11.,
                0.,
                true,
            );
            self.shortcut_status = label(
                root,
                rect(18., 535. + extra, width - 155., 44.),
                "",
                10.,
                0.,
                true,
            );
            let _: () = msg_send![self.shortcut_status,setMaximumNumberOfLines:2isize];
            button(
                root,
                rect(width - 130., 550. + extra, 112., 26.),
                crate::i18n::tr("Sugerencias…"),
                target,
                54,
            );
            if extra > 0. {
                preferences::divider(root, 18., 615., width - 36.);
                let smooth = button(
                    root,
                    rect(18., 580., width - 172., 28.),
                    crate::i18n::tr("Ocultar el recorrido entre escritorios"),
                    target,
                    125,
                );
                let _: () = msg_send![smooth,setButtonType:3usize];
                let _: () = msg_send![smooth,setState:crate::tile_manager::pref(defaults,crate::window_move::veil::KEY).clamp(0,1)];
                button(
                    root,
                    rect(width - 135., 581., 118., 26.),
                    crate::i18n::tr("Permiso…"),
                    target,
                    126,
                );
                wrapping_label(
                    root,
                    rect(18., 542., width - 36., 37.),
                    crate::i18n::tr(
                        "Si hace falta cambiar de escritorio, usa una imagen temporal en memoria. Sin permiso de Grabación de pantalla verás el recorrido.",
                    ),
                    11.,
                );
            }
            let modifiers: Vec<_> = crate::tile_hotkey::MODIFIERS
                .iter()
                .map(|(name, _)| crate::i18n::tr(name))
                .collect();
            let keys: Vec<_> = crate::tile_hotkey::KEYS
                .iter()
                .map(|(name, _)| crate::i18n::tr(name))
                .collect();
            for (row, (title, prefix, mods_fallback, key_fallback)) in [
                (
                    crate::i18n::tr("Cambiar a escritorio"),
                    "shortcuts.desktop",
                    11,
                    None,
                ),
                (
                    crate::i18n::tr("Enviar ventana a escritorio"),
                    "shortcuts.send",
                    4,
                    None,
                ),
                (
                    crate::i18n::tr("Enviar a pantalla izquierda"),
                    "shortcuts.left",
                    9,
                    Some(50),
                ),
                (
                    crate::i18n::tr("Enviar a pantalla derecha"),
                    "shortcuts.right",
                    9,
                    Some(51),
                ),
                (
                    crate::i18n::tr("Ventana flotante / mosaico"),
                    "tile",
                    0,
                    Some(0),
                ),
                (
                    crate::i18n::tr("Selector de plantillas"),
                    "tile.picker",
                    0,
                    Some(2),
                ),
                (
                    crate::i18n::tr("Pestaña anterior"),
                    "tile.tab.previous",
                    0,
                    Some(50),
                ),
                (
                    crate::i18n::tr("Pestaña siguiente"),
                    "tile.tab.next",
                    0,
                    Some(51),
                ),
                (
                    crate::i18n::tr("Separar pestaña activa"),
                    "tile.tab.detach",
                    0,
                    Some(7),
                ),
                (
                    crate::i18n::tr("Atajo para deshacer"),
                    "tile.undo",
                    0,
                    Some(27),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 488. - row as f64 * 39.;
                if prefix == "tile.undo" {
                    let check = button(
                        root,
                        rect(16., y - 2., width - 296., 30.),
                        title,
                        target,
                        123,
                    );
                    let _: () = msg_send![check,setButtonType:3usize];
                    let _: () = msg_send![check,setState:crate::tile_manager::pref(defaults,"tile.undo.enabled").clamp(0,1)];
                } else if width < 560. {
                    let title =
                        wrapping_label(root, rect(18., y - 4., width - 300., 36.), title, 13.);
                    let foreground: Obj = msg_send![class!(NSColor), labelColor];
                    let _: () = msg_send![title, setTextColor:foreground];
                    let _: () = msg_send![title, setSelectable:false];
                    let cell: Obj = msg_send![title, cell];
                    let fitted: NSSize =
                        msg_send![cell, cellSizeForBounds:rect(0., 0., width - 300., 36.)];
                    let height = fitted.height.min(36.);
                    let _: () = msg_send![title, setFrame:rect(18., y + 14. - height / 2., width - 300., height)];
                } else {
                    label(
                        root,
                        rect(18., y + 3., width - 300., 22.),
                        title,
                        13.,
                        0.,
                        false,
                    );
                }
                let mods = popup(
                    root,
                    rect(width - 264., y - 2., 122., 30.),
                    &modifiers,
                    target,
                    300 + self.shortcut_fields.len() as isize,
                );
                self.shortcut_fields
                    .push((mods, format!("{prefix}.mods"), false, mods_fallback));
                if let Some(fallback) = key_fallback {
                    let key = popup(
                        root,
                        rect(width - 134., y - 2., 116., 30.),
                        &keys,
                        target,
                        300 + self.shortcut_fields.len() as isize,
                    );
                    self.shortcut_fields
                        .push((key, format!("{prefix}.key"), true, fallback));
                } else {
                    label(
                        root,
                        rect(width - 118., y + 3., 96., 22.),
                        "1 – 9",
                        13.,
                        0.3,
                        false,
                    );
                }
            }
            self.tab_shortcuts_switch = button(
                root,
                rect(18., 101., width - 36., 26.),
                crate::i18n::tr("Activar atajos de pestañas (requiere Mosaico)"),
                target,
                94,
            );
            let _: () = msg_send![self.tab_shortcuts_switch, setButtonType:3usize];
            let stay = button(
                root,
                rect(18., 59., width - 36., 26.),
                crate::i18n::tr(if crate::window_move::interactive_moves() {
                    "Volver al escritorio de origen después de enviar la ventana"
                } else {
                    "Al enviar a otro escritorio, permanecer en el origen"
                }),
                target,
                93,
            );
            let _: () = msg_send![stay,setButtonType:3usize];
            let _: () = msg_send![stay,setState:crate::tile_manager::pref_or(defaults,"shortcuts.stay",1).clamp(0,1)];
            wrapping_label(
                root,
                rect(18., 8., width - 214., 44.),
                crate::i18n::tr(if crate::window_move::interactive_moves() {
                    "Puedes mover el puntero. Si hay una transición, espera a que termine para hacer clic o escribir."
                } else {
                    "Los escritorios se numeran por pantalla. Flotante y selector requieren Mosaico activo."
                }),
                11.,
            );
            button(
                root,
                rect(width - 183., 18., 165., 30.),
                crate::i18n::tr("Deshacer organización"),
                target,
                124,
            );
            finish_settings_scroll(Retained::as_ptr(&scroll) as Obj, root);
            self.refresh_shortcut_fields();
            self.refresh_shortcut_status();
        }
    }
    fn refresh_tile_controls(&mut self) {
        self.tile_space = self
            .tile_manager
            .current_workspace()
            .map(|key| key.1)
            .or_else(crate::tile_manager::current_space);
        if self.tile_controls.len() != 3 {
            return;
        }
        unsafe {
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let title = if let Some(id) = self.tile_space {
                let snapshot = spaces::snapshot();
                crate::tr_format!(
                    "Escritorio {}",
                    "Desktop {}",
                    snapshot.desktops.iter().position(|s| *s == id).unwrap_or(0) + 1
                )
            } else {
                crate::i18n::tr("Selecciona un escritorio").into()
            };
            text(self.tile_controls[0], &title);
            let enabled = self.tile_space.is_some() && !self.tiling_paused;
            let _: () = msg_send![self.tile_controls[1],setEnabled:enabled];
            let context = self.tile_manager.picker_context();
            let area = context.as_ref().map(|c| c.area).unwrap_or_else(|| {
                let screen: Obj = msg_send![class!(NSScreen), mainScreen];
                msg_send![screen, visibleFrame]
            });
            let portrait = area.size.height > area.size.width;
            let redraw = self.tile_preview_portrait != Some(portrait);
            let current = self.tile_manager.current_layout(defaults);
            let accent: Obj = msg_send![class!(NSColor), controlAccentColor];
            let tinted: Obj = msg_send![accent, colorWithAlphaComponent:0.18f64];
            let paper: Obj = msg_send![class!(NSColor), controlBackgroundColor];
            let edge: Obj = msg_send![class!(NSColor), separatorColor];
            for ((button, backing), layout) in
                self.tile_choices.iter().zip(crate::tiling::Layout::ALL)
            {
                let valid = enabled
                    && context
                        .as_ref()
                        .is_none_or(|c| c.proposal(layout).is_some());
                let _: () = msg_send![*button,setEnabled:valid];
                let _: () = msg_send![*button,setState:if current == layout {1isize} else {0isize}];
                // Keep dynamic colors in AppKit. A cached CGColor would freeze
                // the cards in the appearance used when Settings first opened.
                let (fill, stroke) = if current == layout {
                    (tinted, accent)
                } else {
                    (paper, edge)
                };
                let _: () = msg_send![*backing, setFillColor:fill];
                let _: () = msg_send![*backing, setBorderColor:stroke];
                let _: () =
                    msg_send![*button,setTitle:&*NSString::from_str(layout.short_name(area))];
                if redraw {
                    let image = crate::layout_thumbnail::image(layout, portrait);
                    let _: () = msg_send![*button,setImage:&*image];
                }
            }
            self.tile_preview_portrait = Some(portrait);
            if let Some(id) = self.tile_space {
                let _: () = msg_send![self.tile_controls[1],setState:1-crate::tile_manager::pref(defaults,&format!("tile.off.{id}")).clamp(0,1)];
            }
            text(
                self.tile_controls[2],
                crate::i18n::tr("Configura los atajos en la sección Atajos."),
            );
        }
    }
    unsafe fn build_tile_page(&mut self, root: Obj, target: Obj) {
        unsafe {
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let bounds: NSRect = msg_send![root, bounds];
            let scroll = alloc_view(class!(NSScrollView), bounds);
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setAutohidesScrollers:true];
            let _: () = msg_send![&scroll, setDrawsBackground:false];
            let _: () = msg_send![root, addSubview:&*scroll];
            let width = bounds.size.width - 16.;
            let (height, cards) = settings_tile_geometry(width);
            let document = alloc_view(class!(NSView), rect(0., 0., width, height));
            let root = Retained::as_ptr(&document) as Obj;
            card(root, rect(0., height - 64., width, 64.));
            label(
                root,
                rect(18., height - 43., width - 300., 24.),
                crate::i18n::tr("Activar mosaico"),
                14.,
                0.3,
                false,
            );
            button(
                root,
                rect(width - 264., height - 47., 188., 30.),
                crate::i18n::tr("Diagnosticar ventana…"),
                target,
                122,
            );
            toggle(
                root,
                width - 58.,
                height - 43.,
                crate::i18n::tr("Activar mosaico"),
                target,
                40,
                crate::tile_manager::pref(defaults, "tile.enabled") != 0,
            );
            let scene_top = height - 78.;
            card(root, rect(0., scene_top - 94., width, 94.));
            label(
                root,
                rect(18., scene_top - 36., width - 206., 24.),
                crate::i18n::tr("Escenas de trabajo"),
                14.,
                0.3,
                false,
            );
            button(
                root,
                rect(width - 183., scene_top - 39., 165., 30.),
                crate::i18n::tr("Gestionar escenas…"),
                target,
                130,
            );
            label(
                root,
                rect(18., scene_top - 75., width - 36., 22.),
                &crate::tr_format!(
                    "Guarda y recupera la disposición de tus ventanas.",
                    "Save and restore your window arrangement."
                ),
                13.,
                0.,
                true,
            );
            let height = height - smart::HEIGHT;
            smart::build(root, target, defaults, width, height - 172.);
            card(root, rect(0., height - 326., width, 140.));
            label(
                root,
                rect(18., height - 221., width - 36., 24.),
                crate::i18n::tr("Distribuciones predeterminadas"),
                14.,
                0.3,
                false,
            );
            for (portrait, y, tag, title, area) in [
                (
                    false,
                    height - 257.,
                    77isize,
                    "Pantalla apaisada",
                    rect(0., 0., 1600., 900.),
                ),
                (
                    true,
                    height - 291.,
                    78isize,
                    "Pantalla vertical",
                    rect(0., 0., 900., 1600.),
                ),
            ] {
                label(
                    root,
                    rect(18., y, 170., 22.),
                    crate::i18n::tr(title),
                    13.,
                    0.,
                    false,
                );
                let names = crate::tiling::Layout::ALL.map(|layout| layout.screen_name(area));
                let choice = popup(
                    root,
                    rect(196., y - 2., width - 214., 26.),
                    &names,
                    target,
                    tag,
                );
                let selected =
                    crate::tile_manager::default_layout(defaults, portrait).selection_index();
                let _: () = msg_send![choice, selectItemAtIndex:selected];
                let _: () = msg_send![choice, setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr(title))];
            }
            label(
                root,
                rect(18., height - 320., width - 36., 20.),
                crate::i18n::tr("Se usan si el escritorio no tiene una plantilla propia."),
                11.,
                0.,
                true,
            );
            let title = label(
                root,
                rect(18., height - 364., width - 90., 24.),
                "",
                14.,
                0.3,
                false,
            );
            let enabled = toggle(
                root,
                width - 58.,
                height - 364.,
                crate::i18n::tr("Mosaico en este escritorio"),
                target,
                41,
                true,
            );
            for (i, layout) in crate::tiling::Layout::ALL.into_iter().enumerate() {
                let clear: Obj = msg_send![class!(NSColor), clearColor];
                let backing = preferences::surface(root, cards[i], clear, 10.);
                let _: () = msg_send![backing, setBorderWidth:1f64];
                let b = button(root, cards[i], layout.name(), target, 80 + i as isize);
                let _: () = msg_send![b, setButtonType:1usize];
                let _: () = msg_send![b, setBezelStyle:6usize];
                let _: () = msg_send![b, setBordered:false];
                let _: () = msg_send![b, setImagePosition:5usize];
                let font: Obj = msg_send![class!(NSFont), systemFontOfSize:11f64,weight:0.2f64];
                let _: () = msg_send![b, setFont:font];
                let _: () = msg_send![b, setAccessibilityLabel:&*NSString::from_str(&crate::tr_format!("Plantilla: {}", "Layout: {}", layout.name()))];
                self.tile_choices.push((b, backing));
            }
            // Anchor subsections below the grid regardless of the number of columns.
            let last_row = cards.last().map_or(515., |card| card.origin.y);
            let actions_row = last_row - 38.;
            let gestures_top = actions_row - 16.;
            button(
                root,
                rect(15., actions_row, (width - 36.) / 2., 28.),
                crate::i18n::tr("Rejilla y plantillas…"),
                target,
                49,
            );
            button(
                root,
                rect(width / 2. + 3., actions_row, (width - 36.) / 2., 28.),
                crate::i18n::tr("Selector de plantillas"),
                target,
                57,
            );
            let tabs_top = gestures_top - 340.;
            for (top, height, title) in [
                (gestures_top, 326., "Colocación y gestos"),
                (tabs_top, 156., "Pestañas del mosaico"),
            ] {
                card(root, rect(0., top - height, width, height));
                label(
                    root,
                    rect(18., top - 36., width - 206., 24.),
                    crate::i18n::tr(title),
                    14.,
                    0.3,
                    false,
                );
            }
            card(root, rect(0., 10., width, 72.));
            label(
                root,
                rect(18., 49., width - 206., 22.),
                crate::i18n::tr("Excepciones"),
                14.,
                0.3,
                false,
            );
            let simple_row = gestures_top - 72.;
            let animation_row = simple_row - 34.;
            let bounce_row = animation_row - 34.;
            let preview_row = bounce_row - 34.;
            let live_row = preview_row - 34.;
            let magnet_row = live_row - 34.;
            let float_drop_row = magnet_row - 34.;
            let groups_row = tabs_top - 72.;
            let max_row = groups_row - 34.;
            let alignment_row = max_row - 34.;
            label(
                root,
                rect(18., animation_row, width - 90., 22.),
                crate::i18n::tr("Animar colocaciones"),
                13.,
                0.,
                false,
            );
            self.animate_switch = toggle(
                root,
                width - 58.,
                animation_row,
                crate::i18n::tr("Animar colocaciones"),
                target,
                63,
                crate::tile_manager::pref_or(defaults, "tile.animate", 1) != 0,
            );
            let bounce_title = crate::i18n::tr("Rebote suave al redimensionar");
            label(
                root,
                rect(32., bounce_row, width - 104., 22.),
                bounce_title,
                13.,
                0.,
                false,
            );
            self.bounce_switch = toggle(
                root,
                width - 58.,
                bounce_row,
                bounce_title,
                target,
                71,
                crate::tile_manager::pref(defaults, crate::tile_manager::BOUNCE_PREF) == 1,
            );
            let _: () = msg_send![self.bounce_switch,setEnabled:crate::tile_manager::pref_or(defaults, "tile.animate", 1)!=0];
            let float_drop_label = label(
                root,
                rect(18., float_drop_row, width - 90., 22.),
                crate::i18n::tr("Zona superior: flotante / mosaico"),
                13.,
                0.,
                false,
            );
            let float_drop_switch = toggle(
                root,
                width - 58.,
                float_drop_row,
                crate::i18n::tr("Zona superior: flotante / mosaico"),
                target,
                68,
                crate::tile_manager::pref_or(defaults, "tile.shake", 1) != 0,
            );
            let float_drop_tip = if crate::i18n::is_english() {
                ns_string!(
                    "Moving a window shows a box at the top center of the display. Drop inside to make it floating or return it to tiling; leaving cancels."
                )
            } else {
                ns_string!(
                    "Al mover una ventana aparece un recuadro arriba, en el centro de la pantalla. Suelta dentro para hacerla flotante o devolverla al mosaico; salir cancela."
                )
            };
            for control in [float_drop_label, float_drop_switch] {
                let _: () = msg_send![control, setToolTip:float_drop_tip];
            }
            label(
                root,
                rect(18., simple_row, width - 90., 22.),
                crate::i18n::tr("Colocación inteligente"),
                13.,
                0.,
                false,
            );
            toggle(
                root,
                width - 58.,
                simple_row,
                crate::i18n::tr("Colocación inteligente"),
                target,
                43,
                crate::tile_manager::pref(defaults, "tile.simple") == 0,
            );
            label(
                root,
                rect(18., preview_row, width - 90., 22.),
                crate::i18n::tr("Previsualizar al redimensionar"),
                13.,
                0.,
                false,
            );
            toggle(
                root,
                width - 58.,
                preview_row,
                crate::i18n::tr("Previsualizar al redimensionar"),
                target,
                61,
                crate::tile_manager::pref(defaults, "tile.resize.preview") != 0,
            );
            let live_title = crate::i18n::tr("Ajustar vecinas durante el arrastre");
            let live_label = label(
                root,
                rect(18., live_row, width - 90., 22.),
                live_title,
                13.,
                0.,
                false,
            );
            let live_switch = toggle(
                root,
                width - 58.,
                live_row,
                live_title,
                target,
                69,
                crate::tile_manager::pref(defaults, "tile.resize.live") != 0,
            );
            let help = NSString::from_str(crate::i18n::tr(
                "Mueve las ventanas vecinas al redimensionar. Si se desactiva, se ajustan al soltar; la guía es independiente.",
            ));
            for view in [live_label, live_switch] {
                let _: () = msg_send![view, setToolTip:&*help];
            }
            let _: () = msg_send![live_switch, setAccessibilityHelp:&*help];
            let magnet_title = crate::i18n::tr("Bordes magnéticos");
            let magnet_label = label(
                root,
                rect(18., magnet_row, width - 90., 22.),
                magnet_title,
                13.,
                0.,
                false,
            );
            let magnet_switch = toggle(
                root,
                width - 58.,
                magnet_row,
                magnet_title,
                target,
                70,
                crate::tile_manager::pref_or(defaults, crate::tile_manager::MAGNET_PREF, 1) != 0,
            );
            let help = NSString::from_str(crate::i18n::tr(
                "Encaja las divisiones del mosaico en los tercios y la mitad. Desactívalo para redimensionar sin atracción, brillo ni respuesta háptica.",
            ));
            for view in [magnet_label, magnet_switch] {
                let _: () = msg_send![view, setToolTip:&*help];
            }
            let _: () = msg_send![magnet_switch, setAccessibilityHelp:&*help];
            label(
                root,
                rect(18., groups_row, width - 90., 22.),
                crate::i18n::tr("Agrupar como pestañas"),
                13.,
                0.,
                false,
            );
            toggle(
                root,
                width - 58.,
                groups_row,
                crate::i18n::tr("Agrupar como pestañas"),
                target,
                65,
                crate::tile_manager::pref_or(defaults, "tile.groups", 1) != 0,
            );
            label(
                root,
                rect(18., max_row, width - 300., 22.),
                crate::i18n::tr("Máximo de pestañas (2–20)"),
                13.,
                0.,
                false,
            );
            let max_field = alloc_view(
                class!(NSTextField),
                rect(width - 118., max_row - 2., 60., 26.),
            );
            let _: () = msg_send![&max_field,setStringValue:&*NSString::from_str(&crate::tile_manager::max_group_tabs(defaults).to_string())];
            let _: () = msg_send![&max_field,setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr("Máximo de pestañas"))];
            let _: () = msg_send![&max_field,setTarget:target];
            let _: () = msg_send![&max_field,setAction:sel!(change:)];
            let _: () = msg_send![&max_field,setTag:66isize];
            let _: () = msg_send![root,addSubview:&*max_field];
            label(
                root,
                rect(18., alignment_row, width - 210., 22.),
                crate::i18n::tr("Alineación de pestañas"),
                13.,
                0.,
                false,
            );
            let alignment = popup(
                root,
                rect(width - 178., alignment_row - 2., 160., 26.),
                &[crate::i18n::tr("Izquierda"), crate::i18n::tr("Centro")],
                target,
                67,
            );
            let selected =
                isize::from(crate::tile_manager::pref(defaults, "tile.groups.centered") == 1);
            let _: () = msg_send![alignment,selectItemAtIndex:selected];
            let _: () = msg_send![alignment,setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr("Alineación de pestañas"))];
            let hint = label(root, rect(18., 20., width - 211., 24.), "", 11., 0., true);
            button(
                root,
                rect(width - 183., 29., 165., 30.),
                crate::i18n::tr("Apps flotantes…"),
                target,
                46,
            );
            self.tile_controls = vec![title, enabled, hint];
            finish_settings_scroll(Retained::as_ptr(&scroll) as Obj, root);
            self.refresh_tile_controls();
        }
    }
    fn refresh_picker_hint(&self) {
        if self.picker_hint.is_null() {
            return;
        }
        unsafe {
            text(
                self.picker_hint,
                if self
                    .shortcuts
                    .available(crate::tile_hotkey::Action::Layouts)
                {
                    crate::i18n::tr("Atajo listo · abre el selector en la pantalla del cursor.")
                } else {
                    crate::i18n::tr(
                        "Atajo no disponible: revisa tiling, Accesibilidad o la combinación.",
                    )
                },
            );
        }
    }
    fn show_picker_settings(&mut self) {
        unsafe {
            if self.picker_settings.is_none() {
                let panel = window(rect(0., 0., 480., 340.), 1 | 2 | 4);
                let _: () = msg_send![&panel,setTitle:&*NSString::from_str(crate::i18n::tr("Selector de distribuciones"))];
                let _: () = msg_send![&panel, center];
                let root: Obj = msg_send![&panel, contentView];
                let target = Retained::as_ptr(&self.target) as Obj;
                let defaults = Retained::as_ptr(&self.defaults) as Obj;
                label(
                    root,
                    rect(20., 298., 440., 24.),
                    crate::i18n::tr("Plantillas en la pantalla del cursor"),
                    16.,
                    0.3,
                    false,
                );
                label(
                    root,
                    rect(20., 271., 440., 22.),
                    crate::i18n::tr(
                        "Previsualiza con el ratón o las flechas. Intro aplica; Esc cancela.",
                    ),
                    11.,
                    0.,
                    true,
                );
                label(
                    root,
                    rect(20., 227., 160., 24.),
                    crate::i18n::tr("Abrir selector"),
                    13.,
                    0.,
                    false,
                );
                let mods = popup(
                    root,
                    rect(200., 224., 125., 30.),
                    &crate::tile_hotkey::MODIFIERS
                        .iter()
                        .map(|v| v.0)
                        .collect::<Vec<_>>(),
                    target,
                    55,
                );
                let keys = popup(
                    root,
                    rect(330., 224., 130., 30.),
                    &crate::tile_hotkey::KEYS
                        .iter()
                        .map(|v| v.0)
                        .collect::<Vec<_>>(),
                    target,
                    56,
                );
                let _: () = msg_send![mods,selectItemAtIndex:crate::tile_hotkey::modifier_index(crate::tile_manager::pref(defaults,"tile.picker.mods")) as isize];
                let _: () = msg_send![keys,selectItemAtIndex:crate::tile_hotkey::key_index(crate::tile_manager::pref_or(defaults,"tile.picker.key",2)) as isize];
                self.picker_mods = mods;
                self.picker_keys = keys;
                button(
                    root,
                    rect(18., 142., 230., 30.),
                    crate::i18n::tr("Buscar atajos libres"),
                    target,
                    58,
                );
                self.picker_suggestions = popup(
                    root,
                    rect(20., 100., 290., 30.),
                    &[crate::i18n::tr("Busca sugerencias en este Mac")],
                    target,
                    59,
                );
                let _: () = msg_send![self.picker_suggestions,setEnabled:false];
                self.picker_apply = button(
                    root,
                    rect(320., 100., 140., 30.),
                    crate::i18n::tr("Usar sugerido"),
                    target,
                    60,
                );
                let _: () = msg_send![self.picker_apply,setEnabled:false];
                label(
                    root,
                    rect(20., 56., 440., 36.),
                    crate::i18n::tr(
                        "Se comprueban reservas globales y atajos del sistema.\nOtras apps pueden tener atajos propios no detectables.",
                    ),
                    11.,
                    0.,
                    true,
                );
                self.picker_hint = label(root, rect(20., 186., 440., 30.), "", 11., 0., true);
                button(
                    root,
                    rect(270., 20., 190., 32.),
                    crate::i18n::tr("Mostrar plantillas"),
                    target,
                    57,
                );
                self.picker_settings = Some(panel);
            }
            self.refresh_picker_hint();
            let _: () = msg_send![self.picker_settings.as_ref().unwrap(),makeKeyAndOrderFront:ptr::null::<AnyObject>()];
        }
    }
    fn find_picker_shortcuts(&mut self) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let excluded = [(
            crate::tile_hotkey::key_index(crate::tile_manager::pref(defaults, "tile.key")),
            crate::tile_hotkey::modifier_index(crate::tile_manager::pref(defaults, "tile.mods")),
        )];
        let suggestions = crate::tile_hotkey::suggestions(&excluded);
        self.suggested_shortcuts = suggestions.clone().unwrap_or_default();
        unsafe {
            let _: () = msg_send![self.picker_suggestions, removeAllItems];
            for &(key, mods) in &self.suggested_shortcuts {
                let _: () = msg_send![self.picker_suggestions,addItemWithTitle:&*NSString::from_str(&crate::tile_hotkey::title(key,mods))];
            }
            let _: () =
                msg_send![self.picker_suggestions,setEnabled:!self.suggested_shortcuts.is_empty()];
            let _: () =
                msg_send![self.picker_apply,setEnabled:!self.suggested_shortcuts.is_empty()];
            text(
                self.picker_hint,
                if suggestions.is_none() {
                    crate::i18n::tr("No se pudieron consultar los atajos del sistema.")
                } else if self.suggested_shortcuts.is_empty() {
                    crate::i18n::tr("No se encontraron combinaciones libres. Prueba otra tecla.")
                } else {
                    crate::i18n::tr(
                        "Sugerencias comprobadas en este Mac. Elige una y pulsa Usar sugerido.",
                    )
                },
            );
        }
    }
    fn toggle_picker(&mut self) {
        self.toggle_picker_for(None);
    }
    fn toggle_picker_for(&mut self, workspace: Option<crate::tile_manager::Workspace>) {
        if self.tiling_paused {
            self.show_notice(
                crate::i18n::tr("Reanuda Mosaico antes de cambiar la plantilla."),
                crate::discovery::NoticeKind::Info,
            );
            return;
        }
        if self.layout_picker.is_some() {
            self.dismiss_layout_picker();
            return;
        }
        if self.transfer.is_some() || self.tab_menu.is_some() || self.scene_owns_geometry() {
            self.show_notice(
                crate::i18n::tr(
                    "Espera a que termine el cambio de escritorio o el traslado anterior.",
                ),
                crate::discovery::NoticeKind::Work,
            );
            return;
        }
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        if self.sleeping
            || crate::desktop_mode::active()
            || self.switching.is_some()
            || !ax::trusted()
            || crate::tile_manager::pref(defaults, "tile.enabled") == 0
        {
            self.feedback(crate::i18n::tr(
                "Activa tiling y Accesibilidad para usar las plantillas.",
            ));
            self.refresh_picker_hint();
            return;
        }
        self.pending_focus = None;
        self.tile_manager.refresh_for_picker(defaults);
        let context = match workspace {
            Some(key) => self.tile_manager.picker_context_for(key),
            None => self.tile_manager.picker_context(),
        };
        let Some(context) = context else {
            self.feedback(crate::i18n::tr(
                "Activa el mosaico en el escritorio de esta pantalla.",
            ));
            return;
        };
        self.layout_picker = crate::tile_picker::Picker::new(
            context,
            Retained::as_ptr(&self.target) as Obj,
            defaults,
        );
        let Some(picker) = &self.layout_picker else {
            return;
        };
        picker.show();
        crate::interaction_trace::mark(crate::interaction_trace::Stage::Preview);
        self.update_tile_timer();
    }
    fn commit_picker(&mut self) {
        let Some(picker) = self.layout_picker.take() else {
            return;
        };
        let Some(selection) = picker.selection() else {
            self.layout_picker = Some(picker);
            return;
        };
        if let crate::tile_picker::Selection::Scene(id) = selection {
            drop(picker);
            self.dismiss_layout_picker();
            self.restore_scene(&id);
            return;
        }
        let context = picker.context.clone();
        drop(picker);
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        self.tile_manager.refresh_for_picker(defaults);
        let applied = match selection {
            crate::tile_picker::Selection::Layout(layout) => {
                self.tile_manager.apply_template(defaults, &context, layout)
            }
            crate::tile_picker::Selection::Custom(distribution) => self
                .tile_manager
                .apply_custom_distribution(defaults, &context, &distribution),
            crate::tile_picker::Selection::Scene(_) => unreachable!(),
        };
        if applied {
            self.tile_manager.tick(defaults);
            if context.desktop.order.is_empty() {
                self.feedback(crate::i18n::tr(
                    "Plantilla guardada. Aún no hay ventanas en mosaico en esta pantalla.",
                ));
            }
        } else {
            self.feedback(crate::i18n::tr(
                "La pantalla o sus ventanas han cambiado. Abre de nuevo el selector.",
            ));
        }
        self.hover_resume = Instant::now() + Duration::from_millis(300);
        self.update_tile_timer();
        self.refresh_tile_controls();
    }
    fn show_tile_grid(&mut self) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        self.custom_display = self
            .tile_manager
            .custom_context(defaults, None)
            .ok()
            .map(|c| c.workspace.0);
        unsafe {
            if self.tile_grid_window.is_none() {
                let w = window(rect(0., 0., 520., 620.), 1 | 2 | 4);
                let _: () = msg_send![&w,setTitle:&*NSString::from_str(crate::i18n::tr("Rejilla y plantillas"))];
                let _: () = msg_send![&w, center];
                let root: Obj = msg_send![&w, contentView];
                let target = Retained::as_ptr(&self.target) as Obj;
                label(
                    root,
                    rect(22., 574., 476., 26.),
                    crate::i18n::tr("Rejilla y plantillas"),
                    18.,
                    0.3,
                    false,
                );
                label(
                    root,
                    rect(22., 533., 400., 22.),
                    crate::i18n::tr("Ajustar tamaños a una rejilla virtual"),
                    14.,
                    0.,
                    false,
                );
                self.tile_grid_toggle = toggle(
                    root,
                    455.,
                    533.,
                    crate::i18n::tr("Activar rejilla virtual"),
                    target,
                    50,
                    crate::tile_manager::pref(defaults, "tile.grid.enabled") != 0,
                );
                label(
                    root,
                    rect(22., 504., 476., 20.),
                    crate::i18n::tr("Las divisiones se alinean sin dejar huecos entre ventanas."),
                    12.,
                    0.,
                    true,
                );
                for (i, (name, key, fallback, max)) in [
                    (
                        crate::i18n::tr("Columnas (2–240)"),
                        "tile.grid.columns",
                        120,
                        240,
                    ),
                    (crate::i18n::tr("Filas (2–60)"), "tile.grid.rows", 6, 60),
                ]
                .iter()
                .enumerate()
                {
                    let x = 22. + i as f64 * 256.;
                    label(root, rect(x, 475., 220., 20.), name, 12., 0., false);
                    let field = alloc_view(class!(NSTextField), rect(x, 443., 220., 26.));
                    let _: () = msg_send![&field,setStringValue:&*NSString::from_str(&crate::tile_manager::grid_count(defaults,key,*fallback,*max).to_string())];
                    let _: () = msg_send![&field,setAccessibilityLabel:&*NSString::from_str(name)];
                    let _: () = msg_send![root,addSubview:&*field];
                    self.tile_grid_fields.push(Retained::as_ptr(&field) as Obj);
                }
                button(
                    root,
                    rect(350., 400., 148., 30.),
                    crate::i18n::tr("Aplicar rejilla"),
                    target,
                    51,
                );
                card(root, rect(14., 104., 492., 280.));
                label(
                    root,
                    rect(28., 346., 460., 24.),
                    crate::i18n::tr("Plantillas personalizadas"),
                    15.,
                    0.3,
                    false,
                );
                let name = alloc_view(class!(NSTextField), rect(28., 303., 320., 27.));
                let _: () = msg_send![&name,setPlaceholderString:&*NSString::from_str(crate::i18n::tr("Nombre de la plantilla"))];
                let _: () = msg_send![&name,setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr("Nombre de la plantilla"))];
                let _: () = msg_send![root,addSubview:&*name];
                self.custom_name = Retained::as_ptr(&name) as Obj;
                button(
                    root,
                    rect(360., 301., 132., 30.),
                    crate::i18n::tr("Guardar actual"),
                    target,
                    95,
                );
                self.custom_menu = popup(root, rect(26., 254., 324., 30.), &[], target, 96);
                let _: () = msg_send![self.custom_menu,setAccessibilityLabel:&*NSString::from_str(crate::i18n::tr("Plantillas guardadas"))];
                self.custom_delete = button(
                    root,
                    rect(360., 254., 132., 30.),
                    crate::i18n::tr("Eliminar"),
                    target,
                    98,
                );
                let preview = alloc_view(class!(NSImageView), rect(26., 124., 220., 116.));
                let _: () = msg_send![root,addSubview:&*preview];
                self.custom_preview = Retained::as_ptr(&preview) as Obj;
                self.custom_info = wrapping_label(root, rect(260., 175., 232., 64.), "", 12.);
                self.custom_apply = button(
                    root,
                    rect(360., 128., 132., 30.),
                    crate::i18n::tr("Aplicar plantilla"),
                    target,
                    97,
                );
                label(
                    root,
                    rect(22., 82., 476., 18.),
                    crate::i18n::tr("Copia rápida del escritorio actual"),
                    11.,
                    0.,
                    true,
                );
                button(
                    root,
                    rect(18., 48., 230., 30.),
                    crate::i18n::tr("Guardar copia rápida"),
                    target,
                    52,
                );
                button(
                    root,
                    rect(272., 48., 230., 30.),
                    crate::i18n::tr("Restaurar copia rápida"),
                    target,
                    53,
                );
                self.tile_grid_status = wrapping_label(
                    root,
                    rect(22., 3., 476., 42.),
                    crate::i18n::tr(
                        "Se guardan divisiones y proporciones; no se abren aplicaciones.",
                    ),
                    11.,
                );
                self.tile_grid_window = Some(w);
            }
            self.refresh_custom_templates(None);
            let _: () = msg_send![self.tile_grid_window.as_ref().unwrap(),makeKeyAndOrderFront:ptr::null::<AnyObject>()];
        }
    }
    fn refresh_custom_templates(&mut self, selected: Option<&str>) {
        if self.custom_menu.is_null() {
            return;
        }
        unsafe {
            let index: isize = msg_send![self.custom_menu, indexOfSelectedItem];
            let previous = self
                .custom_templates
                .get(index.max(0) as usize)
                .map(|t| t.id.clone());
            let selected = selected.map(str::to_owned).or(previous);
            self.custom_templates =
                crate::custom_templates::entries(Retained::as_ptr(&self.defaults) as Obj);
            let _: () = msg_send![self.custom_menu, removeAllItems];
            for template in &self.custom_templates {
                let _: () = msg_send![self.custom_menu,addItemWithTitle:&*NSString::from_str(&template.name)];
            }
            if self.custom_templates.is_empty() {
                let _: () = msg_send![self.custom_menu,addItemWithTitle:&*NSString::from_str(crate::i18n::tr("Ninguna plantilla guardada"))];
            } else if let Some(index) =
                selected.and_then(|id| self.custom_templates.iter().position(|t| t.id == id))
            {
                let _: () = msg_send![self.custom_menu,selectItemAtIndex:index as isize];
            }
            self.refresh_custom_preview();
        }
    }
    fn refresh_custom_preview(&self) {
        if self.custom_menu.is_null() {
            return;
        }
        unsafe {
            let index: isize = msg_send![self.custom_menu, indexOfSelectedItem];
            let template = usize::try_from(index)
                .ok()
                .and_then(|i| self.custom_templates.get(i));
            let _: () = msg_send![self.custom_apply,setEnabled:template.is_some()];
            let _: () = msg_send![self.custom_delete,setEnabled:template.is_some()];
            let size = self
                .custom_display
                .and_then(crate::tile_manager::area)
                .map_or(objc2_foundation::NSSize::new(1600., 1000.), |r| r.size);
            if let Some(template) = template {
                if let Some(desktop) = template.preview() {
                    let image = crate::layout_thumbnail::custom_image(&desktop, size);
                    let _: () = msg_send![self.custom_preview,setImage:&*image];
                }
                text(
                    self.custom_info,
                    &crate::tr_format!(
                        "{} {}\nDivisiones y proporciones guardadas.\nSe conserva la rejilla actual.",
                        "{} {}\nSaved divisions and proportions.\nThe current grid is kept.",
                        template.count,
                        if template.count == 1 {
                            crate::i18n::tr("ventana")
                        } else {
                            crate::i18n::tr("ventanas")
                        }
                    ),
                );
            } else {
                let _: () = msg_send![self.custom_preview,setImage:ptr::null::<AnyObject>()];
                text(
                    self.custom_info,
                    crate::i18n::tr("Guarda el mosaico actual.\nReutilízalo con otras ventanas."),
                );
            }
        }
    }
    fn custom_action(&mut self, tag: isize) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        if tag == 96 {
            self.refresh_custom_preview();
            return;
        }
        if self.switching.is_some()
            || self.transfer.is_some()
            || self.layout_picker.is_some()
            || self.sleeping
        {
            unsafe {
                text(
                    self.tile_grid_status,
                    crate::i18n::tr(
                        "Espera a que termine la operación actual antes de cambiar una plantilla.",
                    ),
                );
            }
            return;
        }
        unsafe {
            let index: isize = msg_send![self.custom_menu, indexOfSelectedItem];
            let selected = usize::try_from(index)
                .ok()
                .and_then(|i| self.custom_templates.get(i))
                .cloned();
            if tag == 98 {
                if let Some(template) = selected {
                    crate::custom_templates::remove(defaults, &template.id);
                    self.refresh_custom_templates(None);
                    text(
                        self.tile_grid_status,
                        crate::i18n::tr("Plantilla eliminada. El mosaico actual se conserva."),
                    );
                }
                return;
            }
            let context = match self
                .tile_manager
                .custom_context(defaults, self.custom_display)
            {
                Ok(context) => context,
                Err(message) => {
                    text(self.tile_grid_status, message);
                    return;
                }
            };
            self.custom_display = Some(context.workspace.0);
            if tag == 95 {
                let name: *mut NSString = msg_send![self.custom_name, stringValue];
                let name = name.as_ref().map(ToString::to_string).unwrap_or_default();
                let result = context
                    .desktop
                    .save_distribution(context.area)
                    .ok_or(crate::i18n::tr("Esta distribución no se puede guardar."))
                    .and_then(|data| crate::custom_templates::save(defaults, &name, data));
                match result {
                    Ok(id) => {
                        self.refresh_custom_templates(Some(&id));
                        text(
                            self.tile_grid_status,
                            crate::i18n::tr(
                                "Plantilla guardada. Puedes aplicarla en otros escritorios con el mismo número de ventanas.",
                            ),
                        );
                    }
                    Err(message) => text(self.tile_grid_status, message),
                }
            } else if let Some(template) = selected {
                if template.count != context.desktop.order.len() {
                    text(
                        self.tile_grid_status,
                        &crate::tr_format!(
                            "Esta plantilla tiene {} huecos. Necesitas {} ventanas en mosaico en esta pantalla; ahora hay {}.",
                            "This layout has {} slots. You need {} tiled windows on this display; there are {} now.",
                            template.count,
                            template.count,
                            context.desktop.order.len()
                        ),
                    );
                } else if self.tile_manager.apply_custom_distribution(
                    defaults,
                    &context,
                    &template.distribution,
                ) {
                    text(
                        self.tile_grid_status,
                        crate::i18n::tr(
                            "Plantilla aplicada conservando sus divisiones y proporciones.",
                        ),
                    );
                    self.refresh_tile_controls();
                    self.update_tile_timer();
                } else {
                    text(
                        self.tile_grid_status,
                        crate::i18n::tr(
                            "Las ventanas o la pantalla han cambiado, o sus tamaños mínimos no caben en esta distribución.",
                        ),
                    );
                }
            }
        }
    }
    fn show_tile_rules(&mut self) {
        unsafe {
            if self.tile_rules_window.is_none() {
                let w = window(rect(0., 0., 480., 430.), 1 | 2 | 4);
                let _: () = msg_send![&w,setTitle:&*NSString::from_str(crate::i18n::tr("Aplicaciones flotantes"))];
                let _: () = msg_send![&w, center];
                let root: Obj = msg_send![&w, contentView];
                let target = Retained::as_ptr(&self.target) as Obj;
                label(
                    root,
                    rect(22., 385., 435., 24.),
                    crate::i18n::tr("Abrir como flotantes"),
                    18.,
                    0.3,
                    false,
                );
                label(
                    root,
                    rect(22., 356., 435., 20.),
                    crate::i18n::tr("Se aplica a las nuevas ventanas de estas aplicaciones."),
                    12.,
                    0.,
                    true,
                );
                label(
                    root,
                    rect(22., 332., 435., 20.),
                    crate::i18n::tr("Puedes devolver cada ventana al tile con tu atajo."),
                    12.,
                    0.,
                    true,
                );
                let scroll = alloc_view(class!(NSScrollView), rect(18., 65., 444., 250.));
                let _: () = msg_send![&scroll,setHasVerticalScroller:true];
                let _: () = msg_send![&scroll,setAutohidesScrollers:true];
                let _: () = msg_send![&scroll,setDrawsBackground:false];
                let _: () = msg_send![root,addSubview:&*scroll];
                self.tile_rules_scroll = Retained::as_ptr(&scroll) as Obj;
                button(
                    root,
                    rect(18., 18., 190., 30.),
                    crate::i18n::tr("Añadir aplicación…"),
                    target,
                    47,
                );
                button(
                    root,
                    rect(343., 18., 119., 30.),
                    crate::i18n::tr("Cerrar"),
                    target,
                    48,
                );
                self.tile_rules_window = Some(w);
            }
            self.rebuild_tile_rules();
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app,activateIgnoringOtherApps:true];
            let _: () = msg_send![self.tile_rules_window.as_ref().unwrap(),makeKeyAndOrderFront:ptr::null::<AnyObject>()];
        }
    }
    fn rebuild_tile_rules(&mut self) {
        if self.tile_rules_scroll.is_null() {
            return;
        }
        unsafe {
            let entries = crate::tile_rules::entries(Retained::as_ptr(&self.defaults) as Obj);
            self.tile_rule_ids = entries.iter().map(|(id, _)| id.clone()).collect();
            let height = (entries.len() as f64 * 60.).max(250.);
            let document = alloc_view(class!(NSView), rect(0., 0., 426., height));
            let root = Retained::as_ptr(&document) as Obj;
            if entries.is_empty() {
                label(
                    root,
                    rect(12., height - 45., 400., 24.),
                    crate::i18n::tr("Ninguna aplicación: las ventanas usarán mosaico."),
                    12.,
                    0.,
                    true,
                );
            }
            for (i, (id, name)) in entries.iter().enumerate() {
                let y = height - (i + 1) as f64 * 60.;
                label(root, rect(12., y + 28., 298., 22.), name, 13., 0.3, false);
                label(root, rect(12., y + 8., 298., 18.), id, 10., 0., true);
                let remove = button(
                    root,
                    rect(326., y + 15., 88., 28.),
                    crate::i18n::tr("Quitar"),
                    Retained::as_ptr(&self.target) as Obj,
                    2000 + i as isize,
                );
                let _: () = msg_send![remove,setAccessibilityLabel:&*NSString::from_str(&crate::tr_format!("Quitar {name}", "Remove {name}"))];
            }
            let _: () = msg_send![self.tile_rules_scroll,setDocumentView:&*document];
        }
    }
    fn add_tile_rule(&mut self) {
        if let Some((id, name)) = self.choose_rule_app() {
            crate::tile_rules::set(Retained::as_ptr(&self.defaults) as Obj, &id, Some(&name));
            self.rebuild_tile_rules();
        }
    }
    fn choose_rule_app(&mut self) -> Option<(String, String)> {
        unsafe {
            let panel: Obj = msg_send![class!(NSOpenPanel), openPanel];
            let _: () = msg_send![panel,setTitle:&*NSString::from_str(crate::i18n::tr("Selecciona una aplicación"))];
            let _: () = msg_send![panel,setCanChooseFiles:true];
            let _: () = msg_send![panel,setCanChooseDirectories:false];
            let _: () = msg_send![panel,setAllowsMultipleSelection:false];
            let _: () = msg_send![panel,setTreatsFilePackagesAsDirectories:false];
            let types: Obj = msg_send![class!(NSArray),arrayWithObject:&*NSString::from_str("app")];
            let _: () = msg_send![panel,setAllowedFileTypes:types];
            let directory: Obj =
                msg_send![class!(NSURL),fileURLWithPath:&*NSString::from_str("/Applications")];
            let _: () = msg_send![panel,setDirectoryURL:directory];
            let result: isize = msg_send![panel, runModal];
            if result == 1 {
                let url: Obj = msg_send![panel, URL];
                if let Some(app) = crate::tile_rules::bundle(url) {
                    return Some(app);
                } else {
                    self.feedback(crate::i18n::tr(
                        "La aplicación seleccionada no tiene identificador de bundle.",
                    ));
                }
            }
            None
        }
    }
    unsafe fn build_application_page(&mut self, root: Obj, target: Obj) {
        unsafe {
            let bounds: NSRect = msg_send![root, bounds];
            let scroll = alloc_view(class!(NSScrollView), bounds);
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setAutohidesScrollers:true];
            let _: () = msg_send![&scroll, setDrawsBackground:false];
            let _: () = msg_send![root, addSubview:&*scroll];
            let width = bounds.size.width - 16.;
            let document = alloc_view(class!(NSView), rect(0., 0., width, SETTINGS_GENERAL_HEIGHT));
            let root = Retained::as_ptr(&document) as Obj;
            self.general_content(root, target, width);
            finish_settings_scroll(Retained::as_ptr(&scroll) as Obj, root);
        }
    }
    fn bar_background(&self) -> Option<[f64; 3]> {
        crate::bar_background::decode(crate::tile_manager::pref(
            Retained::as_ptr(&self.defaults) as Obj,
            "barBackground",
        ))
    }

    fn paint_bar_background(&self, rgb: Option<[f64; 3]>) {
        unsafe {
            let button: Obj = msg_send![&self.status, button];
            crate::bar_background::apply(button, rgb);
        }
    }
    unsafe fn build_space_page(&mut self, root: Obj, target: Obj) {
        unsafe {
            self.space_page = root;
            let bounds: NSRect = msg_send![root, bounds];
            let width = bounds.size.width - 16.;
            let height = bounds.size.height;
            let desktop_icons = crate::desktop_icons::supported();
            let widget_height = if desktop_icons { 88. } else { 144. };
            let color_offset = if desktop_icons { 75. } else { 85. };
            card(root, rect(0., height - widget_height, width, widget_height));
            label(
                root,
                rect(18., height - 38., width - 36., 22.),
                crate::i18n::tr("Fondo del widget"),
                14.,
                0.3,
                false,
            );
            label(
                root,
                rect(18., height - color_offset, 90., 22.),
                crate::i18n::tr("Color"),
                13.,
                0.,
                false,
            );
            settings_colors::picker(
                root,
                target,
                width - 67.,
                height - color_offset - 5.,
                settings_colors::WIDGET,
                crate::i18n::tr("Fondo del widget"),
                self.bar_background(),
            );
            if desktop_icons {
                card(root, rect(0., height - 155., width, 55.));
                label(
                    root,
                    rect(18., height - 126., width - 190., 22.),
                    crate::i18n::tr("Iconos del escritorio"),
                    12.,
                    0.,
                    false,
                );
                label(
                    root,
                    rect(18., height - 145., width - 190., 20.),
                    crate::i18n::tr("⌥ + clic en AMSpace en la barra de menús"),
                    11.,
                    0.45,
                    false,
                );
                let title = NSString::from_str(crate::i18n::tr("Mostrar u ocultar"));
                let name =
                    NSString::from_str(crate::i18n::tr("Mostrar u ocultar iconos del escritorio"));
                let control: Retained<AnyObject> = msg_send![class!(NSButton), buttonWithTitle:&*title, target:target, action:sel!(toggleDesktopIcons:)];
                let _: () = msg_send![&control, setAccessibilityLabel:&*name];
                let _: () =
                    msg_send![&control, setFrame:rect(width - 166., height - 142., 150., 30.)];
                let _: () = msg_send![root, addSubview:&*control];
            }
            label(
                root,
                rect(18., height - 189., width - 210., 22.),
                crate::i18n::tr("Escritorios"),
                14.,
                0.3,
                false,
            );
            let menu = popup(
                root,
                rect(width - 184., height - 195., 168., 30.),
                &[
                    crate::i18n::tr("Puntos"),
                    crate::i18n::tr("Números"),
                    crate::i18n::tr("Iconos"),
                ],
                target,
                12,
            );
            let _: () = msg_send![menu, selectItemAtIndex:space_style::mode(Retained::as_ptr(&self.defaults) as Obj)];
            card(root, rect(0., 70., width, height - 278.));
            card(root, rect(0., 0., width, 64.));
            let scroll = alloc_view(class!(NSScrollView), rect(0., 72., width, height - 282.));
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setAutohidesScrollers:true];
            let _: () = msg_send![&scroll, setDrawsBackground:false];
            let _: () = msg_send![root, addSubview:&*scroll];
            self.space_scroll = Retained::as_ptr(&scroll) as Obj;
            label(
                root,
                rect(18., 40., width - 102., 22.),
                crate::i18n::tr("Preview al pasar por un escritorio"),
                12.,
                0.,
                false,
            );
            let disabled = value(
                Retained::as_ptr(&self.defaults) as Obj,
                "desktopPreview.disabled",
            );
            toggle(
                root,
                width - 58.,
                40.,
                crate::i18n::tr("Preview al pasar por un escritorio"),
                target,
                62,
                !disabled,
            );
            label(
                root,
                rect(18., 12., width - 102., 22.),
                crate::i18n::tr("Borde al reelegir el escritorio"),
                12.,
                0.,
                false,
            );
            self.flash_switch = toggle(
                root,
                width - 58.,
                12.,
                crate::i18n::tr("Borde al reelegir el escritorio"),
                target,
                64,
                self.flash_enabled,
            );
            self.refresh_space_rows(true);
        }
    }
    fn refresh_space_rows(&mut self, force: bool) {
        if self.space_scroll.is_null() {
            return;
        }
        unsafe {
            let desktops = spaces::settings_desktops();
            if !force && self.space_rows == desktops {
                return;
            }
            self.space_rows = desktops;
            self.space_controls.clear();
            let clip: Obj = msg_send![self.space_scroll, contentView];
            let viewport: NSRect = msg_send![clip, bounds];
            let width = viewport.size.width - 16.;
            let height = (self.space_rows.len() as f64 * 52.).max(viewport.size.height);
            let document = alloc_view(class!(NSView), rect(0., 0., width, height));
            let root = Retained::as_ptr(&document) as Obj;
            let target = Retained::as_ptr(&self.target) as Obj;
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let names: Vec<_> = space_style::ICONS
                .iter()
                .map(|(name, _)| crate::i18n::tr(name))
                .collect();
            let icons_enabled = space_style::mode(defaults) == 2;
            for (index, desktop) in self.space_rows.iter().enumerate() {
                let y = height - (index + 1) as f64 * 52.;
                if index + 1 < self.space_rows.len() {
                    preferences::divider(root, 18., y, width - 36.);
                }
                label(
                    root,
                    rect(18., y + 18., width - 232., 22.),
                    &desktop.title(),
                    13.,
                    0.,
                    false,
                );
                let menu = popup(
                    root,
                    rect(width - 204., y + 13., 190., 30.),
                    &names,
                    target,
                    1000 + index as isize,
                );
                let _: () = msg_send![menu, selectItemAtIndex:space_style::icon(defaults, desktop.id, index) as isize];
                for (i, (name, symbol)) in space_style::ICONS.iter().enumerate().skip(1) {
                    let item: Obj = msg_send![menu, itemAtIndex:i as isize];
                    let image: Obj = msg_send![class!(NSImage), imageWithSystemSymbolName:&*NSString::from_str(symbol), accessibilityDescription:&*NSString::from_str(crate::i18n::tr(name))];
                    if !image.is_null() {
                        let _: () = msg_send![item, setImage:image];
                    }
                }
                let _: () = msg_send![menu, setEnabled:icons_enabled];
                self.space_controls.push(menu);
            }
            if self.space_rows.is_empty() {
                label(
                    root,
                    rect(18., height - 48., width - 36., 24.),
                    crate::i18n::tr("No hay escritorios disponibles en esta pantalla."),
                    12.,
                    0.,
                    true,
                );
            }
            finish_settings_scroll(self.space_scroll, root);
        }
    }
    fn check_updates(&self) {
        if let Some(updater) = &self.updater {
            updater.check();
        } else {
            self.feedback(crate::i18n::tr(
                "Actualizaciones disponibles en el paquete instalado.",
            ));
        }
    }
    fn show_about(&mut self) {
        unsafe {
            if self.about.is_none() {
                let w = window(rect(0., 0., 400., 380.), 1 | 2 | 32768);
                let _: () = msg_send![&w, setTitle:&*NSString::from_str(crate::i18n::tr("Acerca de AMSpace"))];
                let _: () = msg_send![&w, setTitlebarAppearsTransparent:true];
                let _: () = msg_send![&w, setHidesOnDeactivate:false];
                let _: () = msg_send![&w, center];
                let root: Obj = msg_send![&w, contentView];
                let target = Retained::as_ptr(&self.target) as Obj;
                let image = alloc_view(class!(NSImageView), rect(158., 254., 84., 84.));
                let app: Obj = msg_send![class!(NSApplication), sharedApplication];
                let icon: Obj = msg_send![app, applicationIconImage];
                let _: () = msg_send![&image, setImage:icon];
                let _: () = msg_send![root, addSubview:&*image];
                for (y, title, size, weight, secondary) in [
                    (213., "amspace", 27., 0.5, false),
                    (
                        183.,
                        if crate::i18n::is_english() {
                            concat!("Version ", env!("CARGO_PKG_VERSION"))
                        } else {
                            concat!("Versión ", env!("CARGO_PKG_VERSION"))
                        },
                        12.,
                        0.,
                        true,
                    ),
                    (
                        145.,
                        crate::i18n::tr("Creado por Alberto Martín"),
                        15.,
                        0.3,
                        false,
                    ),
                    (118., crate::i18n::tr("Tu espacio. Tu foco."), 12., 0., true),
                    (
                        5.,
                        crate::i18n::tr("© 2026 Alberto Martín · Licencia MIT"),
                        10.,
                        0.,
                        true,
                    ),
                ] {
                    let label = label(
                        root,
                        rect(20., y, 360., 34.),
                        title,
                        size,
                        weight,
                        secondary,
                    );
                    let _: () = msg_send![label, setAlignment:1isize];
                }
                button(
                    root,
                    rect(33., 82., 165., 30.),
                    "Instagram · @amartinro",
                    target,
                    30,
                );
                button(
                    root,
                    rect(202., 82., 165., 30.),
                    "X · @amartinro",
                    target,
                    31,
                );
                button(
                    root,
                    rect(113., 48., 174., 28.),
                    crate::i18n::tr("Historial de versiones"),
                    target,
                    32,
                );
                self.about = Some(w);
            }
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps:true];
            let _: () = msg_send![self.about.as_ref().unwrap(), makeKeyAndOrderFront:ptr::null::<AnyObject>()];
        }
    }
    fn refresh_permission(&mut self) -> bool {
        let trusted = ax::trusted();
        let changed = trusted != self.permission_trusted;
        self.permission_trusted = trusted;
        if trusted {
            self.stop_permission_watch();
        }
        if changed {
            keyboard::invalidate();
            self.configure_hover();
            self.configure_tiling();
            self.update_window();
            if !trusted && !self.sleeping && self.wants_accessibility() {
                self.watch_permission();
            }
        }
        unsafe {
            if let Some(guide) = &self.guide {
                guide.refresh(trusted);
            }
            if changed {
                self.show_permission_status(trusted);
            }
        }
        changed
    }
    fn show_capture_status(&self) {
        if self.capture_status.is_null() {
            return;
        }
        let granted = crate::window_move::veil::allowed();
        let enabled = crate::tile_manager::pref(
            Retained::as_ptr(&self.defaults) as Obj,
            crate::window_move::veil::KEY,
        ) == 1;
        unsafe {
            let tint: Obj = if enabled && !granted {
                msg_send![class!(NSColor), systemOrangeColor]
            } else {
                msg_send![class!(NSColor), secondaryLabelColor]
            };
            let _: () = msg_send![self.capture_status,setTextColor:tint];
            text(
                self.capture_status,
                crate::i18n::tr(capture_status_text(granted, enabled)),
            );
        }
    }
    unsafe fn show_permission_status(&self, trusted: bool) {
        unsafe {
            if !self.permission.is_null() {
                let tint: Obj = if trusted {
                    msg_send![class!(NSColor), secondaryLabelColor]
                } else {
                    msg_send![class!(NSColor), systemOrangeColor]
                };
                let _: () = msg_send![self.permission, setTextColor:tint];
                text(
                    self.permission,
                    if trusted {
                        crate::i18n::tr("● Accesibilidad concedida")
                    } else {
                        crate::i18n::tr("○ Accesibilidad pendiente")
                    },
                );
            }
        }
    }
    fn wants_accessibility(&self) -> bool {
        self.border_enabled
            || self.hover_enabled
            || crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj, "tile.enabled")
                != 0
    }
    fn watch_permission(&mut self) {
        if ax::trusted() {
            self.refresh_permission();
            return;
        }
        if self.permission_trusted {
            // Reconcile a revocation before waiting for the next grant.
            self.refresh_permission();
            if self.permission_trusted || self.permission_deadline.is_some() {
                return;
            }
        }
        if self.sleeping {
            return;
        }
        // TCC has no public trust-change notification. This temporary fallback
        // covers consent while System Settings, not AMSpace, owns focus.
        self.permission_deadline = Some(Instant::now() + Duration::from_secs(300));
        schedule_app_callback(
            Retained::as_ptr(&self.target) as Obj,
            sel!(permissionTick:),
            0.1,
        );
    }
    fn stop_permission_watch(&mut self) {
        if self.permission_deadline.take().is_none() {
            return;
        }
        unsafe {
            let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*self.target, selector:sel!(permissionTick:), object:ptr::null::<AnyObject>()];
        }
    }
    fn feedback(&self, message: &str) {
        unsafe {
            if !self.feedback.is_null() {
                text(self.feedback, message);
            }
        }
    }
    fn show_notice(&mut self, message: &str, kind: crate::discovery::NoticeKind) {
        self.feedback(message);
        if Self::overlays_blocked() {
            return;
        }
        self.notice
            .get_or_insert_with(crate::discovery::Notice::new)
            .show(message, kind);
        schedule_app_callback(Retained::as_ptr(&self.target) as Obj, sel!(hideNotice:), 5.);
    }
    fn dismiss_notice(&self) {
        if let Some(notice) = &self.notice {
            notice.hide();
            unsafe {
                let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:&*self.target, selector:sel!(hideNotice:), object:ptr::null::<AnyObject>()];
            }
        }
    }

    fn tab_close_requested(&mut self) {
        // The target application owns any save confirmation. A hover queued
        // before the click must not steal its keyboard focus.
        self.supersede_pointer_focus();
        self.update_tile_timer();
    }
    fn show_feedback(&mut self) {
        let target = Retained::as_ptr(&self.target) as Obj;
        self.feedback_panel
            .get_or_insert_with(|| crate::discovery::Feedback::new(target))
            .show();
    }
    fn show_guide(&mut self) {
        self.show_guide_page(0);
    }
    fn show_guide_page(&mut self, page: usize) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let tips = crate::tile_manager::pref_or(defaults, "help.tips", 1) != 0;
        let target = Retained::as_ptr(&self.target) as Obj;
        self.guide
            .get_or_insert_with(|| crate::discovery::Guide::new(target, tips))
            .show(ax::trusted(), tips, page);
        let seen = crate::tile_manager::pref(defaults, "help.seen");
        crate::tile_manager::save(defaults, "help.seen", seen | 1);
    }
    fn show_tip(&mut self, bit: isize, message: &str) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let seen = crate::tile_manager::pref(defaults, "help.seen");
        if crate::tile_manager::pref_or(defaults, "help.tips", 1) != 0 && seen & bit == 0 {
            crate::tile_manager::save(defaults, "help.seen", seen | bit);
            self.show_notice(message, crate::discovery::NoticeKind::Info);
        }
    }
    fn tab_block_reason(&self) -> Option<&'static str> {
        if self.tiling_paused {
            Some(crate::i18n::tr(
                "Mosaico está en pausa. Reanúdalo en Ajustes.",
            ))
        } else if !ax::trusted() {
            Some(crate::i18n::tr(
                "Concede Accesibilidad a AMSpace para gestionar las ventanas.",
            ))
        } else if crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj, "tile.enabled")
            == 0
        {
            Some(crate::i18n::tr(
                "Activa Mosaico en Ajustes para gestionar las pestañas.",
            ))
        } else if self.sleeping
            || crate::desktop_mode::active()
            || self.switching.is_some()
            || self.transfer.is_some()
            || self.layout_picker.is_some()
            || self.scene_owns_geometry()
        {
            Some(crate::i18n::tr(
                "Espera a que termine la transición o cierra el selector de plantillas.",
            ))
        } else {
            None
        }
    }
    fn refresh_pause_button(&self) {
        if self.pause_button.is_null() {
            return;
        }
        unsafe {
            let _: () = msg_send![self.pause_button, setTitle:&*NSString::from_str(if self.tiling_paused { crate::i18n::tr("Reanudar Mosaico") } else { crate::i18n::tr("Pausar Mosaico") })];
            let _: () = msg_send![self.pause_button, setEnabled:crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj, "tile.enabled") != 0];
        }
    }
    fn toggle_mosaic_pause(&mut self) {
        if crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj, "tile.enabled") == 0 {
            self.show_notice(
                crate::i18n::tr("Mosaico está desactivado. Puedes activarlo en Ajustes → Mosaico."),
                crate::discovery::NoticeKind::Info,
            );
            return;
        }
        if self.transfer.is_some() || self.switching.is_some() {
            self.show_notice(
                crate::i18n::tr(
                    "Espera a que termine el traslado o cambio de escritorio antes de pausar.",
                ),
                crate::discovery::NoticeKind::Work,
            );
            return;
        }
        keyboard::invalidate();
        self.tiling_paused = !self.tiling_paused;
        self.layout_picker = None;
        if self.tiling_paused {
            self.tile_manager.pause_user();
        }
        self.configure_tiling();
        self.refresh_pause_button();
        self.refresh_tile_controls();
        self.show_notice(
            if self.tiling_paused {
                crate::i18n::tr("Mosaico en pausa. Conserva la distribución y deja de colocar ventanas. Reanúdalo en la barra lateral de Ajustes.")
            } else {
                crate::i18n::tr("Mosaico reanudado.")
            },
            crate::discovery::NoticeKind::Success,
        );
    }
    fn record_transfer(&mut self, message: &str, feedback: bool) {
        if self.transfer_history.len() == 16 {
            self.transfer_history.pop_front();
        }
        self.transfer_history.push_back(message.to_string());
        if feedback {
            self.transfer_feedback_at = Some(Instant::now());
            self.feedback(message);
        }
    }
    fn copy_diagnostic(&self) {
        unsafe {
            let process: Obj = msg_send![class!(NSProcessInfo), processInfo];
            let os: *mut NSString = msg_send![process, operatingSystemVersionString];
            let mut report = format!(
                "AMSpace {} · {}\nmacOS: {}\nAccessibility (app): {}\nNative Space transfer: {}\nPriority requested={} active={} unavailable={:?}\nSend queued={} delivered={} expired={} busy_retries={}; keyboard_fifo_overflow={}\nSpaces: {:?}\nVisible: {:?}\nScreens: {:?}\n",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::ARCH,
                os.as_ref().map(ToString::to_string).unwrap_or_default(),
                ax::trusted(),
                crate::window_move::space_moves_available(),
                crate::tile_manager::pref(
                    Retained::as_ptr(&self.defaults) as Obj,
                    "shortcuts.priority"
                ) != 0,
                self.shortcuts.priority_active(),
                self.shortcuts.unavailable,
                SEND_QUEUED.load(Ordering::Relaxed),
                SEND_DELIVERED.load(Ordering::Relaxed),
                SEND_EXPIRED.load(Ordering::Relaxed),
                SEND_RETRIED.load(Ordering::Relaxed),
                keyboard::overflows(),
                spaces::snapshot(),
                spaces::visible_desktops(),
                screen_configuration()
            );
            let smooth = crate::tile_manager::pref(
                Retained::as_ptr(&self.defaults) as Obj,
                crate::window_move::veil::KEY,
            ) == 1;
            report.push_str(&format!(
                "Smooth transfer requested={smooth} capture={}\n",
                crate::window_move::interactive_moves() && crate::window_move::veil::allowed()
            ));
            report.push_str(&format!(
                "Navigation enabled={} Mosaic enabled={} source={} mouse={} clock_armed={}\n",
                crate::tile_manager::pref(
                    Retained::as_ptr(&self.defaults) as Obj,
                    "shortcuts.enabled"
                ) != 0,
                crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj, "tile.enabled")
                    != 0,
                self.tile_coverage_label(),
                self.tile_mouse
                    .as_ref()
                    .map_or("off", |stream| stream.label()),
                self.tile_clock.armed()
            ));
            for binding in crate::shortcuts::bindings(Retained::as_ptr(&self.defaults) as Obj, true)
            {
                report.push_str(&format!(
                    "Binding {:?}: {} available={}\n",
                    binding.action,
                    crate::tile_hotkey::title(binding.key, binding.mods),
                    self.shortcuts.available(binding.action)
                ));
            }
            report.push_str("\nÚltimos traslados (sin teclas ajenas ni títulos):\n");
            for event in &self.transfer_history {
                report.push_str(event);
                report.push('\n');
            }
            report.push_str(&format!(
                "Último aviso de mosaico: {}\n",
                self.last_tiling_feedback
            ));
            let (owners, watches, pending) = self.tile_observers.counts();
            report.push_str(&format!(
                "AX owners={owners} watched_windows={watches} pending_owners={pending} fallback={} hover_timer={}\n",
                self.tile_fallback_at.is_some(), self.hover_timer.is_some()
            ));
            report.push_str(&self.tile_manager.diagnostic_report());
            let pasteboard: Obj = msg_send![class!(NSPasteboard), generalPasteboard];
            let _: isize = msg_send![pasteboard, clearContents];
            let ok: bool = msg_send![pasteboard,setString:&*NSString::from_str(&report),forType:&*NSString::from_str("public.utf8-plain-text")];
            self.feedback(if ok {crate::i18n::tr("Diagnóstico copiado. Incluye estado y geometría, sin títulos ni contenido de ventanas.")} else {crate::i18n::tr("No se pudo copiar el diagnóstico.")});
        }
    }
    fn refresh_login(&self) {
        unsafe {
            if self.login.is_null() {
                return;
            }
            let service: Obj = msg_send![class!(SMAppService), mainAppService];
            let status: isize = msg_send![service, status];
            let _: () =
                msg_send![self.login,setState:if status==1 || status==2 {1isize} else {0isize}];
            if status == 2 {
                self.feedback(crate::i18n::tr(
                    "Autoriza AMSpace en Ajustes del Sistema → Ítems de inicio.",
                ));
            }
        }
    }
    fn change(&mut self, sender: Obj) {
        unsafe {
            let tag: isize = msg_send![sender, tag];
            if (180..=184).contains(&tag) {
                self.smart_change(sender, tag);
                return;
            }
            if (170..=175).contains(&tag) {
                self.activity_change(sender, tag);
                return;
            }
            if tag == 120 {
                let selected: isize = msg_send![sender, indexOfSelectedItem];
                if selected >= 0
                    && crate::i18n::set_preference(
                        Retained::as_ptr(&self.defaults) as Obj,
                        selected as usize,
                    )
                {
                    self.feedback(crate::i18n::tr(
                        "Vuelve a abrir AMSpace para aplicar el idioma.",
                    ));
                }
                return;
            }
            if self.transfer.is_some()
                && ((40..=87).contains(&tag) || (95..=98).contains(&tag) || tag >= 2000)
            {
                // Native controls already reflect the click. Restore persisted
                // values when the in-flight transfer vetoes that edit.
                let defaults = Retained::as_ptr(&self.defaults) as Obj;
                let state = match tag {
                    40 => Some(crate::tile_manager::pref(defaults, "tile.enabled")),
                    43 => Some(1 - crate::tile_manager::pref(defaults, "tile.simple")),
                    50 => Some(crate::tile_manager::pref(defaults, "tile.grid.enabled")),
                    61 => Some(crate::tile_manager::pref(defaults, "tile.resize.preview")),
                    63 => Some(crate::tile_manager::pref_or(defaults, "tile.animate", 1)),
                    71 => Some(crate::tile_manager::pref(
                        defaults,
                        crate::tile_manager::BOUNCE_PREF,
                    )),
                    65 => Some(crate::tile_manager::pref_or(defaults, "tile.groups", 1)),
                    68 => Some(crate::tile_manager::pref_or(defaults, "tile.shake", 1)),
                    69 => Some(crate::tile_manager::pref(defaults, "tile.resize.live")),
                    70 => Some(crate::tile_manager::pref_or(
                        defaults,
                        crate::tile_manager::MAGNET_PREF,
                        1,
                    )),
                    _ => None,
                };
                if let Some(state) = state {
                    let _: () = msg_send![sender, setState:state];
                }
                if matches!(tag, 77 | 78) {
                    let layout = crate::tile_manager::default_layout(defaults, tag == 78);
                    let selection = crate::tiling::Layout::ALL
                        .iter()
                        .position(|candidate| *candidate == layout)
                        .unwrap_or(0);
                    let _: () = msg_send![sender, selectItemAtIndex:selection as isize];
                } else if tag == 66 {
                    text(
                        sender,
                        &crate::tile_manager::max_group_tabs(defaults).to_string(),
                    );
                }
                self.refresh_tile_controls();
                self.feedback(crate::i18n::tr(
                    "Espera a que termine el traslado antes de cambiar Mosaico.",
                ));
                return;
            }
            self.feedback("");
            if self.tiling_paused && matches!(tag, 41 | 80..=87 | 95 | 97) {
                self.show_notice(crate::i18n::tr("Mosaico está en pausa. Pulsa Reanudar Mosaico antes de cambiar la distribución."), crate::discovery::NoticeKind::Info);
                self.refresh_tile_controls();
                return;
            }
            match tag {
                1 => {
                    let state: isize = msg_send![sender, state];
                    self.border_enabled = state == 1;
                }
                2 => {
                    let state: isize = msg_send![sender, state];
                    self.hover_enabled = state == 1;
                    self.configure_hover();
                    let _: () = msg_send![self.raise_switch, setEnabled:self.hover_enabled];
                }
                4 => {
                    let n: f64 = msg_send![sender, doubleValue];
                    self.width = model::thickness((n * 2.).round() / 2.);
                    self.update_border_sample();
                    text(self.width_label, &format!("{:.1} pt", self.width));
                }
                5 => {
                    let service: Obj = msg_send![class!(SMAppService), mainAppService];
                    let state: isize = msg_send![sender, state];
                    let mut error: Obj = ptr::null_mut();
                    let ok: bool = if state == 1 {
                        msg_send![service,registerAndReturnError:&mut error]
                    } else {
                        msg_send![service,unregisterAndReturnError:&mut error]
                    };
                    if !ok {
                        self.feedback(crate::i18n::tr(
                            "No se pudo cambiar. Instala AMSpace.app en Aplicaciones.",
                        ));
                    }
                    self.refresh_login();
                }
                6 => {
                    ax::request_permission();
                    self.watch_permission();
                    open_url(
                        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                    );
                }
                7 => {
                    self.transfer = None;
                    let app: Obj = msg_send![class!(NSApplication), sharedApplication];
                    let _: () = msg_send![app,terminate:sender];
                }
                11 => {
                    let state: isize = msg_send![sender, state];
                    self.raise_enabled = state == 1;
                }
                12 => {
                    let selected: isize = msg_send![sender, indexOfSelectedItem];
                    let _: () = msg_send![&self.defaults, setInteger:space_style::normalize_mode(selected), forKey:&*NSString::from_str("spaceStyle")];
                    for control in &self.space_controls {
                        let _: () = msg_send![*control, setEnabled:selected == 2];
                    }
                    self.refresh_spaces();
                }
                77 | 78 => {
                    let defaults = Retained::as_ptr(&self.defaults) as Obj;
                    let selected: isize = msg_send![sender, indexOfSelectedItem];
                    let layout = crate::tiling::Layout::from_selection(selected);
                    crate::tile_manager::save(
                        defaults,
                        crate::tile_manager::default_layout_key(tag == 78),
                        layout.index(),
                    );
                    // Discard any gesture/old destination before the existing
                    // reconciliation applies defaults to inheriting workspaces.
                    self.tile_manager.cancel_drag();
                    self.tile_manager.invalidate();
                    self.refresh_tile_controls();
                }
                80..=87 => {
                    let defaults = Retained::as_ptr(&self.defaults) as Obj;
                    let layout = crate::tiling::Layout::from_selection(tag - 80);
                    if !self.tile_manager.reset_template(defaults, layout) {
                        self.feedback(if crate::desktop_mode::active() {
                            crate::i18n::tr("Mostrar escritorio: el mosaico está en pausa.")
                        } else {
                            crate::i18n::tr("La plantilla no admite estas ventanas o el escritorio ha cambiado.")
                        });
                    }
                    self.refresh_tile_controls();
                }
                40 | 41 | 43..=45 => {
                    let defaults = Retained::as_ptr(&self.defaults) as Obj;
                    let selected: isize = if tag == 40 || tag == 41 || tag == 43 {
                        msg_send![sender, state]
                    } else {
                        msg_send![sender, indexOfSelectedItem]
                    };
                    match tag {
                        40 => {
                            crate::tile_manager::save(defaults, "tile.enabled", selected);
                            if selected == 0 {
                                self.tile_manager.restore();
                            }
                            self.tiling_paused = false;
                            self.configure_tiling();
                            self.refresh_pause_button();
                            if selected != 0 {
                                if !ax::trusted() {
                                    self.watch_permission();
                                }
                                self.show_tip(2, crate::i18n::tr("Agrupa soltando una ventana en la parte superior de otra. Arrastra una pestaña para separarla; clic derecho para ver sus acciones."));
                            }
                        }
                        41 => {
                            if let Some(id) = self.tile_space {
                                crate::tile_manager::save(
                                    defaults,
                                    &format!("tile.off.{id}"),
                                    1 - selected,
                                );
                                if selected == 0 {
                                    self.tile_manager.restore_space(id);
                                }
                            }
                        }
                        43 => crate::tile_manager::save(defaults, "tile.simple", 1 - selected),
                        44 | 45 => {
                            crate::tile_manager::save(
                                defaults,
                                if tag == 44 { "tile.mods" } else { "tile.key" },
                                selected,
                            );
                            self.configure_tiling();
                        }
                        _ => {}
                    }
                    self.tile_manager.invalidate();
                    self.refresh_tile_controls();
                }
                71 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        crate::tile_manager::BOUNCE_PREF,
                        state,
                    );
                    self.tile_manager.set_resize_bounce(state == 1);
                    self.update_tile_timer();
                }
                63 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        "tile.animate",
                        state,
                    );
                    let _: () = msg_send![self.bounce_switch,setEnabled:state!=0];
                    // The next tick re-reads the flag and picks its own cadence.
                    self.tile_manager.invalidate();
                    self.update_tile_timer();
                }
                123 => {
                    let state: isize = msg_send![sender, state];
                    self.edit_shortcuts(&[("tile.undo.enabled", state)]);
                    let _: () = msg_send![sender,setState:crate::tile_manager::pref(Retained::as_ptr(&self.defaults) as Obj,"tile.undo.enabled").clamp(0,1)];
                }
                124 => self.undo_organization(),
                125 | 126 => {
                    let enable = if tag == 125 {
                        let state: isize = msg_send![sender, state];
                        crate::tile_manager::save(
                            Retained::as_ptr(&self.defaults) as Obj,
                            crate::window_move::veil::KEY,
                            state,
                        );
                        state == 1
                    } else {
                        true
                    };
                    self.show_capture_status();
                    if enable {
                        if !crate::window_move::veil::request() {
                            open_url(
                                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
                            );
                        } else {
                            self.feedback(crate::i18n::tr("Grabación de pantalla autorizada."));
                        }
                    }
                }
                122 => self.diagnose_window(),
                65 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        "tile.groups",
                        state,
                    );
                    // Only future drops consult the flag; live trees keep their strips.
                    self.tile_manager.invalidate();
                }
                66 => {
                    let input: *mut NSString = msg_send![sender, stringValue];
                    let value = input
                        .as_ref()
                        .and_then(|text| text.to_string().trim().parse::<isize>().ok())
                        .filter(|value| (2..=20).contains(value));
                    if let Some(value) = value {
                        self.feedback("");
                        crate::tile_manager::save(
                            Retained::as_ptr(&self.defaults) as Obj,
                            "tile.groups.max",
                            value,
                        );
                        // Only admission changes; existing groups keep their members.
                        self.tile_manager.set_max_group_tabs(value as usize);
                        self.tile_manager.invalidate();
                    } else {
                        self.feedback(crate::i18n::tr(
                            "El máximo de pestañas admite valores enteros entre 2 y 20.",
                        ));
                    }
                }
                67 => {
                    let selected: isize = msg_send![sender, indexOfSelectedItem];
                    if matches!(selected, 0 | 1) {
                        crate::tile_manager::save(
                            Retained::as_ptr(&self.defaults) as Obj,
                            "tile.groups.centered",
                            selected,
                        );
                        self.tile_manager.invalidate();
                    }
                    return;
                }
                68 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        "tile.shake",
                        state,
                    );
                    self.tile_manager.invalidate();
                    self.update_tile_timer();
                }
                64 => {
                    let state: isize = msg_send![sender, state];
                    self.flash_enabled = state == 1;
                    if !self.flash_enabled {
                        self.hide_flash();
                    }
                }
                95..=98 => self.custom_action(tag),
                99 => self.copy_diagnostic(),
                90..=93 => {
                    let state: isize = msg_send![sender, state];
                    let key = match tag {
                        90 => "shortcuts.enabled",
                        91 => "shortcuts.priority",
                        93 => "shortcuts.stay",
                        _ => "shortcuts.enabled",
                    };
                    crate::tile_manager::save(Retained::as_ptr(&self.defaults) as Obj, key, state);
                    self.configure_shortcuts();
                }
                300..=399 => {
                    if let Some((_, key, _, _)) = self.shortcut_fields.get((tag - 300) as usize) {
                        let key = key.clone();
                        let selected: isize = msg_send![sender, indexOfSelectedItem];
                        self.edit_shortcuts(&[(&key, selected)]);
                    }
                }
                94 => {
                    let state: isize = msg_send![sender, state];
                    self.edit_shortcuts(&[("tile.tabs.enabled", state)]);
                }
                110 => {
                    self.toggle_mosaic_pause();
                    return;
                }
                111 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        "help.tips",
                        state,
                    );
                    return;
                }
                112 => {
                    if let Some(guide) = &self.guide {
                        guide.hide();
                    }
                    return;
                }
                113 => {
                    self.show_guide();
                    return;
                }
                116 => {
                    self.show_feedback();
                    return;
                }
                117 | 118 => {
                    if let Some(panel) = &self.feedback_panel {
                        if tag == 117 {
                            panel.prepare_email();
                        } else {
                            panel.copy_address();
                        }
                    }
                    return;
                }
                114 => {
                    open_url("x-apple.systempreferences:com.apple.preference.security");
                    return;
                }
                115 => {
                    self.refresh_permission();
                    return;
                }
                54 => self.show_picker_settings(),
                62 => {
                    let state: isize = msg_send![sender, state];
                    let _: () = msg_send![&self.defaults, setBool:state == 0, forKey:&*NSString::from_str("desktopPreview.disabled")];
                    self.desktop_preview.hide();
                    self.status_detail.clear();
                    self.refresh_spaces();
                }
                61 | 69 => {
                    let selected: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        if tag == 69 {
                            "tile.resize.live"
                        } else {
                            "tile.resize.preview"
                        },
                        selected,
                    );
                }
                70 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        crate::tile_manager::MAGNET_PREF,
                        state,
                    );
                    self.tile_manager.set_magnet_enabled(state != 0);
                }
                55 | 56 => {
                    let selected: isize = msg_send![sender, indexOfSelectedItem];
                    self.edit_shortcuts(&[(
                        if tag == 55 {
                            "tile.picker.mods"
                        } else {
                            "tile.picker.key"
                        },
                        selected,
                    )]);
                }
                58 => self.find_picker_shortcuts(),
                59 => {}
                60 => {
                    let index: isize = msg_send![self.picker_suggestions, indexOfSelectedItem];
                    if let Some(&(key, mods)) = self.suggested_shortcuts.get(index.max(0) as usize)
                    {
                        self.edit_shortcuts(&[
                            ("tile.picker.key", key as isize),
                            ("tile.picker.mods", mods as isize),
                        ]);
                    }
                }
                57 => self.toggle_picker(),
                49 => self.show_tile_grid(),
                130..=139 => self.scene_action(tag),
                50 => {
                    let state: isize = msg_send![sender, state];
                    crate::tile_manager::save(
                        Retained::as_ptr(&self.defaults) as Obj,
                        "tile.grid.enabled",
                        state,
                    );
                    self.tile_manager.invalidate();
                }
                51 => {
                    let columns: isize = msg_send![self.tile_grid_fields[0], integerValue];
                    let rows: isize = msg_send![self.tile_grid_fields[1], integerValue];
                    if !(2..=240).contains(&columns) || !(2..=60).contains(&rows) {
                        text(
                            self.tile_grid_status,
                            crate::i18n::tr(
                                "Introduce columnas entre 2 y 240 y filas entre 2 y 60.",
                            ),
                        );
                    } else {
                        for (key, value) in
                            [("tile.grid.columns", columns), ("tile.grid.rows", rows)]
                        {
                            crate::tile_manager::save(
                                Retained::as_ptr(&self.defaults) as Obj,
                                key,
                                value,
                            );
                        }
                        self.tile_manager.invalidate();
                        text(
                            self.tile_grid_status,
                            crate::i18n::tr(
                                "Rejilla actualizada. Activa la casilla para aplicarla.",
                            ),
                        );
                    }
                }
                52 => {
                    let ok = self
                        .tile_manager
                        .save_distribution(Retained::as_ptr(&self.defaults) as Obj);
                    text(
                        self.tile_grid_status,
                        if ok {
                            crate::i18n::tr("Distribución guardada para este escritorio.")
                        } else {
                            crate::i18n::tr(
                                "Activa tiling y abre ventanas en este escritorio primero.",
                            )
                        },
                    );
                }
                53 => {
                    let ok = self
                        .tile_manager
                        .restore_distribution(Retained::as_ptr(&self.defaults) as Obj);
                    self.refresh_tile_controls();
                    let defaults = Retained::as_ptr(&self.defaults) as Obj;
                    let _: () = msg_send![self.tile_grid_toggle,setState:crate::tile_manager::pref(defaults,"tile.grid.enabled")];
                    for (field, key, fallback, max) in [
                        (self.tile_grid_fields[0], "tile.grid.columns", 120, 240),
                        (self.tile_grid_fields[1], "tile.grid.rows", 6, 60),
                    ] {
                        text(
                            field,
                            &crate::tile_manager::grid_count(defaults, key, fallback, max)
                                .to_string(),
                        );
                    }
                    text(
                        self.tile_grid_status,
                        if ok {
                            crate::i18n::tr("Distribución restaurada.")
                        } else {
                            crate::i18n::tr(
                                "No hay una distribución compatible con estas ventanas y pantalla.",
                            )
                        },
                    );
                }
                46 => self.show_tile_rules(),
                47 => self.add_tile_rule(),
                48 => {
                    if let Some(w) = &self.tile_rules_window {
                        let _: () = msg_send![&**w,orderOut:ptr::null::<AnyObject>()];
                    }
                }
                2000.. => {
                    if let Some(id) = self.tile_rule_ids.get((tag - 2000) as usize) {
                        crate::tile_rules::set(Retained::as_ptr(&self.defaults) as Obj, id, None);
                        self.rebuild_tile_rules();
                    }
                }
                1000..=1999 => {
                    if let Some(desktop) = self.space_rows.get((tag - 1000) as usize) {
                        let id = desktop.id;
                        let selected: isize = msg_send![sender, indexOfSelectedItem];
                        let _: () = msg_send![&self.defaults, setInteger:space_style::normalize_icon(selected) as isize, forKey:&*NSString::from_str(&format!("spaceIcon.{id}"))];
                        self.refresh_spaces();
                    }
                }
                8 => self.check_updates(),
                9 => {
                    let enabled: isize = msg_send![sender, state];
                    if let Some(updater) = &self.updater {
                        updater.set_automatic_checks(enabled == 1);
                    }
                }
                10 => self.show_about(),
                30 => open_url("https://www.instagram.com/amartinro/"),
                31 => open_url("https://x.com/amartinro"),
                32 => open_url("https://github.com/amartinrojarvis/amspace/releases"),
                _ => {}
            }
            self.refresh_shortcut_fields();
            self.save();
            self.update_window();
            self.refresh_permission();
            if (tag == 1 || tag == 2) && !ax::trusted() {
                self.feedback(crate::i18n::tr(
                    "Concede el permiso y vuelve a esta ventana para activarlo.",
                ));
            }
        }
    }
}
unsafe fn open_url(url: &str) {
    unsafe {
        let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let url: Obj = msg_send![class!(NSURL),URLWithString:&*NSString::from_str(url)];
        let _: bool = msg_send![ws,openURL:url];
    }
}
// Native notifications retain their flags outside APP while AX reenters.
pub fn window_server_event(
    focus_changed: bool,
    lifecycle: bool,
    accessibility: bool,
    tiles: &ws::TileEvents,
    border_event: bool,
) -> bool {
    try_with_app(|a| {
        if accessibility && a.activity.enabled {
            a.activity_arrivals();
        }
        if a.tile_active {
            crate::interaction_trace::mark(crate::interaction_trace::Stage::Delivered);
            let mut changed = false;
            if tiles.overflowed() {
                changed = a.tile_manager.native_change(None, None, true);
            } else {
                for (pid, id, lifecycle) in tiles.changes() {
                    if (lifecycle || id.is_none())
                        && let Some(owner) = pid
                    {
                        a.tile_observers.window_change(owner);
                        a.schedule_tile_observer();
                    }
                    if !lifecycle
                        && !a.scene_owns_geometry()
                        && let Some(id) = id
                    {
                        motion_delivery::geometry_arrived(a, pid, id);
                    }
                    changed |= a.tile_manager.native_change(pid, id, lifecycle);
                }
                a.tile_manager.native_titles(tiles.titles());
            }
            if changed {
                a.kick_tiling();
            }
            if changed || lifecycle || accessibility {
                a.wake_scene();
            }
        }
        if !border_event {
            return;
        }
        if accessibility {
            if focus_changed
                && a.focus_target
                    .is_some_and(|(_, _, since)| since.elapsed() > Duration::from_millis(250))
            {
                a.focus_target = None;
            }
            if !a.sleeping && (a.border_enabled || a.hover_enabled) {
                a.update_window();
            }
        } else if !a.sleeping && a.border_enabled {
            if focus_changed {
                a.update_window();
            } else {
                a.update_border_geometry();
            }
        }
        if lifecycle && !a.sleeping && a.border_enabled {
            a.settle_focus();
        }
    })
}
extern "C-unwind" fn settle(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        a.settle_queued = false;
        a.update_window();
    });
}
fn desktop_button_class() -> &'static AnyClass {
    if let Some(class) = AnyClass::get(c"AMSpaceDesktopButton") {
        return class;
    }
    unsafe {
        let mut builder = ClassBuilder::new(c"AMSpaceDesktopButton", class!(NSButton)).unwrap();
        // Let the real NSStatusBarButton own mouse tracking across Spaces.
        // Children keep their individual AXPress actions, but only draw for
        // physical input: nested NSButton cells can retain tracking state.
        builder.add_method(
            sel!(hitTest:),
            desktop_hit_test as extern "C-unwind" fn(Obj, Sel, NSPoint) -> Obj,
        );
        // NSButtonCell's modern appearance invalidates itself while rendering
        // a status-item snapshot, scheduling another snapshot indefinitely.
        // Keep the native button's AX actions, but draw the attributed title
        // directly: these segments have no bezel, hover or pressed state.
        builder.add_method(
            sel!(drawRect:),
            desktop_draw as extern "C-unwind" fn(Obj, Sel, NSRect),
        );
        builder.register()
    }
}
extern "C-unwind" fn transfer_tick(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, App::step_transfer);
}
extern "C-unwind" fn settings_refresh(_: Obj, _: Sel, _: Obj) {
    with_app(|a| unsafe {
        if !a.settings_visible() || a.sleeping {
            if let Some(timer) = a.settings_timer.take() {
                let _: () = msg_send![&timer, invalidate];
            }
            return;
        }
        let page: Obj = msg_send![a.tabs, selectedTabViewItem];
        let index: isize = msg_send![a.tabs, indexOfTabViewItem:page];
        a.refresh_permission();
        a.show_capture_status();
        match SETTINGS_SECTIONS
            .get(index as usize)
            .map(|section| section.0)
        {
            Some(SettingsPage::MenuBar) => a.refresh_spaces(),
            Some(SettingsPage::Shortcuts) => a.refresh_shortcut_status(),
            _ => {}
        }
    });
}
extern "C-unwind" fn preview_enter(_: Obj, _: Sel, event: Obj) {
    with_app(|a| unsafe {
        a.desktop_preview.hide();
        let target = Retained::as_ptr(&a.target) as Obj;
        let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget:target, selector:sel!(showDesktopPreview:), object:ptr::null::<AnyObject>()];
        if a.sleeping
            || a.switching.is_some()
            || value(
                Retained::as_ptr(&a.defaults) as Obj,
                "desktopPreview.disabled",
            )
        {
            return;
        }
        let area: Obj = msg_send![event, trackingArea];
        let info: Obj = msg_send![area, userInfo];
        let id: u64 = msg_send![info, unsignedLongLongValue];
        let Some(index) = a.status_ids.iter().position(|s| *s == id) else {
            return;
        };
        let Some(button) = a.status_buttons.get(index) else {
            return;
        };
        let bounds: NSRect = msg_send![button, bounds];
        let local: NSRect = msg_send![button, convertRect:bounds, toView:ptr::null::<AnyObject>()];
        let window: Obj = msg_send![button, window];
        let anchor: NSRect = msg_send![window, convertRectToScreen:local];
        a.desktop_preview.pending = Some((id, anchor));
        let _: () = msg_send![target, performSelector:sel!(showDesktopPreview:), withObject:ptr::null::<AnyObject>(), afterDelay:0.3f64];
    });
}
extern "C-unwind" fn preview_exit(_: Obj, _: Sel, event: Obj) {
    with_app(|a| unsafe {
        let area: Obj = msg_send![event, trackingArea];
        let info: Obj = msg_send![area, userInfo];
        let id: u64 = msg_send![info, unsignedLongLongValue];
        if a.desktop_preview.pending.is_some_and(|p| p.0 == id) {
            a.desktop_preview.hide();
        }
    });
}
extern "C-unwind" fn preview_show(_: Obj, _: Sel, _: Obj) {
    with_app(|a| {
        if a.sleeping
            || a.switching.is_some()
            || crate::desktop_mode::active()
            || App::overlays_blocked()
        {
            a.desktop_preview.hide();
        } else {
            let disabled =
                unsafe { value(Retained::as_ptr(&a.defaults) as Obj, "activity.previewOff") };
            let marks = a
                .desktop_preview
                .pending
                .and_then(|(id, _)| a.activity.marks.get(&id));
            a.desktop_preview.show(if disabled {
                &[]
            } else {
                marks.map(Vec::as_slice).unwrap_or_default()
            });
        }
    });
}
extern "C-unwind" fn desktop_hit_test(_: Obj, _: Sel, _: NSPoint) -> Obj {
    ptr::null_mut()
}
extern "C-unwind" fn desktop_draw(button: Obj, _: Sel, _: NSRect) {
    unsafe {
        let title: Obj = msg_send![button, attributedTitle];
        let size: NSSize = msg_send![title, size];
        let bounds: NSRect = msg_send![button, bounds];
        let origin = NSPoint::new(
            bounds.origin.x + (bounds.size.width - size.width) / 2.,
            bounds.origin.y + (bounds.size.height - size.height) / 2.,
        );
        let _: () = msg_send![title, drawAtPoint:origin];
        let marker: Obj = msg_send![button, alternateTitle];
        let dot: usize = msg_send![marker, length];
        if dot != 0 {
            let size = if dot == 2 { 6. } else { 4. };
            let path: Obj = msg_send![class!(NSBezierPath),bezierPathWithOvalInRect:rect(bounds.size.width-3.5-size*0.5,3.5-size*0.5,size,size)];
            let c: Obj = msg_send![class!(NSColor), systemOrangeColor];
            let _: () = msg_send![c, setFill];
            let _: () = msg_send![path, fill];
        }
    }
}
extern "C-unwind" fn status_click(target: Obj, _: Sel, sender: Obj) {
    with_app(|a| a.desktop_preview.hide());
    unsafe {
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let event: Obj = msg_send![app, currentEvent];
        let kind: usize = msg_send![event, type];
        let flags: usize = msg_send![event, modifierFlags];
        if kind == 4 || (kind == 2 && flags & (1 << 18) != 0) {
            let point: NSPoint = msg_send![class!(NSEvent), mouseLocation];
            let anchor: Retained<AnyObject> = msg_send![class!(NSValue), valueWithPoint:point];
            defer_status_menu(
                target,
                sel!(showStatusMenu:),
                Retained::as_ptr(&anchor) as Obj,
                0.,
            );
            return;
        }
        if kind != 2 {
            // Keyboard/VoiceOver activation has no reliable pointer position.
            desktop_menu(target, sel!(desktopMenu:), sender);
            return;
        }
        if flags & ((1 << 17) | (1 << 19) | (1 << 20)) == (1 << 19)
            && crate::desktop_icons::supported()
        {
            toggle_desktop_icons(target, sel!(toggleDesktopIcons:), sender);
            return;
        }
        // The menu-bar host may forward a click at the item's centre.
        // Use the actual pointer location to identify its desktop segment.
        let cursor: NSPoint = msg_send![class!(NSEvent), mouseLocation];
        let window: Obj = msg_send![sender, window];
        let location: NSPoint = msg_send![window, convertPointFromScreen:cursor];
        let point: NSPoint =
            msg_send![sender, convertPoint:location, fromView:ptr::null::<AnyObject>()];
        let views: Obj = msg_send![sender, subviews];
        let count: usize = msg_send![views, count];
        if std::env::var_os("AMSPACE_TRACE_SPACES").is_some() {
            eprintln!("spaces: status pointer x={} views={count}", point.x);
        }
        for index in 0..count {
            let view: Obj = msg_send![views, objectAtIndex:index];
            let desktop: bool = msg_send![view, isKindOfClass:desktop_button_class()];
            if !desktop {
                continue;
            }
            let frame: NSRect = msg_send![view, frame];
            if point.x < frame.origin.x || point.x >= frame.origin.x + frame.size.width {
                continue;
            }
            let id: isize = msg_send![view, tag];
            if std::env::var_os("AMSPACE_TRACE_SPACES").is_some() {
                eprintln!(
                    "spaces: status mouse-up x={} cursor={},{} id={id}",
                    point.x, cursor.x, cursor.y
                );
            }
            if id > 0 {
                schedule_selection(target, id);
            } else {
                desktop_menu(target, sel!(desktopMenu:), sender);
            }
            return;
        }
    }
}
fn schedule_selection(target: Obj, id: isize) {
    unsafe {
        let value: Obj = msg_send![class!(NSNumber), numberWithInteger:id];
        let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval:0.01f64, target:target, selector:sel!(selectDesktopRequest:), userInfo:value, repeats:false];
        let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
        add_common_timer(run, &timer);
    }
}
extern "C-unwind" fn select_desktop_request(target: Obj, _: Sel, timer: Obj) {
    let id: isize = unsafe {
        let value: Obj = msg_send![timer, userInfo];
        msg_send![value, integerValue]
    };
    let delivered = try_with_app(|app| app.select_desktop(id as u64));
    if !delivered {
        schedule_selection(target, id);
    }
}
extern "C-unwind" fn select_desktop(target: Obj, _: Sel, sender: Obj) {
    let id: isize = unsafe { msg_send![sender, tag] };
    unsafe {
        // AXPress on a submenu item can leave AppKit tracking the parent menu.
        // End tracking before the deferred desktop switch is sent.
        let is_menu_item: bool = msg_send![sender, isKindOfClass:class!(NSMenuItem)];
        if is_menu_item {
            let mut menu: Obj = msg_send![sender, menu];
            while !menu.is_null() {
                let _: () = msg_send![menu, cancelTracking];
                menu = msg_send![menu, supermenu];
            }
        }
    }
    if id > 0 {
        schedule_selection(target, id);
    }
}
fn schedule_switch_timer(target: Obj) {
    unsafe {
        let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval:0.05f64, target:target, selector:sel!(switchStep:), userInfo:ptr::null::<AnyObject>(), repeats:false];
        let run: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
        add_common_timer(run, &timer);
    }
}
extern "C-unwind" fn switch_step(target: Obj, _: Sel, _: Obj) {
    let delivered = try_with_app(App::step_switch);
    if !delivered {
        schedule_switch_timer(target);
    }
}
extern "C-unwind" fn desktop_menu(target: Obj, _: Sel, _: Obj) {
    defer_status_menu(target, sel!(showDesktopMenu:), ptr::null_mut(), 0.);
}
fn defer_status_menu(target: Obj, selector: Sel, anchor: Obj, delay: f64) {
    unsafe {
        let _: () =
            msg_send![target, performSelector:selector, withObject:anchor, afterDelay:delay];
    }
}
extern "C-unwind" fn show_desktop_menu(target: Obj, selector: Sel, _: Obj) {
    show_status_popup(target, selector, ptr::null_mut(), true);
}
extern "C-unwind" fn show_status_menu(target: Obj, selector: Sel, anchor: Obj) {
    show_status_popup(target, selector, anchor, false);
}
fn show_status_popup(target: Obj, selector: Sel, anchor: Obj, include_desktops: bool) {
    let mut popup = None;
    if !try_with_app(|app| {
        let button: Retained<AnyObject> = unsafe { msg_send![&app.status, button] };
        let menu = app.status_menu(include_desktops);
        let stack = stack_popup::attach(app, &menu);
        popup = Some((menu, button, stack));
    }) {
        defer_status_menu(target, selector, anchor, 0.01);
        return;
    }
    if let Some((menu, button, stack)) = popup {
        // The menu-bar host can report a logical button frame unrelated to
        // the clicked display. Use screen coordinates for pointer input so the
        // menu bar cannot intercept a click on the first command.
        // AppKit runs a nested tracking loop; do not hold an APP borrow.
        unsafe {
            let _: () = msg_send![&button, highlight:true];
            let item = ptr::null::<AnyObject>();
            if anchor.is_null() {
                let _: bool = msg_send![&menu, popUpMenuPositioningItem:item, atLocation:NSPoint::ZERO, inView:&*button];
            } else {
                let pointer: NSPoint = msg_send![anchor, pointValue];
                let bar: Obj = msg_send![class!(NSStatusBar), systemStatusBar];
                let thickness: f64 = msg_send![bar, thickness];
                let point = status_menu_anchor(pointer, thickness);
                let _: bool = msg_send![&menu, popUpMenuPositioningItem:item, atLocation:point, inView:ptr::null::<AnyObject>()];
            }
            let _: () = msg_send![&button, highlight:false];
        }
        if let Some(stack) = stack {
            stack.finish();
        }
    }
}
fn status_menu_anchor(pointer: NSPoint, thickness: f64) -> NSPoint {
    unsafe {
        let screens: Obj = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![screens, count];
        for index in 0..count {
            let screen: Obj = msg_send![screens, objectAtIndex:index];
            let frame: NSRect = msg_send![screen, frame];
            let top = frame.origin.y + frame.size.height;
            if (frame.origin.x..frame.origin.x + frame.size.width).contains(&pointer.x)
                && (frame.origin.y..top).contains(&pointer.y)
            {
                let visible: NSRect = msg_send![screen, visibleFrame];
                let ceiling = (top - thickness).min(visible.origin.y + visible.size.height);
                return NSPoint::new(pointer.x, pointer.y.min(ceiling));
            }
        }
        pointer
    }
}
extern "C-unwind" fn settings(_: Obj, _: Sel, _: Obj) {
    with_app(|a| a.show_settings());
}
extern "C-unwind" fn toggle_desktop_icons(_: Obj, _: Sel, _: Obj) {
    change_desktop_items(crate::desktop_icons::Item::Icons, None);
}
extern "C-unwind" fn set_desktop_icons(_: Obj, _: Sel, item: Obj) {
    let tag: isize = unsafe { msg_send![item, tag] };
    change_desktop_items(crate::desktop_icons::Item::Icons, Some(tag == 1));
}
extern "C-unwind" fn set_desktop_widgets(_: Obj, _: Sel, item: Obj) {
    let tag: isize = unsafe { msg_send![item, tag] };
    change_desktop_items(crate::desktop_icons::Item::Widgets, Some(tag == 1));
}
extern "C-unwind" fn set_desktop_privacy(_: Obj, _: Sel, item: Obj) {
    let tag: isize = unsafe { msg_send![item, tag] };
    with_app(|app| {
        use crate::{discovery::NoticeKind, i18n::tr};

        let defaults = Retained::as_ptr(&app.defaults) as Obj;
        crate::tile_manager::save(defaults, "desktop.privacy", tag);
        app.refresh_desktop_privacy();
        if tag != 0 {
            app.show_notice(
                tr("Fondo privado activado. Comprueba la vista previa de tu grabador antes de compartir."),
                NoticeKind::Info,
            );
        }
    });
}
fn desktop_items_temporarily_revealed() -> bool {
    crate::window_server::presentation_mode() == Some(crate::desktop_mode::Mode::Desktop)
}

fn change_desktop_items(item: crate::desktop_icons::Item, requested: Option<bool>) {
    use crate::{
        desktop_icons::{Error, Item},
        discovery::NoticeKind,
        i18n::tr,
    };

    let (message, kind) = match (item, crate::desktop_icons::change(item, requested)) {
        (_, Ok(_)) if desktop_items_temporarily_revealed() => (
            "Preferencia guardada. «Mostrar escritorio» revela los elementos temporalmente.",
            NoticeKind::Info,
        ),
        (Item::Icons, Ok(true)) => (
            "Ajuste guardado: ocultar iconos de Finder. Los widgets tienen su propio control.",
            NoticeKind::Info,
        ),
        (Item::Icons, Ok(false)) => (
            "Ajuste guardado: mostrar iconos de Finder.",
            NoticeKind::Info,
        ),
        (Item::Widgets, Ok(true)) => (
            "Ajuste guardado: ocultar widgets del escritorio.",
            NoticeKind::Info,
        ),
        (Item::Widgets, Ok(false)) => (
            "Ajuste guardado: mostrar widgets del escritorio.",
            NoticeKind::Info,
        ),
        (_, Err(Error::Managed)) => (
            "La organización gestiona este ajuste del escritorio.",
            NoticeKind::Error,
        ),
        (_, Err(Error::Unavailable)) => (
            "No se pudo cambiar este ajuste del escritorio.",
            NoticeKind::Error,
        ),
    };
    with_app(|app| app.show_notice(tr(message), kind));
}
extern "C-unwind" fn desktop_menu_update(target: Obj, _: Sel, menu: Obj) {
    unsafe {
        let _: () = msg_send![menu, removeAllItems];
        let snapshot = spaces::snapshot();
        for (index, id) in snapshot.desktops.iter().enumerate() {
            let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
            let item: Retained<AnyObject> = msg_send![item, initWithTitle:&*NSString::from_str(&crate::tr_format!("Escritorio {}", "Desktop {}", index + 1)), action:sel!(selectDesktop:), keyEquivalent:&*NSString::from_str("")];
            let _: () = msg_send![&item, setTarget:target];
            let _: () = msg_send![&item, setTag:*id as isize];
            let _: () =
                msg_send![&item, setState:if snapshot.active == Some(index) {1isize} else {0isize}];
            let _: () = msg_send![menu, addItem:&*item];
        }
    }
}
extern "C-unwind" fn about(_: Obj, _: Sel, _: Obj) {
    with_app(|a| a.show_about());
}
extern "C-unwind" fn check_updates(_: Obj, _: Sel, _: Obj) {
    with_app(|a| a.check_updates());
}
extern "C-unwind" fn show_feedback(_: Obj, _: Sel, _: Obj) {
    with_app(|a| a.show_feedback());
}
extern "C-unwind" fn change(_: Obj, _: Sel, sender: Obj) {
    with_app(|a| {
        a.change(sender);
        a.update_tile_timer();
    });
}
extern "C-unwind" fn focus_pending(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, App::finish_focus);
}
pub fn layout_picker_hover(panel: Obj, index: usize) {
    with_app(|a| {
        if let Some(picker) = &mut a.layout_picker {
            picker.hover(panel, index);
        }
    });
}
extern "C-unwind" fn layout_choice(_: Obj, _: Sel, sender: Obj) {
    keyboard::choice(sender);
}
pub fn desktop_presentation_changed(mode: crate::desktop_mode::Mode) -> bool {
    keyboard::invalidate();
    try_with_app(|a| {
        a.pending_focus = None;
        a.focus_target = None;
        a.layout_picker = None;
        a.hover_probe.reset();
        a.tile_manager.set_presentation(mode);
        a.update_presentation_timer();
        if mode == crate::desktop_mode::Mode::Authentication {
            a.clear_panel_overlays();
            // Drop both the priority tap and Carbon reservations, invalidating
            // any pre-prompt shortcut deliveries. Recreate on normal resume.
            a.configure_shortcuts();
        }
        if mode != crate::desktop_mode::Mode::Normal {
            a.suspend_tile_sources();
            a.hover_wake = None;
            unsafe {
                if let Some(timer) = a.hover_timer.take() {
                    let _: () = msg_send![&timer, invalidate];
                }
            }
            ws::stop();
            a.hide_border();
        } else {
            a.hover_resume = Instant::now() + Duration::from_millis(600);
            a.configure_hover();
            a.configure_tiling();
            a.settle_focus();
            schedule_app_callback(
                Retained::as_ptr(&a.target) as Obj,
                sel!(resumeDesktop:),
                0.65,
            );
        }
    })
}
fn workspace_owner(notification: Obj) -> Option<i32> {
    if notification.is_null() {
        return None;
    }
    unsafe {
        unsafe extern "C" {
            static NSWorkspaceApplicationKey: *const NSString;
        }
        let info: Obj = msg_send![notification, userInfo];
        let process: Obj = msg_send![info, objectForKey:NSWorkspaceApplicationKey];
        (!process.is_null())
            .then(|| {
                let pid: i32 = msg_send![process, processIdentifier];
                pid
            })
            .filter(|pid| *pid > 0)
    }
}
extern "C-unwind" fn desktop_lifecycle(target: Obj, selector: Sel, note: Obj) {
    if !note.is_null() {
        ws::queue_tiling_lifecycle(workspace_owner(note));
    }
    with_app_deferred(target, selector, |app| {
        app.ensure_desktop_observer();
        if app.tile_active || app.activity.enabled {
            app.tile_observers.refresh();
            app.schedule_tile_observer();
            app.update_tile_timer();
            app.wake_scene();
        }
    });
}
extern "C-unwind" fn workspace_visibility(target: Obj, selector: Sel, note: Obj) {
    if !note.is_null() {
        ws::queue_tiling_lifecycle(workspace_owner(note));
    }
    with_app_deferred(target, selector, |app| {
        app.refresh_workspace();
        app.wake_scene();
    });
}
extern "C-unwind" fn visual_options(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |app| {
        if app.tile_active {
            app.update_reduce_motion();
        }
    });
}
extern "C-unwind" fn presentation_tick(_: Obj, _: Sel, _: Obj) {
    autoreleasepool(|_| crate::desktop_mode::refresh());
}
extern "C-unwind" fn resume_desktop(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        if a.sleeping || crate::desktop_mode::active() {
            return;
        }
        if !a
            .tile_manager
            .finish_deferred_restores(Retained::as_ptr(&a.defaults) as Obj)
        {
            schedule_app_callback(
                Retained::as_ptr(&a.target) as Obj,
                sel!(resumeDesktop:),
                0.5,
            );
        } else {
            // The first complete inventory may arrive here after a failed
            // exit left next_wake parked in presentation mode.
            a.update_tile_timer();
        }
    });
}
extern "C-unwind" fn desktop_distributed(_: Obj, _: Sel, notification: Obj) {
    unsafe {
        let name: *mut NSString = msg_send![notification, name];
        if let Some(name) = name.as_ref() {
            if let Some(mode) = crate::desktop_mode::distributed_mode(&name.to_string()) {
                crate::desktop_mode::update(mode);
            }
        }
    }
}
extern "C-unwind" fn hide_notice(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        if let Some(notice) = &a.notice {
            notice.hide();
        }
    });
}
extern "C-unwind" fn show_guide(_: Obj, _: Sel, _: Obj) {
    with_app(App::show_guide);
}
extern "C-unwind" fn show_tab_guide(_: Obj, _: Sel, _: Obj) {
    with_app(|a| a.show_guide_page(1));
}
extern "C-unwind" fn initial_help(_: Obj, _: Sel, _: Obj) {
    with_app(|a| {
        let defaults = Retained::as_ptr(&a.defaults) as Obj;
        if crate::tile_manager::pref_or(defaults, "help.tips", 1) != 0
            && crate::tile_manager::pref(defaults, "help.seen") & 1 == 0
        {
            a.show_guide();
        }
    });
}
extern "C-unwind" fn toggle_mosaic_pause(_: Obj, _: Sel, _: Obj) {
    with_app(App::toggle_mosaic_pause);
}
extern "C-unwind" fn show_tile_tab_menu(_: Obj, _: Sel, button: Obj, event: Obj) {
    show_tab_menu(button, event);
}
extern "C-unwind" fn tab_menu_action(_: Obj, _: Sel, sender: Obj) {
    let tag: isize = unsafe { msg_send![sender, tag] };
    with_app(|a| {
        if let Some(menu) = &mut a.tab_menu {
            menu.selected = usize::try_from(tag)
                .ok()
                .and_then(|i| menu.actions.get(i))
                .copied();
        }
    });
}

pub(crate) unsafe fn tab_menu(
    target: Obj,
    targets: Vec<crate::tile_manager::TabGroupTarget>,
    placements: Vec<crate::tile_manager::TabPlacementTarget>,
) -> (Retained<AnyObject>, Vec<crate::tile_manager::TabAction>) {
    use crate::tile_manager::TabAction;
    unsafe {
        let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&menu, setAutoenablesItems:false];
        let mut actions = vec![TabAction::Detach, TabAction::Float, TabAction::Close];
        let add = |menu: &Retained<AnyObject>,
                   title: &str,
                   action: Sel,
                   tag: isize,
                   enabled: bool|
         -> Retained<AnyObject> {
            let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
            let item: Retained<AnyObject> = msg_send![item, initWithTitle:&*NSString::from_str(title), action:action, keyEquivalent:&*NSString::from_str("")];
            let _: () = msg_send![&item, setTarget:target];
            let _: () = msg_send![&item, setTag:tag];
            let _: () = msg_send![&item, setEnabled:enabled];
            let _: () = msg_send![menu, addItem:&*item];
            item
        };
        add(
            &menu,
            crate::i18n::tr("Separar del grupo"),
            sel!(tabMenuAction:),
            0,
            true,
        );
        add(
            &menu,
            crate::i18n::tr("Hacer flotante"),
            sel!(tabMenuAction:),
            1,
            true,
        );
        let place_item = add(
            &menu,
            crate::i18n::tr("Colocar en…"),
            sel!(tabMenuAction:),
            -1,
            true,
        );
        let positions: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&positions, setAutoenablesItems:false];
        if placements.is_empty() {
            add(
                &positions,
                crate::i18n::tr("No hay posiciones disponibles"),
                sel!(tabMenuAction:),
                -1,
                false,
            );
        }
        for placement in placements {
            let title = if let Some(reason) = placement.unavailable {
                format!("{} — {reason}", placement.title)
            } else {
                placement.title
            };
            add(
                &positions,
                &title,
                sel!(tabMenuAction:),
                actions.len() as isize,
                placement.unavailable.is_none(),
            );
            actions.push(TabAction::Place(placement.index));
        }
        let _: () = msg_send![&place_item, setSubmenu:&*positions];
        let move_item = add(
            &menu,
            crate::i18n::tr("Mover a otro grupo"),
            sel!(tabMenuAction:),
            -1,
            true,
        );
        let destinations: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&destinations, setAutoenablesItems:false];
        if targets.is_empty() {
            add(
                &destinations,
                crate::i18n::tr("No hay otros grupos en este escritorio y pantalla"),
                sel!(tabMenuAction:),
                -1,
                false,
            );
        }
        for target in targets {
            let title = if let Some(reason) = target.unavailable {
                format!("{} — {reason}", target.title)
            } else {
                target.title
            };
            add(
                &destinations,
                &title,
                sel!(tabMenuAction:),
                actions.len() as isize,
                target.unavailable.is_none(),
            );
            actions.push(TabAction::MoveToGroup(target.id));
        }
        let _: () = msg_send![&move_item, setSubmenu:&*destinations];
        add(
            &menu,
            crate::i18n::tr("Cerrar ventana"),
            sel!(tabMenuAction:),
            2,
            true,
        );
        let separator: Obj = msg_send![class!(NSMenuItem), separatorItem];
        let _: () = msg_send![&menu, addItem:separator];
        add(
            &menu,
            crate::i18n::tr("Pausar Mosaico"),
            sel!(toggleMosaicPause:),
            -1,
            true,
        );
        add(
            &menu,
            crate::i18n::tr("Ayuda de pestañas…"),
            sel!(showTabGuide:),
            -1,
            true,
        );
        (menu, actions)
    }
}

fn show_tab_menu(button: Obj, event: Obj) {
    // Pausing from the menu can retire the strip that owns this view.
    let Some(button) = (unsafe { Retained::retain(button) }) else {
        return;
    };
    let id: isize = unsafe { msg_send![&button, tag] };
    let Ok(id) = u32::try_from(id) else {
        return;
    };
    let mut popup = None;
    with_app(|a| {
        if a.tab_menu.is_some() {
            return;
        }
        if let Some(reason) = a.tab_block_reason() {
            a.show_notice(reason, crate::discovery::NoticeKind::Info);
            return;
        }
        match a.tile_manager.tab_context(id) {
            Ok(context) => {
                let targets = a.tile_manager.tab_group_targets(&context);
                let placements = a.tile_manager.tab_placement_targets(&context);
                let (menu, actions) =
                    unsafe { tab_menu(Retained::as_ptr(&a.target) as Obj, targets, placements) };
                a.pending_focus = None;
                a.tab_menu = Some(TabMenuState {
                    context,
                    actions,
                    selected: None,
                });
                popup = Some(menu);
            }
            Err(reason) => a.show_notice(reason, crate::discovery::NoticeKind::Error),
        }
    });
    if let Some(menu) = popup {
        // AppKit tracks synchronously and dispatches actions in a nested run loop.
        // Never retain the APP borrow across that loop.
        unsafe {
            let _: () = msg_send![class!(NSMenu), popUpContextMenu:&*menu, withEvent:event, forView:&*button];
        }
        with_app(|a| {
            let Some(menu) = a.tab_menu.take() else {
                return;
            };
            a.hover_resume = Instant::now() + Duration::from_millis(600);
            a.update_tile_timer();
            let Some(action) = menu.selected else {
                return;
            };
            if let Some(reason) = a.tab_block_reason() {
                a.show_notice(reason, crate::discovery::NoticeKind::Info);
                return;
            }
            // Validate and focus only after AppKit has ended menu tracking.
            match a.tile_manager.perform_tab_action(&menu.context, action) {
                Ok(()) => {
                    if matches!(action, crate::tile_manager::TabAction::Close) {
                        a.tab_close_requested();
                    } else {
                        a.update_tile_timer();
                        a.settle_focus();
                    }
                }
                Err(reason) => a.show_notice(reason, crate::discovery::NoticeKind::Error),
            }
        });
    }
}

extern "C-unwind" fn select_tile_tab(target: Obj, _: Sel, sender: Obj) {
    tab_delivery::enqueue(target, sender, tab_delivery::Action::Select);
}
extern "C-unwind" fn close_tile_tab(target: Obj, _: Sel, sender: Obj) {
    tab_delivery::enqueue(target, sender, tab_delivery::Action::Close);
}
fn apply_tab_action(a: &mut App, sender: Obj, action: tab_delivery::Action) {
    let reason = a.tab_block_reason();
    if geometry_barrier_pending() || reason.is_some() || a.tab_menu.is_some() {
        // No queued action may reactivate a paused or transitioning manager.
        a.tile_manager.cancel_tab_drag();
        if matches!(action, tab_delivery::Action::Select) {
            a.show_notice(
                reason.unwrap_or_else(|| {
                    crate::i18n::tr(
                        "Espera a que termine la transición o cierra el selector de plantillas.",
                    )
                }),
                crate::discovery::NoticeKind::Info,
            );
        }
        return;
    }
    match action {
        tab_delivery::Action::Select => {
            let tag: isize = unsafe { msg_send![sender, tag] };
            if let Ok(id) = u32::try_from(tag)
                && a.tile_manager.activate_tab(id)
            {
                a.supersede_pointer_focus();
                a.update_tile_timer();
                a.settle_focus();
                a.show_tip(4, crate::i18n::tr("En la barra reordenas; fuera eliges destino. ⌥: colocar sin apilar. Clic derecho: Colocar en… y otras acciones; ×: cierre normal."));
            } else if let Some(error) = a.tile_manager.last_error.take() {
                a.show_notice(&error, crate::discovery::NoticeKind::Error);
            }
        }
        tab_delivery::Action::Close => {
            let tag: isize = unsafe { msg_send![sender, tag] };
            let Some(id) = tag
                .checked_add(2)
                .and_then(isize::checked_neg)
                .and_then(|id| u32::try_from(id).ok())
            else {
                return;
            };
            match a.tile_manager.close_tab(id) {
                Ok(()) => a.tab_close_requested(),
                Err(reason) => a.show_notice(reason, crate::discovery::NoticeKind::Error),
            }
            // No settle_focus here: the application's save dialog owns focus.
        }
        tab_delivery::Action::Drag {
            state,
            location,
            independent,
        } => apply_tab_drag(a, sender, state, location, independent),
    }
}
/// Native pan coordinates choose reordering, floating or a tile destination.
extern "C-unwind" fn drag_tile_tab(target: Obj, _: Sel, sender: Obj) {
    // A recognizer is mutable: snapshot its phase and point before deferring.
    let (state, location, stamp) = crate::tile_manager::tab_pan_sample(sender);
    let view: Option<Retained<AnyObject>> = unsafe { msg_send![sender, view] };
    let modifiers: usize = unsafe { msg_send![sender, dragModifierFlags] };
    if let Some(view) = view {
        tab_delivery::enqueue_sample(
            target,
            Retained::as_ptr(&view) as Obj,
            tab_delivery::Action::Drag {
                state,
                location,
                independent: modifiers & (1 << 19) != 0,
            },
            Some(stamp),
        );
    } else {
        tab_delivery::cancel_drag(target);
    }
}
fn apply_tab_drag(a: &mut App, view: Obj, state: isize, location: NSPoint, independent: bool) {
    let defaults = Retained::as_ptr(&a.defaults) as Obj;
    let enabled = crate::tile_manager::pref_or(defaults, "tile.shake", 1) != 0;
    let grouped = crate::tile_manager::pref_or(defaults, "tile.groups", 1) != 0 && !independent;
    match a
        .tile_manager
        .tab_drag(view, state, location, enabled, grouped)
    {
        crate::tile_manager::TabDragOutcome::Rejected => a.tile_manager.cancel_tab_drag(),
        outcome => {
            a.hover_resume = Instant::now() + Duration::from_millis(600);
            a.update_tile_timer();
            if outcome == crate::tile_manager::TabDragOutcome::Placed {
                a.settle_focus();
            }
        }
    }
    if let Some(error) = a.tile_manager.interaction_error.take() {
        a.show_notice(&error, crate::discovery::NoticeKind::Error);
    }
}
extern "C-unwind" fn tile_tick(target: Obj, selector: Sel, timer: Obj) {
    autoreleasepool(|_| {
        if !try_with_app(|a| a.deliver_tiling(target, timer)) {
            // AX can run a nested event loop. The armed source retains the
            // operation; retry outside that borrow, never spin or lose a deadline.
            schedule_app_callback(target, selector, 0.005);
        }
    });
}
extern "C-unwind" fn resume_hover(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        if a.hover_wake.take().is_some() {
            a.mouse_since = Instant::now();
            a.hover_probe.reset();
            a.start_hover_timer();
        }
    });
}
extern "C-unwind" fn hover(_: Obj, _: Sel, _: Obj) {
    autoreleasepool(|_| with_app(|a| a.hover()));
}
extern "C-unwind" fn resume_space_border(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        if !a.border_space_pause.pending(Instant::now()) {
            a.update_window();
        }
    });
}
extern "C-unwind" fn fade_flash(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| a.fade_flash());
}
extern "C-unwind" fn hide_flash(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, App::hide_flash);
}
extern "C-unwind" fn space_changed(target: Obj, selector: Sel, _: Obj) {
    TOPOLOGY_BARRIERS.set(TOPOLOGY_BARRIERS.get() | SPACE_BARRIER);
    keyboard::invalidate();
    with_app_deferred(target, selector, |a| {
        TOPOLOGY_BARRIERS.set(TOPOLOGY_BARRIERS.get() & !SPACE_BARRIER);
        a.activity.cancel();
        if !a.activity.marks.is_empty() && a.activity.clear_visible(&spaces::visible_desktops()) {
            a.status_appearance = None;
        }
        a.cancel_tile_inputs();
        a.desktop_preview.hide();
        a.pause_border_for_space();
        a.mouse_since = Instant::now();
        a.hover_probe.reset();
        if a.hover_wake.take().is_some() {
            a.start_hover_timer();
        }
        a.layout_picker = None;
        a.tile_manager.space_changed();
        if a.tile_active {
            a.tile_manager.resume_space_strips();
        }
        a.refresh_workspace();
    });
}
extern "C-unwind" fn screens_changed(target: Obj, selector: Sel, _: Obj) {
    TOPOLOGY_BARRIERS.set(TOPOLOGY_BARRIERS.get() | SCREEN_BARRIER);
    with_app_deferred(target, selector, |a| {
        TOPOLOGY_BARRIERS.set(TOPOLOGY_BARRIERS.get() & !SCREEN_BARRIER);
        a.activity.cancel();
        let configuration = screen_configuration();
        if configuration == a.screen_configuration {
            a.update_tile_timer();
            return;
        }
        let physical_change = configuration.len() != a.screen_configuration.len()
            || configuration
                .iter()
                .zip(&a.screen_configuration)
                .any(|(new, old)| {
                    new.id != old.id || new.frame != old.frame || new.scale != old.scale
                });
        a.screen_configuration = configuration;
        a.refresh_desktop_privacy();
        a.dismiss_notice();
        keyboard::invalidate();
        a.cancel_tile_inputs();
        a.dismiss_layout_picker();
        if physical_change {
            a.tile_manager.screens_changed();
        } else {
            // Dock/menu bar changes are reconciled per display by the manager.
            a.tile_manager.invalidate();
        }
        a.refresh_workspace();
    });
}
extern "C-unwind" fn workspace(target: Obj, selector: Sel, note: Obj) {
    // A nil sender is a deferred delivery. The original notification has
    // already queued its owner, so do not turn it into a global invalidation.
    if !note.is_null() {
        keyboard_focus_changed();
        let pid = workspace_owner(note);
        if let Some(pid) = pid {
            ax::note_front_pid(pid);
        }
        ws::queue_tiling_activation(pid);
    }
    with_app_deferred(target, selector, App::refresh_workspace);
}
extern "C-unwind" fn permission_changed(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        a.refresh_permission();
    });
}
extern "C-unwind" fn permission_tick(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        if a.permission_deadline.is_none() {
            return;
        }
        if a.sleeping {
            a.stop_permission_watch();
            return;
        }
        if ax::trusted() != a.permission_trusted {
            a.refresh_permission();
        }
        if a.permission_deadline
            .is_some_and(|deadline| Instant::now() < deadline)
        {
            schedule_app_callback(target, selector, 0.1);
        } else {
            a.stop_permission_watch();
        }
    });
}
extern "C-unwind" fn became_active(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        if !a.refresh_permission() {
            a.configure_hover();
            a.configure_tiling();
            a.update_window();
        }
        a.refresh_login();
    });
}
#[derive(Clone, Copy, PartialEq)]
enum PowerChange {
    Sleep,
    Wake,
    SleepThenWake,
}
thread_local! {
    static PENDING_POWER: Cell<Option<PowerChange>> = const { Cell::new(None) };
}
extern "C-unwind" fn sleep(target: Obj, _: Sel, _: Obj) {
    keyboard::invalidate();
    PENDING_POWER.set(Some(PowerChange::Sleep));
    deliver_power(target, sel!(deliverPower:), ptr::null_mut());
}
extern "C-unwind" fn wake(target: Obj, _: Sel, _: Obj) {
    // Even if wake overtakes a deferred sleep, the old gestures and transfers
    // must be cancelled before resuming. Intermediate wakeups need no replay.
    let change = match PENDING_POWER.get() {
        Some(PowerChange::Sleep | PowerChange::SleepThenWake) => PowerChange::SleepThenWake,
        _ => PowerChange::Wake,
    };
    PENDING_POWER.set(Some(change));
    deliver_power(target, sel!(deliverPower:), ptr::null_mut());
}
extern "C-unwind" fn deliver_power(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |a| {
        let Some(change) = PENDING_POWER.take() else {
            return;
        };
        if change != PowerChange::Wake {
            a.sleeping = true;
            a.switching = None;
            a.cancel_scene(&crate::tr_format!(
                "La escena se interrumpió al suspender el Mac.",
                "The scene was interrupted when the Mac went to sleep."
            ));
            a.transfer = None;
            a.desktop_preview.hide();
            a.dismiss_notice();
            a.stop_permission_watch();
            a.update_presentation_timer();
            a.configure_hover();
            a.configure_tiling();
            a.update_window();
        }
        if change != PowerChange::Sleep {
            a.sleeping = false;
            a.refresh_desktop_privacy();
            if a.settings_visible() {
                a.start_settings_refresh();
            }
            crate::desktop_mode::refresh();
            a.update_presentation_timer();
            if !a.refresh_permission() {
                a.configure_hover();
                a.configure_tiling();
                a.update_window();
            }
            a.refresh_spaces();
            if a.tile_manager.needs_desktop_resume() && !crate::desktop_mode::active() {
                schedule_app_callback(target, sel!(resumeDesktop:), 0.65);
            }
            a.wake_scene();
            if !a.permission_trusted && a.wants_accessibility() {
                a.watch_permission();
            }
        }
    });
}
extern "C-unwind" fn reopen(_: Obj, _: Sel, _: Obj, _: Bool) -> Bool {
    with_app(|a| a.show_settings());
    Bool::YES
}
unsafe fn observe(center: Obj, target: Obj, name: &str, selector: Sel) {
    unsafe {
        let _: () = msg_send![center,addObserver:target,selector:selector,name:&*NSString::from_str(name),object:ptr::null::<AnyObject>()];
    }
}
extern "C-unwind" fn will_terminate(_: Obj, _: Sel, _: Obj) {
    // NSApplication can terminate without unwinding the main run loop.
    // Balance any outstanding Dock hold before the process exits.
    with_app(|app| app.transfer = None);
}
extern "C-unwind" fn quit(_: Obj, _: Sel, _: Obj) {
    unsafe {
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, terminate:ptr::null::<AnyObject>()];
    }
}
unsafe fn make_menu(app: Obj, target: Obj) {
    unsafe {
        let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        let item: Retained<AnyObject> = msg_send![class!(NSMenuItem), new];
        let submenu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
        for (title, action, key) in [
            (crate::i18n::tr("Ir al escritorio…"), sel!(desktopMenu:), ""),
            (crate::i18n::tr("Acerca de AMSpace"), sel!(about:), ""),
            (
                crate::i18n::tr("Buscar actualizaciones…"),
                sel!(checkUpdates:),
                "",
            ),
            (crate::i18n::tr("Ajustes…"), sel!(settings:), ","),
            (
                crate::i18n::tr("Instalación y ayuda…"),
                sel!(showGuide:),
                "",
            ),
            (crate::i18n::tr("Enviar feedback…"), sel!(showFeedback:), ""),
            (
                crate::i18n::tr("Pausar / reanudar Mosaico"),
                sel!(toggleMosaicPause:),
                "",
            ),
            (crate::i18n::tr("Cerrar ventana"), sel!(performClose:), "w"),
            (crate::i18n::tr("Salir de AMSpace"), sel!(quit:), "q"),
        ] {
            let command: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
            let command: Retained<AnyObject> = msg_send![command, initWithTitle:&*NSString::from_str(title), action:action, keyEquivalent:&*NSString::from_str(key)];
            if key != "w" {
                let _: () = msg_send![&command, setTarget:target];
            }
            if action == sel!(desktopMenu:) {
                let desktops: Retained<AnyObject> = msg_send![class!(NSMenu), new];
                let _: () = msg_send![&desktops, setDelegate:target];
                desktop_menu_update(
                    target,
                    sel!(menuNeedsUpdate:),
                    Retained::as_ptr(&desktops) as Obj,
                );
                let _: () = msg_send![&command, setSubmenu:&*desktops];
            }
            let _: () = msg_send![&submenu, addItem:&*command];
        }
        let _: () = msg_send![&item, setSubmenu:&*submenu];
        let _: () = msg_send![&menu, addItem:&*item];
        let _: () = msg_send![app, setMainMenu:&*menu];
    }
}
unsafe fn controller() -> Retained<AnyObject> {
    static CLASS: std::sync::LazyLock<&'static objc2::runtime::AnyClass> =
        std::sync::LazyLock::new(|| unsafe {
            let mut builder = ClassBuilder::new(c"AMSpaceController", class!(NSObject)).unwrap();
            for (s, f) in [
                (
                    sel!(settings:),
                    settings as extern "C-unwind" fn(Obj, Sel, Obj),
                ),
                (sel!(selectDesktop:), select_desktop),
                (sel!(selectDesktopRequest:), select_desktop_request),
                (sel!(statusClick:), status_click),
                (sel!(menuNeedsUpdate:), desktop_menu_update),
                (sel!(desktopMenu:), desktop_menu),
                (sel!(showDesktopMenu:), show_desktop_menu),
                (sel!(showStatusMenu:), show_status_menu),
                (sel!(toggleDesktopIcons:), toggle_desktop_icons),
                (sel!(setDesktopIcons:), set_desktop_icons),
                (sel!(setDesktopWidgets:), set_desktop_widgets),
                (sel!(setDesktopPrivacy:), set_desktop_privacy),
                (sel!(switchStep:), switch_step),
                (sel!(about:), about),
                (sel!(checkUpdates:), check_updates),
                (sel!(change:), change),
                (sel!(jumpToSetting:), preferences::jump),
                (sel!(openSettingsColor:), settings_colors::open),
                (sel!(chooseSettingsColor:), settings_colors::choose),
                (sel!(settingsColorChanged:), settings_colors::changed),
                (sel!(applySettingsColors:), settings_colors::drain),
                (sel!(windowWillClose:), scenes::will_close),
                (sel!(sceneLaunchProgress:), scenes::launch_progress),
                (sel!(hover:), hover),
                (sel!(resumeHover:), resume_hover),
                (sel!(tileTick:), tile_tick),
                (sel!(tileObserverStep:), tiling_delivery::observer_step),
                (sel!(tileMouseEvent:), mouse_delivery::drain),
                (sel!(tileMotionFrame:), motion_delivery::frame),
                (sel!(selectTileTab:), select_tile_tab),
                (sel!(closeTileTab:), close_tile_tab),
                (sel!(tileTabClick:), tab_delivery::drain),
                (sel!(tileTabFrame:), tab_delivery::frame),
                (sel!(dragTileTab:), drag_tile_tab),
                (sel!(layoutChoice:), layout_choice),
                (sel!(screensChanged:), screens_changed),
                (sel!(desktopLifecycle:), desktop_lifecycle),
                (sel!(workspaceVisibility:), workspace_visibility),
                (sel!(visualOptions:), visual_options),
                (sel!(desktopDistributed:), desktop_distributed),
                (sel!(presentationTick:), presentation_tick),
                (sel!(resumeDesktop:), resume_desktop),
                (sel!(focusPending:), focus_pending),
                (sel!(windowDidBecomeKey:), settle),
                (sel!(windowDidResignKey:), settle),
                (sel!(settle:), settle),
                (sel!(workspace:), workspace),
                (sel!(spaceChanged:), space_changed),
                (sel!(resumeSpaceBorder:), resume_space_border),
                (sel!(becameActive:), became_active),
                (sel!(permissionChanged:), permission_changed),
                (sel!(permissionTick:), permission_tick),
                (sel!(sleep:), sleep),
                (sel!(wake:), wake),
                (sel!(deliverPower:), deliver_power),
                (sel!(quit:), quit),
                (sel!(willTerminate:), will_terminate),
                (sel!(settingsRefresh:), settings_refresh),
                (sel!(activityStep:), activity::step),
                (sel!(activityFade:), activity::fade),
                (sel!(activityLaunch:), activity::launched),
                (sel!(transferTick:), transfer_tick),
                (sel!(mouseEntered:), preview_enter),
                (sel!(tabMenuAction:), tab_menu_action),
                (sel!(stackTile:), stack_popup::choose),
                (sel!(toggleMosaicPause:), toggle_mosaic_pause),
                (sel!(showGuide:), show_guide),
                (sel!(showFeedback:), show_feedback),
                (sel!(showTabGuide:), show_tab_guide),
                (sel!(initialHelp:), initial_help),
                (sel!(hideNotice:), hide_notice),
                (sel!(mouseExited:), preview_exit),
                (sel!(showDesktopPreview:), preview_show),
                (sel!(fadeFlash:), fade_flash),
                (sel!(hideFlash:), hide_flash),
            ] {
                builder.add_method(s, f);
            }
            builder.add_method(
                sel!(showTileTabMenu:event:),
                show_tile_tab_menu as extern "C-unwind" fn(Obj, Sel, Obj, Obj),
            );
            builder.add_method(
                sel!(numberOfRowsInTableView:),
                navigation_rows as extern "C-unwind" fn(Obj, Sel, Obj) -> isize,
            );
            builder.add_method(
                sel!(tableView:viewForTableColumn:row:),
                navigation_view as extern "C-unwind" fn(Obj, Sel, Obj, Obj, isize) -> Obj,
            );
            builder.add_method(
                sel!(tableViewSelectionDidChange:),
                navigation_selected as extern "C-unwind" fn(Obj, Sel, Obj),
            );
            builder.add_method(
                sel!(applicationShouldHandleReopen:hasVisibleWindows:),
                reopen as extern "C-unwind" fn(Obj, Sel, Obj, Bool) -> Bool,
            );
            builder.register()
        });
    unsafe { msg_send![*CLASS, new] }
}

pub fn run() {
    let app: Retained<AnyObject> = autoreleasepool(|_| unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![&app,setActivationPolicy:1isize];
        let target = controller();
        let _: () = msg_send![&app,setDelegate:&*target];
        make_menu(
            Retained::as_ptr(&app) as Obj,
            Retained::as_ptr(&target) as Obj,
        );
        let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let center: Obj = msg_send![ws, notificationCenter];
        for (name, selector) in [
            (
                "NSWorkspaceActiveSpaceDidChangeNotification",
                sel!(spaceChanged:),
            ),
            (
                "NSWorkspaceDidActivateApplicationNotification",
                sel!(workspace:),
            ),
            (
                "NSWorkspaceDidHideApplicationNotification",
                sel!(workspaceVisibility:),
            ),
            (
                "NSWorkspaceDidUnhideApplicationNotification",
                sel!(workspaceVisibility:),
            ),
            (
                "NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification",
                sel!(visualOptions:),
            ),
        ] {
            observe(center, Retained::as_ptr(&target) as Obj, name, selector);
        }
        for name in [
            "NSWorkspaceWillSleepNotification",
            "NSWorkspaceScreensDidSleepNotification",
            "NSWorkspaceSessionDidResignActiveNotification",
        ] {
            observe(center, Retained::as_ptr(&target) as Obj, name, sel!(sleep:));
        }
        observe(
            center,
            Retained::as_ptr(&target) as Obj,
            "NSWorkspaceDidLaunchApplicationNotification",
            sel!(activityLaunch:),
        );
        for name in [
            "NSWorkspaceDidLaunchApplicationNotification",
            "NSWorkspaceDidTerminateApplicationNotification",
        ] {
            observe(
                center,
                Retained::as_ptr(&target) as Obj,
                name,
                sel!(desktopLifecycle:),
            );
        }
        for name in [
            "NSWorkspaceDidWakeNotification",
            "NSWorkspaceScreensDidWakeNotification",
            "NSWorkspaceSessionDidBecomeActiveNotification",
        ] {
            observe(center, Retained::as_ptr(&target) as Obj, name, sel!(wake:));
        }
        let center: Obj = msg_send![class!(NSNotificationCenter), defaultCenter];
        observe(
            center,
            Retained::as_ptr(&target) as Obj,
            "NSApplicationDidChangeScreenParametersNotification",
            sel!(screensChanged:),
        );
        observe(
            center,
            Retained::as_ptr(&target) as Obj,
            "NSApplicationDidBecomeActiveNotification",
            sel!(becameActive:),
        );
        observe(
            center,
            Retained::as_ptr(&target) as Obj,
            "NSApplicationWillTerminateNotification",
            sel!(willTerminate:),
        );
        let distributed: Obj = msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
        // Optional, undocumented invalidation only: never trust its payload.
        let _: () = msg_send![distributed, addObserver:&*target, selector:sel!(permissionChanged:), name:ns_string!("com.apple.accessibility.api"), object:ptr::null::<AnyObject>(), suspensionBehavior:4usize];
        for (name, _) in crate::desktop_mode::DISTRIBUTED_NOTIFICATIONS {
            let _: () = msg_send![distributed, addObserver:&*target, selector:sel!(desktopDistributed:), name:&*NSString::from_str(name), object:ptr::null::<AnyObject>(), suspensionBehavior:4usize];
        }
        let state = App::new(target);
        APP.with(|cell| *cell.borrow_mut() = Some(state));
        with_app(|a| {
            a.refresh_desktop_privacy();
            let _: () = msg_send![&a.target, performSelector:sel!(initialHelp:), withObject:ptr::null::<AnyObject>(), afterDelay:0f64];
        });
        app
    });
    autoreleasepool(|_| unsafe {
        let _: () = msg_send![&app, run];
    });
    if let Some(mut state) = APP.with(|cell| cell.borrow_mut().take()) {
        state.stop_permission_watch();
        unsafe {
            let distributed: Obj =
                msg_send![class!(NSDistributedNotificationCenter), defaultCenter];
            let _: () = msg_send![distributed, removeObserver:&*state.target, name:ns_string!("com.apple.accessibility.api"), object:ptr::null::<AnyObject>()];
        }
    }
}

/// Only the no-op outcome gets the soft frame: the other failures already
/// report their own text and left the layout untouched.
fn transfer_flashes(message: &str) -> bool {
    message == crate::i18n::tr(crate::window_move::SAME_DESTINATION)
}
#[cfg(test)]
mod delivery_tests {
    use super::*;
    use crate::tile_hotkey::Action;
    #[test]
    fn screen_permission_is_distinct_from_the_transition_preference() {
        let mut states = std::collections::HashSet::new();
        for granted in [false, true] {
            for enabled in [false, true] {
                let text = capture_status_text(granted, enabled);
                assert!(states.insert(text));
                assert_eq!(text.starts_with('●'), granted);
            }
        }
        assert!(capture_status_text(false, true).contains("Falta permiso"));
        assert!(capture_status_text(false, false).contains("opcional"));
    }
    #[test]
    fn only_the_no_op_transfer_outcome_confirms_with_the_soft_frame() {
        assert!(transfer_flashes(crate::i18n::tr(
            crate::window_move::SAME_DESTINATION
        )));
        assert!(!transfer_flashes(crate::i18n::tr(
            "No hay una ventana activa."
        )));
        assert!(!transfer_flashes(crate::i18n::tr(
            "Esta ventana no admite traslados."
        )));
    }
    #[test]
    fn nested_ax_borrow_defers_the_command_and_releases_it_once_available() {
        let state = RefCell::new(Some(0u32));
        let queued = Instant::now();
        let nested = state.borrow_mut();
        assert_eq!(
            deliver_shortcut(&state, queued, 7, 7, Action::SendSpace(1), |count, _| {
                *count += 1
            }),
            ShortcutDelivery::Busy
        );
        drop(nested);
        assert_eq!(
            deliver_shortcut(&state, queued, 7, 7, Action::SendSpace(1), |count, _| {
                *count += 1
            }),
            ShortcutDelivery::Done
        );
        assert_eq!(*state.borrow(), Some(1));
    }
    #[test]
    fn deferred_commands_cannot_survive_expiry_or_a_configuration_change() {
        let state = RefCell::new(Some(0u32));
        let old = Instant::now() - Duration::from_millis(400);
        assert_eq!(
            deliver_shortcut(&state, old, 7, 7, Action::SendSpace(1), |count, _| {
                *count += 1
            }),
            ShortcutDelivery::Expired
        );
        assert_eq!(
            deliver_shortcut(
                &state,
                Instant::now(),
                7,
                8,
                Action::SendSpace(1),
                |count, _| *count += 1
            ),
            ShortcutDelivery::Changed
        );
        assert_eq!(*state.borrow(), Some(0));
        assert_eq!(
            deliver_shortcut(
                &RefCell::<Option<u32>>::new(None),
                Instant::now(),
                7,
                7,
                Action::SendSpace(1),
                |count, _| *count += 1
            ),
            ShortcutDelivery::Inactive
        );
    }
}
