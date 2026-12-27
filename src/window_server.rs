//! Window identity and geometry come from the compositor, never from an app's
//! potentially stale AXFocusedWindow. Private symbols are optional and isolated.
use crate::accessibility::{Cf, Owned, array, get, number};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSPoint, NSRect, ns_string};
use std::{
    ffi::{CStr, c_void},
    ptr,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

#[path = "window_events.rs"]
mod tile_events;
pub(crate) use tile_events::{
    TileEvents, queue_tiling_activation, queue_tiling_ax, queue_tiling_lifecycle,
    queue_tiling_title, set_tiling_interest, tiling_covered,
};

use crate::interaction_trace::{self as trace, Counter};
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(options: u32, relative: u32) -> Cf;
    fn CGWindowListCreateDescriptionFromArray(ids: Cf) -> Cf;
    fn CGRectMakeWithDictionaryRepresentation(dict: Cf, result: *mut NSRect) -> bool;
    fn CGWindowLevelForKey(key: i32) -> i32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> NSRect;
    fn CGGetDisplaysWithPoint(point: NSPoint, max: u32, ids: *mut u32, count: *mut u32) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayCreateMutable(allocator: Cf, capacity: isize, callbacks: Cf) -> Cf;
    fn CFArrayAppendValue(array: Cf, value: Cf);
}
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void),
    );
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(
        when: u64,
        queue: *const c_void,
        context: *mut c_void,
        callback: extern "C" fn(*mut c_void),
    );
}
fn compositor_list(options: u32, relative: u32) -> Option<Owned> {
    if relative == 0 {
        trace::count(Counter::WsInventory);
    }
    Owned::new(unsafe { CGWindowListCopyWindowInfo(options, relative) })
}
struct Api {
    connection: unsafe extern "C" fn() -> i32,
    bounds: unsafe extern "C" fn(i32, u32, *mut NSRect) -> i32,
    move_window: Option<unsafe extern "C" fn(i32, u32, *const NSPoint) -> i32>,
    window_tags: Option<unsafe extern "C" fn(i32, u32, *mut u32, usize) -> i32>,
    register: unsafe extern "C" fn(
        extern "C" fn(u32, *const c_void, usize, *mut c_void),
        u32,
        *mut c_void,
    ) -> i32,
    watch: unsafe extern "C" fn(i32, *const u32, i32) -> i32,
    query: unsafe extern "C" fn(i32, Cf, u32) -> Cf,
    iterator: unsafe extern "C" fn(Cf) -> Cf,
    advance: unsafe extern "C" fn(Cf) -> bool,
    radii: Option<unsafe extern "C" fn(Cf) -> Cf>,
    ordered: Option<unsafe extern "C" fn(i32, u32, *mut u8) -> i32>,
}
static API: OnceLock<Option<Api>> = OnceLock::new();
static TARGET: AtomicU32 = AtomicU32::new(0);
static BORDER: AtomicU32 = AtomicU32::new(0);
static ENABLED: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicU32 = AtomicU32::new(0);
static QUEUED: AtomicBool = AtomicBool::new(false);
fn api() -> Option<&'static Api> {
    API.get_or_init(|| unsafe {
        let h = libc::dlopen(
            c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(),
            libc::RTLD_LAZY,
        );
        if h.is_null() {
            return None;
        }
        let sym = |s: &CStr| {
            let p = libc::dlsym(h, s.as_ptr());
            (!p.is_null()).then_some(p)
        };
        macro_rules! load {
            ($name:literal,$ty:ty) => {
                std::mem::transmute::<*mut c_void, $ty>(sym($name)?)
            };
        }
        Some(Api {
            connection: load!(c"SLSMainConnectionID", unsafe extern "C" fn() -> i32),
            bounds: load!(
                c"SLSGetWindowBounds",
                unsafe extern "C" fn(i32, u32, *mut NSRect) -> i32
            ),
            move_window: sym(c"SLSMoveWindow").map(|p| {
                std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(i32, u32, *const NSPoint) -> i32,
                >(p)
            }),
            window_tags: sym(c"SLSGetWindowTags").map(|p| {
                std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(i32, u32, *mut u32, usize) -> i32,
                >(p)
            }),
            register: load!(
                c"SLSRegisterNotifyProc",
                unsafe extern "C" fn(
                    extern "C" fn(u32, *const c_void, usize, *mut c_void),
                    u32,
                    *mut c_void,
                ) -> i32
            ),
            watch: load!(
                c"SLSRequestNotificationsForWindows",
                unsafe extern "C" fn(i32, *const u32, i32) -> i32
            ),
            query: load!(
                c"SLSWindowQueryWindows",
                unsafe extern "C" fn(i32, Cf, u32) -> Cf
            ),
            iterator: load!(
                c"SLSWindowQueryResultCopyWindows",
                unsafe extern "C" fn(Cf) -> Cf
            ),
            advance: load!(
                c"SLSWindowIteratorAdvance",
                unsafe extern "C" fn(Cf) -> bool
            ),
            radii: sym(c"SLSWindowIteratorGetCornerRadii")
                .map(|p| std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Cf) -> Cf>(p)),
            ordered: sym(c"SLSWindowIsOrderedIn").map(|p| {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(i32, u32, *mut u8) -> i32>(
                    p,
                )
            }),
        })
    })
    .as_ref()
}
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub id: u32,
    pub frame: NSRect,
    pub radius: f64,
}
fn valid(frame: NSRect) -> bool {
    [
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    ]
    .iter()
    .all(|n| n.is_finite())
        && frame.size.width > 40.
        && frame.size.height > 40.
}
/// The compositor returns front-to-back order. A normal window of the active
/// process wins even when AXFocus incorrectly continues reporting another one.
pub fn front_window(pid: i32) -> Option<Window> {
    let mut front = None;
    visit_focus_windows(pid, None, |mut window| {
        window.radius = corner_radius(window.id);
        front = Some(window);
        false
    })?;
    front
}
/// Ordered candidates, so the UI can reject AX popups without losing the real
/// browser window underneath. None is query failure, Some(empty) is no window.
pub fn focus_windows(pid: i32, focused: Option<u32>) -> Option<Vec<Window>> {
    ENABLED.store(true, Ordering::Release);
    let mut ids = Vec::new();
    let mut windows = Vec::new();
    visit_focus_windows(pid, Some(&mut ids), |window| {
        windows.push(window);
        true
    })?;
    if let Some(index) = windows.iter().position(|w| Some(w.id) == focused) {
        let preferred = windows.remove(index);
        windows.insert(0, preferred);
    }
    let previous = TARGET.load(Ordering::Acquire);
    watch(ids, previous);
    Some(windows)
}

// A keyboard action or transfer needs an identity once. Only the active border
// owns the persistent clipping subscription; asking who is front must not arm it.
fn visit_focus_windows(
    pid: i32,
    mut watched: Option<&mut Vec<u32>>,
    mut visit: impl FnMut(Window) -> bool,
) -> Option<()> {
    let list = compositor_list(1 | 16, 0)?;
    observe_presentation(list.0);
    if crate::desktop_mode::active() {
        return Some(());
    }
    let visible = crate::spaces::visible_desktops();
    for info in array(list.0) {
        let Some(layer) = number(get(info, ns_string!("kCGWindowLayer"))) else {
            continue;
        };
        if !(0..=3).contains(&layer) {
            continue;
        }
        let Some(id) = window_id(info) else {
            continue;
        };
        let Some(frame) = row_bounds(info).filter(|r| valid(*r)) else {
            continue;
        };
        if let Some(ids) = &mut watched {
            ids.push(id);
        }
        if layer != 0 || number(get(info, ns_string!("kCGWindowOwnerPID"))) != Some(i64::from(pid))
        {
            continue;
        }
        if crate::accessibility::decimal(get(info, ns_string!("kCGWindowAlpha")))
            .is_some_and(|alpha| alpha <= 0.)
            || (!visible.is_empty()
                && crate::spaces::window_space(id)
                    .is_some_and(|space| !visible.iter().any(|&(_, active)| active == space)))
        {
            continue;
        }
        if !visit(Window {
            id,
            frame,
            radius: 10.,
        }) {
            break;
        }
    }
    Some(())
}
pub fn track_target(id: u32) {
    TARGET.store(id, Ordering::Release);
}
/// One retained front-to-back snapshot. A press needs only the first hit;
/// pointer focus may need to corroborate a deeper sibling reported by AX.
pub(crate) fn pointer_hits(
    point: NSPoint,
    protect_front: Option<i32>,
) -> Option<impl Iterator<Item = (i32, u32, NSRect)>> {
    let desktops = crate::spaces::visible_desktops();
    if protect_front.is_some()
        && !display_at(point).is_some_and(|display| desktops.iter().any(|&(id, _)| id == display))
    {
        return None; // No normal desktop under the cursor (e.g. native fullscreen).
    }
    if desktops.is_empty() {
        return None;
    }
    let list = compositor_list(1 | 16, 0)?;
    observe_presentation(list.0);
    if crate::desktop_mode::active() || contains_menu(list.0) {
        return None; // Menus own keyboard tracking even outside their frame.
    }
    if let Some(pid) = protect_front
        && front_has_fullscreen_surface(list.0, pid)
    {
        return None;
    }
    Some(pointer_rows(
        list.0,
        point,
        BORDER.load(Ordering::Acquire),
        move |id| {
            crate::spaces::window_space(id)
                .is_none_or(|space| desktops.iter().any(|&(_, visible)| visible == space))
        },
    ))
}

// CGWindowList is already filtered to on-screen rows. Omitted metadata is
// permitted, but explicit contradictions must never authorize a focus change.
fn visible_metadata(info: Cf) -> bool {
    let shown = get(info, ns_string!("kCGWindowIsOnscreen"));
    let alpha = get(info, ns_string!("kCGWindowAlpha"));
    (shown.is_null() || crate::accessibility::boolean(shown) == Some(true))
        && (alpha.is_null() || crate::accessibility::decimal(alpha).is_some_and(|a| a > 0.))
}

fn pointer_rows(
    list: Cf,
    point: NSPoint,
    border: u32,
    mut visible: impl FnMut(u32) -> bool,
) -> impl Iterator<Item = (i32, u32, NSRect)> {
    let own = std::process::id() as i32;
    array(list)
        .filter_map(move |info| {
            if number(get(info, ns_string!("kCGWindowLayer"))) != Some(0) {
                return None;
            }
            let (pid, id) = compositor_identity(info)?;
            if pid == 0 || id == border {
                return None;
            }
            let frame = row_bounds(info)?;
            if !(point.x >= frame.origin.x
                && point.y >= frame.origin.y
                && point.x < frame.origin.x + frame.size.width
                && point.y < frame.origin.y + frame.size.height)
                || (pid != own && !valid(frame))
                || !visible_metadata(info)
                || !visible(id)
            {
                return None;
            }
            Some((pid, id, frame))
        })
        // Even a small settings panel blocks windows behind it, not those above.
        .take_while(move |&(pid, _, _)| pid != own)
}
pub(crate) fn display_at(point: NSPoint) -> Option<u32> {
    let (mut id, mut count) = (0, 0);
    (unsafe { CGGetDisplaysWithPoint(point, 1, &mut id, &mut count) } == 0 && count != 0)
        .then_some(id)
}

fn matches_display_frame(window: NSRect, screen: NSRect) -> bool {
    // Allow rounding to the nearest logical point, not a menu bar or Dock gap.
    valid(window)
        && valid(screen)
        && (window.origin.x - screen.origin.x).abs() <= 1.
        && (window.origin.y - screen.origin.y).abs() <= 1.
        && (window.origin.x + window.size.width - screen.origin.x - screen.size.width).abs() <= 1.
        && (window.origin.y + window.size.height - screen.origin.y - screen.size.height).abs() <= 1.
}

fn front_has_fullscreen_surface(list: Cf, pid: i32) -> bool {
    array(list).any(|info| {
        if number(get(info, ns_string!("kCGWindowOwnerPID"))) != Some(i64::from(pid))
            || !number(get(info, ns_string!("kCGWindowLayer"))).is_some_and(|layer| layer >= 0)
            || crate::accessibility::decimal(get(info, ns_string!("kCGWindowAlpha")))
                .is_some_and(|alpha| alpha <= 0.)
        {
            return false;
        }
        let Some(frame) = row_bounds(info).filter(|r| valid(*r)) else {
            return false;
        };
        let center = NSPoint::new(
            frame.origin.x + frame.size.width / 2.,
            frame.origin.y + frame.size.height / 2.,
        );
        display_at(center).is_some_and(|display| {
            matches_display_frame(frame, unsafe { CGDisplayBounds(display) })
        })
    })
}

fn contains_menu(list: Cf) -> bool {
    // kCGPopUpMenuWindowLevelKey. Menubars, tooltips and our preview are distinct.
    let menu_level = i64::from(unsafe { CGWindowLevelForKey(11) });
    array(list).any(|info| {
        number(get(info, ns_string!("kCGWindowLayer"))) == Some(menu_level)
            && !crate::accessibility::decimal(get(info, ns_string!("kCGWindowAlpha")))
                .is_some_and(|alpha| alpha <= 0.)
    })
}
#[cfg(test)]
pub fn inspect_menu_open() -> Option<bool> {
    compositor_list(1 | 16, 0).map(|list| contains_menu(list.0))
}
pub fn bounds(id: u32) -> Option<NSRect> {
    let api = api()?;
    let mut frame = NSRect::ZERO;
    (unsafe { (api.bounds)((api.connection)(), id, &mut frame) } == 0 && valid(frame))
        .then_some(frame)
}

/// Read the owner of one exact native window, without hit-testing its old position.
pub(crate) fn owner_pid(id: u32) -> Option<i32> {
    let list = compositor_list(1 << 3, id)?;
    exact_window_row(list.0, id).map(|(pid, _)| pid)
}
/// A transfer can end on a hidden Space. IncludingWindow can omit those
/// windows, even when they still appear in the session-wide inventory.
/// Ask Quartz for the exact ID without inferring visibility from ownership.
pub(crate) fn transfer_owner_pid(id: u32) -> Option<i32> {
    if id == 0 {
        return None;
    }
    let ids = Owned::new(unsafe { CFArrayCreateMutable(ptr::null(), 1, ptr::null()) })?;
    // The Quartz window list contains raw CGWindowIDs, not CF objects.
    unsafe { CFArrayAppendValue(ids.0, id as usize as Cf) };
    let list = Owned::new(unsafe { CGWindowListCreateDescriptionFromArray(ids.0) })?;
    exact_window_row(list.0, id).map(|(pid, _)| pid)
}
/// The row is borrowed from the retained native response.
fn exact_window_row(list: Cf, id: u32) -> Option<(i32, Cf)> {
    let mut rows = crate::accessibility::checked_array(list)?;
    if rows.len() != 1 {
        return None;
    }
    let info = rows.next()?;
    let (pid, window) = compositor_identity(info)?;
    (pid > 0 && window == id).then_some((pid, info))
}

pub(crate) struct VisibleWindow {
    pub frame: NSRect,
    pub normal_level: bool,
}

pub(super) fn owned_visible_frame(pid: i32, id: u32) -> Option<NSRect> {
    owned_visible_window(pid, id).map(|w| w.frame)
}

/// Read geometry and level from the same authoritative Quartz row. Some
/// floating panels report AXStandardWindow but the Dock cannot carry them.
pub(crate) fn owned_visible_window(pid: i32, id: u32) -> Option<VisibleWindow> {
    let list = compositor_list(1 << 3, id)?;
    visible_owned_row(list.0, pid, id)
}

fn visible_owned_row(list: Cf, pid: i32, id: u32) -> Option<VisibleWindow> {
    let (owner, info) = exact_window_row(list, id)?;
    if owner != pid || !snapshot_onscreen(get(info, ns_string!("kCGWindowIsOnscreen")))? {
        return None;
    }
    Some(VisibleWindow {
        frame: visible_window_frame(info).filter(|r| valid(*r))?,
        normal_level: number(get(info, ns_string!("kCGWindowLayer"))) == Some(0),
    })
}
/// An empty *successful* per-ID query is valid for a window in the Dock.
/// A failed query, ID reuse, or unknown visibility must never confirm minimization.
pub(crate) fn confirmed_offscreen(pid: i32, id: u32) -> bool {
    pid > 0
        && id != 0
        && compositor_list(1 << 3, id).is_some_and(|list| offscreen_row(list.0, pid, id))
}

fn offscreen_row(list: Cf, pid: i32, id: u32) -> bool {
    let Some(mut rows) = crate::accessibility::checked_array(list) else {
        return false;
    };
    match rows.next() {
        None => true,
        Some(info) => {
            rows.len() == 0
                && compositor_identity(info) == Some((pid, id))
                && snapshot_onscreen(get(info, ns_string!("kCGWindowIsOnscreen"))) == Some(false)
        }
    }
}

/// Verify all extras in one Quartz request, even for an empty saved desktop.
/// Quartz takes raw CGWindowIDs (not CFNumbers) and can omit windows in the Dock.
pub(crate) fn unconfirmed_offscreen(
    mut targets: impl ExactSizeIterator<Item = (i32, u32)>,
) -> Option<u32> {
    let count = targets.len();
    let first = targets.next()?;
    if count == 1 {
        return (!confirmed_offscreen(first.0, first.1)).then_some(first.1);
    }
    let Some(ids) =
        Owned::new(unsafe { CFArrayCreateMutable(ptr::null(), count as isize, ptr::null()) })
    else {
        return Some(first.1);
    };
    let mut owners = std::collections::HashMap::with_capacity(count);
    for (pid, id) in std::iter::once(first).chain(targets) {
        if id == 0 || pid <= 0 || owners.insert(id, pid).is_some() {
            return Some(id);
        }
        unsafe { CFArrayAppendValue(ids.0, id as usize as Cf) };
    }
    let Some(list) = Owned::new(unsafe { CGWindowListCreateDescriptionFromArray(ids.0) }) else {
        return Some(first.1);
    };
    let Some(rows) = crate::accessibility::checked_array(list.0) else {
        return Some(first.1);
    };
    for info in rows {
        let Some((pid, id)) = compositor_identity(info) else {
            return Some(first.1);
        };
        match owners.remove(&id) {
            Some(owner)
                if owner == pid
                    && snapshot_onscreen(get(info, ns_string!("kCGWindowIsOnscreen")))
                        == Some(false) => {}
            Some(_) => return Some(id),
            None => return Some(first.1), // Unexpected or duplicate row.
        }
    }
    None
}

/// Ordered-in is distinct from onscreen: a window on another Space remains
/// ordered-in, while an application's orderOut really withdraws its window.
pub fn ordered_in(id: u32) -> Option<bool> {
    let api = api()?;
    let read = api.ordered?;
    let mut ordered = 0u8;
    (unsafe { read((api.connection)(), id, &mut ordered) } == 0).then_some(ordered != 0)
}
pub fn corner_radius(id: u32) -> f64 {
    let read = || unsafe {
        let api = api()?;
        let radii = api.radii?;
        let id: Retained<AnyObject> = msg_send![class!(NSNumber),numberWithUnsignedInt:id];
        let ids: Retained<AnyObject> = msg_send![class!(NSArray),arrayWithObject:&*id];
        let query = Owned::new((api.query)(
            (api.connection)(),
            Retained::as_ptr(&ids).cast(),
            0,
        ))?;
        let iterator = Owned::new((api.iterator)(query.0))?;
        if !(api.advance)(iterator.0) {
            return None;
        }
        let values = Owned::new(radii(iterator.0))?;
        let n = number(array(values.0).next()?)?;
        (0..=80).contains(&n).then_some(n as f64)
    };
    read().unwrap_or(10.)
}
fn update_subscription(
    confirmed: &mut Option<Vec<u32>>,
    ids: Vec<u32>,
    request: impl FnOnce(&[u32]) -> bool,
) {
    if confirmed.as_ref() != Some(&ids) {
        *confirmed = request(&ids).then_some(ids);
    }
}
fn watch(mut ids: Vec<u32>, target: u32) {
    ids.sort_unstable();
    ids.dedup(); // Stacking changes do not change the notification subscription.
    TARGET.store(
        if ids.binary_search(&target).is_ok() {
            target
        } else {
            0
        },
        Ordering::Release,
    );
    tile_events::watch_border(ids);
}
pub fn set_border(id: u32) {
    BORDER.store(id, Ordering::Release);
}
pub fn native_tracking() -> bool {
    tile_events::border_covered()
}
pub fn stop() {
    if !ENABLED.swap(false, Ordering::AcqRel) {
        return;
    }
    watch(Vec::new(), 0);
}
extern "C" fn notification(event: u32, data: *const c_void, len: usize, _: *mut c_void) {
    let target = TARGET.load(Ordering::Acquire);
    let id = if !data.is_null() && len >= 4 {
        Some(unsafe { ptr::read_unaligned(data.cast::<u32>()) })
    } else {
        None
    };
    let border = BORDER.load(Ordering::Acquire);
    tile_events::compositor(event, id, border);
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    let flag = classify_event(event, id, target, border);
    if flag == 0 {
        return;
    }
    // Translation changes no pixels. No AppKit hop or CA commit is necessary.
    if flag == 1 && event == 806 {
        move_border(target); // Translation now also needs an updated clipping mask.
    }
    enqueue(flag);
}

// AX and compositor notifications share one pending main-queue delivery.
pub fn queue_accessibility_event(focus_changed: bool) {
    if focus_changed {
        crate::ui::keyboard_focus_changed();
    }
    enqueue(16 | if focus_changed { 2 } else { 0 });
}
fn enqueue(flag: u32) {
    PENDING.fetch_or(flag, Ordering::AcqRel);
    if !QUEUED.swap(true, Ordering::AcqRel) {
        unsafe {
            dispatch_async_f(ptr::addr_of!(_dispatch_main_q), ptr::null_mut(), deliver);
        }
    }
}
fn classify_event(event: u32, id: Option<u32>, target: u32, border: u32) -> u32 {
    if border != 0 && id == Some(border) {
        return 0; // Own-panel lifecycle/stacking cannot feed back into the border.
    }
    match event {
        // Creation/closure must work even while no target exists yet.
        1325 | 1326 => 2 | 4,
        806 | 807 if target != 0 && id == Some(target) => 1,
        804 | 806 | 807 | 808 | 815 | 816 | 723 if target != 0 => 8,
        // Stacking notifications include the effect of ordering our own border.
        // They are output, not a focus source. Real focus/visibility changes are
        // delivered by AXObserver and NSWorkspace, with lifecycle events above.
        _ => 0,
    }
}

fn move_border(target: u32) -> bool {
    let border = BORDER.load(Ordering::Acquire);
    if border == 0 {
        return false;
    }
    let Some(api) = api() else {
        return false;
    };
    let Some(move_window) = api.move_window else {
        return false;
    };
    let Some(frame) = bounds(target) else {
        return false;
    };
    unsafe { move_window((api.connection)(), border, &frame.origin) == 0 }
}

pub(crate) fn visible_stack() -> Option<Vec<(i32, u32)>> {
    let list = compositor_list(1 | 16, 0)?;
    Some(array(list.0).filter_map(compositor_identity).collect())
}

pub(crate) fn window_above(front: u32, back: u32) -> Option<bool> {
    let list = compositor_list(1 | 16, 0)?;
    let mut ids = array(list.0)
        .filter_map(window_id)
        .filter(|id| *id == front || *id == back);
    let first = ids.next()?;
    ids.next().map(|_| first == front)
}

/// Geometry and clipping must come from the same compositor snapshot.
pub fn visible_border_regions(target: u32, border: u32) -> Option<(NSRect, Vec<NSRect>)> {
    let list = compositor_list(1 | 16, 0)?;
    observe_presentation(list.0);
    if crate::desktop_mode::active() {
        return None;
    }
    let visible_spaces: Vec<_> = crate::spaces::visible_desktops()
        .into_iter()
        .map(|(_, space)| space)
        .collect();
    regions_from_list(
        list.0,
        target,
        border,
        &visible_spaces,
        crate::spaces::window_space,
        passes_mouse_events,
    )
}

fn passes_mouse_events(window: u32) -> bool {
    let Some(api) = api() else { return false };
    let Some(query) = api.window_tags else {
        return false;
    };
    let mut tags = [0u32; 2];
    let status = unsafe { query((api.connection)(), window, tags.as_mut_ptr(), 64) };
    // kCGSIgnoreForEventsTagBit. A click-through HUD is not an
    // interactive window and its enclosing rectangle must not erase the border.
    status == 0 && tags[0] & (1 << 9) != 0
}

// WindowServer orders this immutable list front to back. Locate the target
// first so disjoint windows never require a synchronous Space lookup.
fn regions_from_list(
    list: Cf,
    target: u32,
    border: u32,
    visible: &[u64],
    mut space: impl FnMut(u32) -> Option<u64>,
    mut passes_events: impl FnMut(u32) -> bool,
) -> Option<(NSRect, Vec<NSRect>)> {
    if target == border {
        return None;
    }
    let (at, info) = array(list)
        .enumerate()
        .find(|(_, info)| window_id(*info) == Some(target))?;
    let frame = visible_window_frame(info)?;
    let mut on_screen =
        |id| visible.is_empty() || crate::focus::in_visible_space(space(id), visible);
    if !valid(frame) || !on_screen(target) {
        return None;
    }
    let occluders = array(list).take(at).filter_map(|info| {
        let id = window_id(info)?;
        if id == border || !(0..=3).contains(&number(get(info, ns_string!("kCGWindowLayer")))?) {
            return None;
        }
        let candidate = visible_window_frame(info)?;
        let overlap = crate::border::intersection(frame, candidate)?;
        (on_screen(id) && !(overlap == frame && passes_events(id))).then_some(candidate)
    });
    Some((frame, crate::border::visible_regions(frame, occluders)))
}

fn window_id(info: Cf) -> Option<u32> {
    u32::try_from(number(get(info, ns_string!("kCGWindowNumber")))?)
        .ok()
        .filter(|&id| id != 0)
}
fn visible_window_frame(info: Cf) -> Option<NSRect> {
    if crate::accessibility::decimal(get(info, ns_string!("kCGWindowAlpha")))
        .is_some_and(|alpha| alpha <= 0.)
    {
        return None;
    }
    row_bounds(info)
}
extern "C" fn deliver(_: *mut c_void) {
    let flags = PENDING.swap(0, Ordering::AcqRel);
    let tiles = (flags & tile_events::TILE != 0).then(tile_events::take);
    let delivered = flags == 0
        || objc2::rc::autoreleasepool(|_| {
            let batch = tiles
                .as_ref()
                .map(|(_, batch)| batch)
                .unwrap_or(&tile_events::EMPTY);
            let _cause = trace::enter(batch.trace);
            crate::ui::window_server_event(
                flags & 2 != 0,
                flags & 4 != 0,
                flags & 16 != 0,
                batch,
                flags & !tile_events::TILE != 0,
            )
        });
    if !delivered {
        if let Some((epoch, batch)) = &tiles {
            tile_events::restore(*epoch, batch);
        }
        PENDING.fetch_or(flags, Ordering::AcqRel);
    }
    QUEUED.store(false, Ordering::Release);
    // Include notifications emitted during the callback. A borrowed App gets
    // one delayed retry, not a busy dispatch loop or one task per notification.
    if PENDING.load(Ordering::Acquire) != 0 && !QUEUED.swap(true, Ordering::AcqRel) {
        unsafe {
            if delivered {
                dispatch_async_f(ptr::addr_of!(_dispatch_main_q), ptr::null_mut(), deliver);
            } else {
                dispatch_after_f(
                    dispatch_time(0, 10_000_000),
                    ptr::addr_of!(_dispatch_main_q),
                    ptr::null_mut(),
                    deliver,
                );
            }
        }
    }
}

/// Visible normal windows, including occluded windows. Excludes our UI/overlays.
pub fn tile_windows() -> Vec<(i32, u32, NSRect)> {
    try_tile_windows().unwrap_or_default()
}

/// Preserve query failure separately from a successfully observed empty desktop.
pub fn try_tile_windows() -> Option<Vec<(i32, u32, NSRect)>> {
    let Some(list) = compositor_list(1 | 16, 0) else {
        tile_events::missing_inventory();
        return None;
    };
    let (mode, windows) = layout_snapshot(list.0);
    crate::desktop_mode::observe_compositor(mode);
    if crate::desktop_mode::active() {
        return None;
    }
    tile_events::observe_ids(&windows);
    Some(windows)
}

fn compositor_identity(info: Cf) -> Option<(i32, u32)> {
    let pid = i32::try_from(number(get(info, ns_string!("kCGWindowOwnerPID")))?).ok()?;
    let id = window_id(info)?;
    (pid >= 0).then_some((pid, id))
}

/// Read one row's bounds dictionary; None means this row published no geometry.
fn row_bounds(info: Cf) -> Option<NSRect> {
    let dictionary = get(info, ns_string!("kCGWindowBounds"));
    if !crate::accessibility::is_dictionary(dictionary) {
        return None;
    }
    let mut frame = NSRect::ZERO;
    unsafe { CGRectMakeWithDictionaryRepresentation(dictionary, &mut frame) }.then_some(frame)
}

fn tiling_row(info: Cf, own_pid: i32) -> Option<(i32, u32, NSRect)> {
    // Ignore overlays before reading bounds or identity.
    // Layer 0 must be positively known; an unreported layer is not a tile.
    if number(get(info, ns_string!("kCGWindowLayer"))) != Some(0) {
        return None;
    }
    normal_tile(info, own_pid)
}

fn normal_tile(info: Cf, own_pid: i32) -> Option<(i32, u32, NSRect)> {
    let (pid, id) = compositor_identity(info)?;
    if pid == 0 || pid == own_pid {
        return None;
    }
    Some((pid, id, row_bounds(info).filter(|frame| valid(*frame))?))
}

/// A press may beat the creation notification. Avoid a full inventory for
/// clicks on menus, system panels and other non-tile recipients.
pub(crate) fn new_tile_recipient(pid: i32, id: u32) -> bool {
    let Some(list) = compositor_list(1 << 3, id) else {
        return false;
    };
    array(list.0).any(|info| {
        snapshot_onscreen(get(info, ns_string!("kCGWindowIsOnscreen"))) == Some(true)
            && tiling_row(info, std::process::id() as i32)
                .is_some_and(|(owner, window, _)| (owner, window) == (pid, id))
    })
}

// Read each row and layer once. No inventory is published if a protected
// surface appears anywhere in the list, even after ordinary windows.
type LayoutRows = Vec<(i32, u32, NSRect)>;
fn layout_snapshot(list: Cf) -> (crate::desktop_mode::Mode, LayoutRows) {
    let own = std::process::id() as i32;
    let mut rows = Vec::new();
    let mode = scan_presentation(list, |info| {
        if let Some(row) = normal_tile(info, own) {
            rows.push(row);
        }
    });
    if mode != crate::desktop_mode::Mode::Normal {
        rows.clear();
    }
    (mode, rows)
}

/// Compositor identities include offscreen/minimized windows. Avoid synchronous
/// AX calls into background apps just to discover that their windows still exist.
pub fn all_window_ids() -> Option<std::collections::HashSet<(i32, u32)>> {
    let list = compositor_list(16, 0)?;
    crate::accessibility::checked_array(list.0)?
        .map(compositor_identity)
        .collect()
}
pub struct TransitionWindow {
    pub pid: i32,
    pub id: u32,
    pub layer: i64,
    pub onscreen: bool,
    pub frame: Option<NSRect>,
}
/// One coherent list includes windows still arriving from an inactive Space.
/// Onscreen-only queries cannot establish complete destination membership.
pub fn transition_windows() -> Option<Vec<TransitionWindow>> {
    let list = compositor_list(16, 0)?;
    Some(
        crate::accessibility::checked_array(list.0)?
            .filter_map(|info| {
                let (pid, id) = compositor_identity(info)?;
                let layer = number(get(info, ns_string!("kCGWindowLayer")))?;
                // WindowServer omits this optional key for offscreen windows.
                let onscreen = snapshot_onscreen(get(info, ns_string!("kCGWindowIsOnscreen")))?;
                let frame = row_bounds(info).filter(|r| valid(*r));
                Some(TransitionWindow {
                    pid,
                    id,
                    layer,
                    onscreen,
                    frame,
                })
            })
            .collect(),
    )
}

fn snapshot_onscreen(value: Cf) -> Option<bool> {
    if value.is_null() {
        Some(false)
    } else {
        crate::accessibility::boolean(value)
    }
}

fn presentation_window(
    owner: Cf,
    layer: i64,
    alpha: Option<f64>,
    frame: NSRect,
    screens: &[NSRect],
) -> crate::desktop_mode::Mode {
    use crate::desktop_mode::Mode;
    if !crate::accessibility::equals_text(owner, "WindowManager") || alpha.is_some_and(|a| a <= 0.)
    {
        return Mode::Normal;
    }
    let fullscreen = screens.iter().any(|screen| {
        let width = (frame.origin.x + frame.size.width).min(screen.origin.x + screen.size.width)
            - frame.origin.x.max(screen.origin.x);
        let height = (frame.origin.y + frame.size.height).min(screen.origin.y + screen.size.height)
            - frame.origin.y.max(screen.origin.y);
        width.max(0.) * height.max(0.) >= screen.size.width * screen.size.height * 0.9
    });
    if !fullscreen {
        return Mode::Normal;
    }
    match layer {
        18 => Mode::Desktop,
        19 | 1500 => Mode::Overview,
        _ => Mode::Normal,
    }
}
fn presentation_screen_bounds(
    screens: &[crate::native::ScreenGeometry],
    main_display: u32,
) -> Vec<NSRect> {
    // screen_configuration is sorted by display ID, not by which display
    // defines the global origin shared by CGWindowList and AX.
    let Some(main) = screens.iter().find(|screen| screen.id == main_display) else {
        return Vec::new();
    };
    screens
        .iter()
        .map(|screen| crate::tiling::ax_screen_rect(screen.frame, main.frame.size.height))
        .collect()
}

// Only on-screen snapshots enter this function. Ignore placeholders, fully
// transparent backing windows and stale XPC processes with no visible panel.
fn authentication_panel(info: Cf, owner: Cf) -> bool {
    let Some(expected) =
        crate::accessibility::with_string(owner, crate::system_panels::agent_identifier).flatten()
    else {
        return false;
    };
    let Some((pid, _)) = compositor_identity(info) else {
        return false;
    };
    pid > 0
        && visible_metadata(info)
        && row_bounds(info).is_some_and(valid)
        && crate::system_panels::owner_matches(
            expected,
            crate::tile_rules::application_id(pid).as_deref(),
        )
}

fn presentation_from_list(list: Cf) -> crate::desktop_mode::Mode {
    scan_presentation(list, |_| {})
}

fn scan_presentation(list: Cf, mut normal: impl FnMut(Cf)) -> crate::desktop_mode::Mode {
    use crate::desktop_mode::Mode;
    let mut screens = None;
    let mut mode = Mode::Normal;
    for info in array(list) {
        let Some(layer) = number(get(info, ns_string!("kCGWindowLayer"))) else {
            continue;
        };
        if layer < 0 {
            continue;
        }
        let owner = get(info, ns_string!("kCGWindowOwnerName"));
        if authentication_panel(info, owner) {
            return Mode::Authentication;
        }
        if layer == 0 {
            normal(info);
            continue;
        }
        if ![18, 19, 1500].contains(&layer) {
            continue;
        }
        if !crate::accessibility::equals_text(owner, "WindowManager") {
            continue;
        }
        let Some(frame) = row_bounds(info) else {
            continue;
        };
        let screens = screens.get_or_insert_with(|| {
            presentation_screen_bounds(&crate::native::screen_configuration(), unsafe {
                CGMainDisplayID()
            })
        });
        let candidate = presentation_window(
            owner,
            layer,
            crate::accessibility::decimal(get(info, ns_string!("kCGWindowAlpha"))),
            frame,
            screens,
        );
        if candidate == Mode::Desktop || (mode == Mode::Normal && candidate == Mode::Overview) {
            mode = candidate;
        }
    }
    mode
}
fn observe_presentation(list: Cf) {
    crate::desktop_mode::observe_compositor(presentation_from_list(list));
}
pub fn presentation_mode() -> Option<crate::desktop_mode::Mode> {
    trace::count(Counter::PresentationRead);
    compositor_list(1 | 16, 0).map(|list| presentation_from_list(list.0))
}
pub fn visible_normal_window_ids() -> Option<std::collections::HashSet<(i32, u32)>> {
    let list = compositor_list(1 | 16, 0)?;
    Some(
        array(list.0)
            .filter_map(|info| {
                if number(get(info, ns_string!("kCGWindowLayer"))) != Some(0) {
                    return None;
                }
                compositor_identity(info)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    /// One real JSON-parsed compositor list exercising every malformed-row
    /// shape: unknown layer, missing bounds, ownerless row, negative id,
    /// oversized id, plus well-formed onscreen and offscreen windows.
    fn fixture_list(json: &str) -> Retained<AnyObject> {
        use crate::native::Obj;
        use objc2_foundation::NSString;
        unsafe {
            let text = NSString::from_str(json);
            let data: Obj = msg_send![&*text, dataUsingEncoding:4usize];
            let value: Option<Retained<AnyObject>> = msg_send![class!(NSJSONSerialization), JSONObjectWithData:data, options:0usize, error:ptr::null_mut::<Obj>()];
            value.expect("JSON fixture")
        }
    }

    const FIXTURE: &str = r#"[
        {"kCGWindowNumber":20,"kCGWindowOwnerPID":7,"kCGWindowLayer":0,"kCGWindowIsOnscreen":true,
         "kCGWindowBounds":{"X":0,"Y":30,"Width":800,"Height":600}},
        {"kCGWindowNumber":21,"kCGWindowOwnerPID":8,"kCGWindowIsOnscreen":true,
         "kCGWindowBounds":{"X":900,"Y":30,"Width":600,"Height":400}},
        {"kCGWindowNumber":-1,"kCGWindowOwnerPID":9,"kCGWindowLayer":0,
         "kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":100}},
        {"kCGWindowNumber":22,"kCGWindowOwnerPID":10,"kCGWindowLayer":0,"kCGWindowIsOnscreen":true},
        {"kCGWindowNumber":26,"kCGWindowOwnerPID":9,"kCGWindowLayer":0,"kCGWindowBounds":"missing"},
        {"kCGWindowNumber":20,"kCGWindowOwnerPID":4294967303,"kCGWindowLayer":0,
         "kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":100}},
        {"kCGWindowNumber":23,"kCGWindowOwnerPID":0,"kCGWindowLayer":0,
         "kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":100}},
        {"kCGWindowNumber":4294967296,"kCGWindowOwnerPID":12,"kCGWindowLayer":0,
         "kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":100}},
        {"kCGWindowNumber":24,"kCGWindowOwnerPID":11,"kCGWindowLayer":0,"kCGWindowIsOnscreen":false,
         "kCGWindowBounds":{"X":0,"Y":0,"Width":1280,"Height":800}}]"#;

    #[test]
    fn authentication_prompt_above_ordinary_app_pauses_even_without_key_window() {
        objc2::rc::autoreleasepool(|_| {
            let fixture = fixture_list(
                r#"[
                {"kCGWindowNumber":10,"kCGWindowOwnerPID":2147483646,"kCGWindowLayer":3,"kCGWindowOwnerName":"coreautha","kCGWindowIsOnscreen":true,
                "kCGWindowBounds":{"X":-800,"Y":230,"Width":380,"Height":265}},
                {"kCGWindowNumber":11,"kCGWindowOwnerPID":9,"kCGWindowLayer":0,"kCGWindowOwnerName":"Safari","kCGWindowIsOnscreen":true,
                "kCGWindowBounds":{"X":-1370,"Y":0,"Width":1300,"Height":998}}
            ]"#,
            );
            let mode = presentation_from_list(Retained::as_ptr(&fixture).cast());
            assert_eq!(mode, crate::desktop_mode::Mode::Authentication);
            assert!(
                layout_snapshot(Retained::as_ptr(&fixture).cast())
                    .1
                    .is_empty()
            );
        });
    }

    #[test]
    fn authentication_requires_a_real_visible_panel_not_a_title_or_background_process() {
        use crate::desktop_mode::Mode;
        objc2::rc::autoreleasepool(|_| {
            let row = r#"[{"kCGWindowNumber":77,"kCGWindowOwnerPID":2147483646,"kCGWindowLayer":0,
                "kCGWindowOwnerName":"SecurityAgent","kCGWindowName":"coreautha",
                "kCGWindowIsOnscreen":true,"kCGWindowAlpha":1.0,
                "kCGWindowBounds":{"X":-1000,"Y":60,"Width":380,"Height":265}}]"#;
            let classify = |data: &str| {
                let fixture = fixture_list(data);
                presentation_from_list(Retained::as_ptr(&fixture).cast())
            };
            assert_eq!(classify(row), Mode::Authentication);
            for (from, to) in [
                ("SecurityAgent", "Finder"),
                ("SecurityAgent", "App Store"),
                ("SecurityAgent", "NotificationCenter"),
                ("SecurityAgent", "SecurityAgent Plus"),
                ("true", "false"),
                ("1.0", "0.0"),
                ("380", "1"),
                ("265", "0"),
                ("2147483646", "0"),
                ("77", "0"),
                (r#"Layer":0"#, r#"Layer":-1"#),
            ] {
                assert_eq!(
                    classify(&row.replace(from, to)),
                    Mode::Normal,
                    "{from} -> {to}"
                );
            }
            assert_eq!(classify("[]"), Mode::Normal);
        });
    }

    #[test]
    fn contradictory_visibility_cannot_claim_a_pointer_target_or_pause_the_desktop() {
        objc2::rc::autoreleasepool(|_| {
            let row = r#"[{"kCGWindowNumber":3,"kCGWindowOwnerPID":2147483646,"kCGWindowLayer":0,
                "kCGWindowOwnerName":"SecurityAgent","kCGWindowIsOnscreen":true,"kCGWindowAlpha":1.0,
                "kCGWindowBounds":{"X":0,"Y":0,"Width":380,"Height":265}}]"#;
            for (from, to) in [
                ("true", "false"),
                ("true", "1"),
                ("true", "null"),
                ("1.0", "null"),
                ("1.0", "0.0"),
                ("1.0", "false"),
            ] {
                let fixture = fixture_list(&row.replace(from, to));
                let list = Retained::as_ptr(&fixture).cast();
                assert!(
                    pointer_rows(list, NSPoint::new(5., 5.), 0, |_| true)
                        .next()
                        .is_none(),
                    "{from} to {to}"
                );
                assert_eq!(
                    presentation_from_list(list),
                    crate::desktop_mode::Mode::Normal,
                    "{from} to {to}"
                );
            }
        });
    }

    #[test]
    #[ignore = "CPU-only comparison of visible layout and presentation scans"]
    fn benchmark_visible_inventory() {
        objc2::rc::autoreleasepool(|_| {
            for n in [8, 32, 128] {
                let rows: Vec<_> = (1..=n).map(|id| format!(r#"{{"kCGWindowNumber":{id},"kCGWindowOwnerPID":2147483646,"kCGWindowLayer":{},"kCGWindowOwnerName":"Editor","kCGWindowIsOnscreen":true,"kCGWindowAlpha":1.0,"kCGWindowBounds":{{"X":0,"Y":0,"Width":820,"Height":492}}}}"#, id%3)).collect();
                let fixture = fixture_list(&format!("[{}]", rows.join(",")));
                let list = Retained::as_ptr(&fixture).cast();
                let mut times = [0; 9];
                for t in &mut times {
                    let start = std::time::Instant::now();
                    for _ in 0..1000 {
                        std::hint::black_box(layout_snapshot(list));
                    }
                    *t = start.elapsed().as_nanos() / 1000;
                }
                times.sort_unstable();
                println!("inventory n={n} median_ns={}", times[4]);
            }
        });
    }

    #[test]
    fn overlapping_pointer_hits_stop_at_the_corroborated_window() {
        objc2::rc::autoreleasepool(|_| {
            let pid = std::process::id() as i32 + 1;
            let rows: Vec<_> = (1..=64)
                .map(|id| format!(r#"{{"kCGWindowNumber":{id},"kCGWindowOwnerPID":{pid},"kCGWindowLayer":0,"kCGWindowBounds":{{"X":0,"Y":0,"Width":160,"Height":90}}}}"#))
                .collect();
            let fixture = fixture_list(&format!("[{}]", rows.join(",")));
            let list = Retained::as_ptr(&fixture).cast();
            let point = NSPoint::new(10., 10.);
            let reads = std::cell::Cell::new(0);
            let hits = || {
                pointer_rows(list, point, 0, |_| {
                    reads.set(reads.get() + 1);
                    true
                })
            };
            assert_eq!(hits().count(), 64);
            assert_eq!(reads.replace(0), 64);
            let mut rows = hits();
            let (owner, id, frame) = rows.next().unwrap();
            assert_eq!(
                (owner, id, frame),
                (pid, 1, crate::native::rect(0., 0., 160., 90.))
            );
            assert_eq!(reads.get(), 1);
            let target = crate::focus::pointer_target(
                (owner, id),
                rows.map(|(p, i, _)| (p, i)),
                pid,
                Some(3),
            );
            assert_eq!(target, (pid, 3));
            assert_eq!(reads.get(), 3);
        });
    }

    #[test]
    fn pointer_skips_other_spaces_and_never_targets_through_our_panels() {
        objc2::rc::autoreleasepool(|_| {
            let own = std::process::id();
            let pid = own + 1;
            let rows = fixture_list(&format!(
                r#"[
                {{"kCGWindowNumber":1,"kCGWindowOwnerPID":{pid},"kCGWindowLayer":0,"kCGWindowBounds":{{"X":0,"Y":0,"Width":100,"Height":100}}}},
                {{"kCGWindowNumber":2,"kCGWindowOwnerPID":{own},"kCGWindowLayer":0,"kCGWindowBounds":{{"X":0,"Y":0,"Width":30,"Height":30}}}},
                {{"kCGWindowNumber":3,"kCGWindowOwnerPID":{pid},"kCGWindowLayer":0,"kCGWindowBounds":{{"X":0,"Y":0,"Width":100,"Height":100}}}}
            ]"#
            ));
            let list = Retained::as_ptr(&rows).cast();
            let point = NSPoint::new(10., 10.);
            let hits = |border, hidden| {
                pointer_rows(list, point, border, move |id| id != hidden)
                    .map(|(_, id, _)| id)
                    .collect::<Vec<_>>()
            };
            assert_eq!(hits(0, 0), [1]);
            assert!(hits(0, 1).is_empty());
            assert_eq!(hits(2, 1), [3]); // Click-through border, not settings.
        });
    }

    #[test]
    fn malformed_compositor_rows_do_not_suppress_valid_tiles() {
        use crate::native::rect;
        objc2::rc::autoreleasepool(|_| {
            let objects = fixture_list(FIXTURE);
            let list = Retained::as_ptr(&objects).cast();
            // Tiles: only rows with an exact identity, a positively normal
            // layer and usable geometry. The unknown layer, the missing
            // bounds, the ownerless row and both bad ids cost themselves.
            assert_eq!(
                layout_snapshot(list).1,
                [
                    (7, 20, rect(0., 30., 800., 600.)),
                    (11, 24, rect(0., 0., 1280., 800.))
                ]
            );
        });
    }

    #[test]
    fn borderless_video_matches_its_physical_display_but_a_maximized_window_does_not() {
        use super::matches_display_frame;
        use crate::native::rect;
        let main = rect(0., 0., 1920., 1080.);
        let portrait = rect(-900., -150., 900., 1600.);
        assert!(matches_display_frame(portrait, portrait));
        assert!(matches_display_frame(
            rect(-899.5, -150., 899.5, 1599.5),
            portrait
        ));
        assert!(!matches_display_frame(portrait, main));
        assert!(!matches_display_frame(
            rect(-900., -126., 900., 1576.),
            portrait
        ));
        assert!(!matches_display_frame(
            rect(-900., -150., 2820., 1600.),
            portrait
        ));
    }

    #[test]
    fn failed_window_subscription_can_recover_without_a_focus_change() {
        let mut confirmed = Some(vec![1]);
        super::update_subscription(&mut confirmed, vec![1, 2], |_| false);
        assert!(confirmed.is_none(), "geometry needs AX fallback");
        super::update_subscription(&mut confirmed, vec![1, 2], |ids| ids == [1, 2]);
        assert_eq!(confirmed.as_deref(), Some([1, 2].as_slice()));
        super::update_subscription(&mut confirmed, vec![1, 2], |_| panic!("already subscribed"));
    }

    #[test]
    fn minimization_needs_a_valid_empty_or_owned_offscreen_row() {
        objc2::rc::autoreleasepool(|_| {
            assert!(!offscreen_row(ptr::null(), 7, 42));
            for (json, confirmed) in [
                (r#"{}"#, false),
                (r#"[]"#, true),
                (r#"[{}]"#, false),
                (r#"[{"kCGWindowNumber":42,"kCGWindowOwnerPID":7}]"#, true),
                (r#"[{"kCGWindowNumber":42,"kCGWindowOwnerPID":8}]"#, false),
                (r#"[{"kCGWindowNumber":43,"kCGWindowOwnerPID":7}]"#, false),
                (
                    r#"[{"kCGWindowNumber":42,"kCGWindowOwnerPID":7},{}]"#,
                    false,
                ),
                (
                    r#"[{"kCGWindowNumber":42,"kCGWindowOwnerPID":7,"kCGWindowIsOnscreen":1}]"#,
                    false,
                ),
                (
                    r#"[{"kCGWindowNumber":42,"kCGWindowOwnerPID":7,"kCGWindowIsOnscreen":true,"kCGWindowAlpha":0}]"#,
                    false,
                ),
            ] {
                let fixture = fixture_list(json);
                assert_eq!(
                    offscreen_row(Retained::as_ptr(&fixture).cast(), 7, 42),
                    confirmed,
                    "{json}"
                );
            }
        });
    }

    #[test]
    fn offscreen_metadata_omits_boolean_and_malformed_values_are_rejected() {
        use super::*;
        objc2::rc::autoreleasepool(|_| unsafe {
            assert_eq!(snapshot_onscreen(std::ptr::null()), Some(false));
            for expected in [false, true] {
                let value: Retained<AnyObject> =
                    msg_send![class!(NSNumber), numberWithBool:expected];
                assert_eq!(
                    snapshot_onscreen(Retained::as_ptr(&value).cast()),
                    Some(expected)
                );
            }
            let value: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithInt:1_i32];
            assert_eq!(snapshot_onscreen(Retained::as_ptr(&value).cast()), None);
            assert_eq!(
                snapshot_onscreen(ns_string!("true") as *const _ as Cf),
                None
            );
        });
    }
    #[test]
    fn only_a_confirmed_normal_level_can_be_sent_through_the_dock() {
        objc2::rc::autoreleasepool(|_| {
            for (layer, normal) in [
                (r#""kCGWindowLayer":0,"#, true),
                (r#""kCGWindowLayer":3,"#, false),
                (r#""kCGWindowLayer":"0","#, false),
                ("", false),
            ] {
                let fixture = fixture_list(&format!(
                    r#"[{{"kCGWindowNumber":20,"kCGWindowOwnerPID":7,{layer}"kCGWindowIsOnscreen":true,
                         "kCGWindowBounds":{{"X":0,"Y":30,"Width":800,"Height":600}}}}]"#
                ));
                let raw = Retained::as_ptr(&fixture).cast();
                let row = visible_owned_row(raw, 7, 20).unwrap();
                assert_eq!(row.normal_level, normal);
                assert_eq!(row.frame, crate::native::rect(0., 30., 800., 600.));
                assert!(visible_owned_row(raw, 6, 20).is_none());
                assert!(visible_owned_row(raw, 7, 21).is_none());
            }
        });
    }

    #[test]
    fn transfer_ownership_requires_a_single_exact_row_even_on_hidden_spaces() {
        objc2::rc::autoreleasepool(|_| {
            for (json, expected) in [
                (r#"[{"kCGWindowOwnerPID":8,"kCGWindowNumber":10}]"#, Some(8)),
                (
                    r#"[{"kCGWindowOwnerPID":8,"kCGWindowNumber":10,"kCGWindowIsOnscreen":false}]"#,
                    Some(8),
                ),
                (r#"[{"kCGWindowOwnerPID":0,"kCGWindowNumber":10}]"#, None),
                (r#"[{"kCGWindowOwnerPID":8,"kCGWindowNumber":11}]"#, None),
                (
                    r#"[{"kCGWindowOwnerPID":8,"kCGWindowNumber":4294967306}]"#,
                    None,
                ),
                (
                    r#"[{"kCGWindowOwnerPID":8,"kCGWindowNumber":10},{"kCGWindowOwnerPID":9,"kCGWindowNumber":10}]"#,
                    None,
                ),
                ("[]", None),
                ("[null]", None),
            ] {
                let fixture = fixture_list(json);
                assert_eq!(
                    exact_window_row(Retained::as_ptr(&fixture).cast(), 10).map(|(pid, _)| pid),
                    expected
                );
            }
        });
    }

    #[test]
    #[ignore = "read-only compositor timing with a stable graphical session"]
    fn benchmark_transfer_identity() {
        use std::time::Instant;
        objc2::rc::autoreleasepool(|_| {
            let rows = super::transition_windows().expect("WindowServer");
            for visible in [true, false] {
                let Some(w) = rows.iter().find(|w| {
                    w.layer == 0
                        && w.pid > 0
                        && w.onscreen == visible
                        && w.frame.is_some()
                        && crate::spaces::window_space(w.id).is_some()
                }) else {
                    continue;
                };
                let mut census = Vec::new();
                let mut exact = Vec::new();
                for i in 0..51 {
                    for full in [i % 2 == 0, i % 2 != 0] {
                        let start = Instant::now();
                        let result = if full {
                            super::all_window_ids().is_some_and(|ids| ids.contains(&(w.pid, w.id)))
                        } else {
                            super::transfer_owner_pid(w.id) == Some(w.pid)
                        };
                        let elapsed = start.elapsed().as_nanos();
                        assert!(result, "unstable identity, full={full} visible={visible}");
                        if full {
                            census.push(elapsed);
                        } else {
                            exact.push(elapsed);
                        }
                    }
                }
                census.sort_unstable();
                exact.sort_unstable();
                println!(
                    "rows={} visible={visible} census_ns={} exact_ns={} census_p95_ns={} exact_p95_ns={}",
                    rows.len(),
                    census[25],
                    exact[25],
                    census[48],
                    exact[48]
                );
            }
        });
    }

    #[test]
    #[ignore = "read-only transition metadata diagnostic; requires an interactive desktop"]
    fn inspect_transition_snapshot() {
        let rows = super::transition_windows().expect("WindowServer snapshot");
        assert!(!rows.is_empty());
        let normal: Vec<_> = rows
            .iter()
            .filter(|w| w.layer == 0 && w.frame.is_some())
            .collect();
        println!(
            "transition_metadata total={} normal={} onscreen={} offscreen={}",
            rows.len(),
            normal.len(),
            normal.iter().filter(|w| w.onscreen).count(),
            normal.iter().filter(|w| !w.onscreen).count()
        );
        for w in normal {
            println!(
                "window pid={} id={} onscreen={} ordered={:?} space={:?}",
                w.pid,
                w.id,
                w.onscreen,
                super::ordered_in(w.id),
                crate::spaces::window_space(w.id)
            );
        }
    }
    #[test]
    fn show_desktop_is_detected_when_the_portrait_display_sorts_before_the_main_display() {
        use super::*;
        use crate::{
            desktop_mode::Mode,
            native::{ScreenGeometry, rect},
        };
        let portrait = rect(2560., -252., 1080., 1920.);
        let main = rect(0., 0., 2560., 1440.);
        let screens = [
            ScreenGeometry {
                id: 2,
                frame: portrait,
                visible: portrait,
                scale: 1.,
            },
            ScreenGeometry {
                id: 5,
                frame: main,
                visible: main,
                scale: 2.,
            },
        ];
        let bounds = presentation_screen_bounds(&screens, 5);
        let wm = ns_string!("WindowManager") as *const _ as Cf;
        for overlay in [main, rect(2560., -228., 1080., 1920.)] {
            assert_eq!(
                presentation_window(wm, 18, Some(1.), overlay, &bounds),
                Mode::Desktop
            );
        }
    }

    #[test]
    fn native_windowmanager_desktop_overlay_is_distinct_from_dock_and_small_panels() {
        use super::*;
        use crate::{desktop_mode::Mode, native::rect};
        let screens = [rect(0., 0., 1680., 1050.), rect(-900., -400., 880., 1580.)];
        let wm = ns_string!("WindowManager") as *const _ as Cf;
        let dock = ns_string!("Dock") as *const _ as Cf;
        assert_eq!(
            presentation_window(wm, 18, Some(1.), screens[0], &screens),
            Mode::Desktop
        );
        assert_eq!(
            presentation_window(wm, 18, Some(1.), screens[1], &screens),
            Mode::Desktop
        );
        assert_eq!(
            presentation_window(wm, 1500, Some(1.), screens[0], &screens),
            Mode::Overview
        );
        assert_eq!(
            presentation_window(wm, 19, Some(1.), screens[0], &screens),
            Mode::Overview
        );
        assert_eq!(
            presentation_window(dock, 20, Some(1.), screens[0], &screens),
            Mode::Normal
        );
        assert_eq!(
            presentation_window(dock, 18, Some(1.), screens[0], &screens),
            Mode::Normal
        );
        assert_eq!(
            presentation_window(wm, 18, Some(0.), screens[0], &screens),
            Mode::Normal
        );
        assert_eq!(
            presentation_window(wm, 18, Some(1.), rect(0., 0., 80., 1050.), &screens),
            Mode::Normal
        );
    }
    #[test]
    fn only_visible_popup_menus_block_focus_not_menubars_or_preview_overlays() {
        use super::*;
        objc2::rc::autoreleasepool(|_| unsafe {
            let info: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
            let list: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject:&*info];
            for (key, expected) in [(8, false), (9, false), (11, true), (15, false)] {
                let level = CGWindowLevelForKey(key);
                let level: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithInt:level];
                let _: () =
                    msg_send![&info, setObject:&*level, forKey:ns_string!("kCGWindowLayer")];
                assert_eq!(contains_menu(Retained::as_ptr(&list).cast()), expected);
            }
            let level: Retained<AnyObject> =
                msg_send![class!(NSNumber), numberWithInt:CGWindowLevelForKey(11)];
            let alpha: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble:0_f64];
            let _: () = msg_send![&info, setObject:&*level, forKey:ns_string!("kCGWindowLayer")];
            let _: () = msg_send![&info, setObject:&*alpha, forKey:ns_string!("kCGWindowAlpha")];
            assert!(!contains_menu(Retained::as_ptr(&list).cast()));
        });
    }
    #[test]
    fn ordering_feedback_on_target_or_sibling_is_not_a_focus_change() {
        for event in [804, 808, 815, 816, 723] {
            for id in [None, Some(10), Some(20), Some(40)] {
                let flags = classify_event(event, id, 10, 40);
                assert_eq!(flags & 2, 0); // Never selects/activates another window.
                assert_eq!(flags, if id == Some(40) { 0 } else { 8 });
            }
        }
        assert_eq!(classify_event(1508, None, 10, 40), 0);
        assert_eq!(classify_event(806, Some(10), 10, 40), 1);
        assert_eq!(classify_event(807, Some(10), 10, 40), 1);
    }
    #[test]
    fn own_border_events_cannot_create_a_lifecycle_feedback_loop() {
        for event in [804, 806, 807, 808, 815, 816, 723, 1325, 1326, 1508] {
            assert_eq!(classify_event(event, Some(40), 10, 40), 0);
        }
        assert_eq!(classify_event(1325, Some(41), 10, 40), 6);
        assert_eq!(classify_event(1326, Some(10), 10, 40), 6);
    }
    #[test]
    fn new_windows_are_detected_without_an_existing_border() {
        assert_eq!(classify_event(1325, None, 0, 0), 6);
        assert_eq!(classify_event(1508, None, 0, 0), 0);
        assert_eq!(classify_event(1326, None, 42, 0), 6);
    }
    #[test]
    fn focus_and_geometry_do_not_confuse_sibling_windows() {
        assert_eq!(classify_event(806, Some(10), 20, 0), 8);
        assert_eq!(classify_event(807, Some(20), 20, 0), 1);
        assert_eq!(classify_event(808, Some(10), 20, 0), 8);
        assert_eq!(classify_event(808, Some(99), 20, 0), 8);
        assert_eq!(classify_event(806, None, 20, 0), 8);
    }
    #[test]
    fn border_clipping_queries_only_overlapping_windows_above_the_target() {
        use super::*;
        use crate::native::{Obj, rect};
        objc2::rc::autoreleasepool(|_| unsafe {
            let json = ns_string!(
                r#"[
                {"kCGWindowNumber":30,"kCGWindowLayer":0,"kCGWindowBounds":{"X":100,"Y":0,"Width":20,"Height":80}},
                {"kCGWindowNumber":31,"kCGWindowLayer":5,"kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":80}},
                {"kCGWindowNumber":40,"kCGWindowLayer":0,"kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":80}},
                {"kCGWindowNumber":34,"kCGWindowLayer":0,"kCGWindowAlpha":0,"kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":80}},
                {"kCGWindowNumber":32,"kCGWindowLayer":3,"kCGWindowBounds":{"X":50,"Y":0,"Width":70,"Height":80}},
                {"kCGWindowNumber":20,"kCGWindowLayer":0,"kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":80}},
                {"kCGWindowNumber":33,"kCGWindowLayer":0,"kCGWindowBounds":{"X":0,"Y":0,"Width":100,"Height":80}}]"#
            );
            let data: Obj = msg_send![json, dataUsingEncoding:4usize];
            let objects: Retained<AnyObject> = msg_send![class!(NSJSONSerialization), JSONObjectWithData:data, options:0usize, error:ptr::null_mut::<Obj>()];
            let list = Retained::as_ptr(&objects).cast();
            let target = rect(0., 0., 100., 80.);
            let clipped = Some((target, vec![rect(0., 0., 50., 80.)]));
            let mut queried = Vec::new();
            assert_eq!(
                regions_from_list(
                    list,
                    20,
                    40,
                    &[7],
                    |id| {
                        queried.push(id);
                        None // Unknown membership does not override the on-screen list.
                    },
                    |_| false,
                ),
                clipped
            );
            assert_eq!(queried, [20, 32]);
            assert_eq!(
                regions_from_list(list, 20, 40, &[], |_| unreachable!(), |_| false),
                clipped
            );
            assert_eq!(
                regions_from_list(
                    list,
                    20,
                    40,
                    &[7],
                    |id| Some(if id == 32 { 8 } else { 7 }),
                    |_| false,
                ),
                Some((target, vec![target]))
            );
            assert_eq!(
                regions_from_list(list, 20, 40, &[7], |_| Some(8), |_| false),
                None
            );
            for id in [34, 40, 99] {
                assert_eq!(
                    regions_from_list(list, id, 40, &[7], |_| unreachable!(), |_| false),
                    None
                );
            }
            assert_eq!(
                regions_from_list(list, 20, 40, &[], |_| unreachable!(), |id| id == 32),
                clipped
            );
            assert_eq!(
                regions_from_list(list, 20, 99, &[], |_| unreachable!(), |id| id == 40,),
                Some((target, vec![rect(0., 0., 50., 80.)]))
            );
        });
    }
}
