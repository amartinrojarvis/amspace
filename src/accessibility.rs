//! Small, checked CoreFoundation/Accessibility boundary. Create/Copy results own +1.
use objc2_foundation::{NSPoint, NSSize, NSString, ns_string};
use std::{ffi::c_void, ptr};
pub type Cf = *const c_void;
#[path = "tiling_observers.rs"]
mod tiling_observers;
pub(crate) use tiling_observers::{
    ObserverProbe, TilingObservers, note_front_pid, observe_creation_for_check,
};
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Cf);
    fn CFRetain(value: Cf) -> Cf;
    fn CFGetTypeID(value: Cf) -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryGetValue(dict: Cf, key: Cf) -> Cf;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetCount(array: Cf) -> isize;
    fn CFArrayGetValueAtIndex(array: Cf, index: isize) -> Cf;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(value: Cf, kind: isize, out: *mut i64) -> bool;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(value: Cf) -> bool;
    pub fn CFEqual(a: Cf, b: Cf) -> bool;
    fn CFRunLoopGetMain() -> Cf;
    fn CFRunLoopAddSource(loop_: Cf, source: Cf, mode: Cf);
    fn CFRunLoopRemoveSource(loop_: Cf, source: Cf, mode: Cf);
    static kCFRunLoopCommonModes: Cf;
    static kCFBooleanTrue: Cf;
    static kCFBooleanFalse: Cf;
}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: Cf) -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> Cf;
    fn AXUIElementCreateSystemWide() -> Cf;
    fn AXUIElementCopyElementAtPosition(element: Cf, x: f32, y: f32, result: *mut Cf) -> i32;
    fn AXUIElementCopyAttributeValue(element: Cf, name: Cf, result: *mut Cf) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        element: Cf,
        attributes: Cf,
        options: u32,
        result: *mut Cf,
    ) -> i32;
    fn AXUIElementGetPid(element: Cf, pid: *mut i32) -> i32;
    fn AXUIElementSetMessagingTimeout(element: Cf, seconds: f32) -> i32;
    fn AXUIElementSetAttributeValue(element: Cf, name: Cf, value: Cf) -> i32;
    fn AXUIElementCopyActionNames(element: Cf, result: *mut Cf) -> i32;
    fn AXUIElementPerformAction(element: Cf, action: Cf) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: Cf, kind: u32, out: *mut c_void) -> bool;
    fn AXObserverCreate(
        pid: i32,
        callback: extern "C" fn(Cf, Cf, Cf, *mut c_void),
        result: *mut Cf,
    ) -> i32;
    fn AXObserverAddNotification(
        observer: Cf,
        element: Cf,
        notification: Cf,
        context: *mut c_void,
    ) -> i32;
    fn AXObserverGetRunLoopSource(observer: Cf) -> Cf;
}
pub struct Owned(pub Cf);
impl Clone for Owned {
    fn clone(&self) -> Self {
        Self(unsafe { CFRetain(self.0) })
    }
}
impl Owned {
    pub fn new(p: Cf) -> Option<Self> {
        if p.is_null() { None } else { Some(Self(p)) }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}
fn cf(s: &NSString) -> Cf {
    (s as *const NSString).cast()
}
pub(crate) fn is_dictionary(value: Cf) -> bool {
    !value.is_null() && unsafe { CFGetTypeID(value) == CFDictionaryGetTypeID() }
}
pub fn get(dict: Cf, key: &NSString) -> Cf {
    if !is_dictionary(dict) {
        return ptr::null();
    }
    unsafe { CFDictionaryGetValue(dict, cf(key)) }
}
pub fn number(value: Cf) -> Option<i64> {
    if value.is_null() || unsafe { CFGetTypeID(value) != CFNumberGetTypeID() } {
        return None;
    }
    let mut n = 0;
    unsafe { CFNumberGetValue(value, 4, &mut n) }.then_some(n)
}
pub fn decimal(value: Cf) -> Option<f64> {
    if value.is_null() || unsafe { CFGetTypeID(value) != CFNumberGetTypeID() } {
        return None;
    }
    let mut value_out = 0_f64;
    // kCFNumberDoubleType; CFNumberGetValue's C output is untyped.
    let copied = unsafe { CFNumberGetValue(value, 13, (&mut value_out as *mut f64).cast()) };
    (copied && value_out.is_finite()).then_some(value_out)
}
/// Retain the source while traversing it, without allocating a temporary Vec.
#[derive(Clone, Default)]
pub struct Array {
    owner: Option<Owned>,
    indices: std::ops::Range<isize>,
}
impl Iterator for Array {
    type Item = Cf;
    fn next(&mut self) -> Option<Cf> {
        let index = self.indices.next()?;
        Some(unsafe { CFArrayGetValueAtIndex(self.owner.as_ref()?.0, index) })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.indices.len();
        (len, Some(len))
    }
}
impl ExactSizeIterator for Array {}
pub fn array(value: Cf) -> Array {
    checked_array(value).unwrap_or_default()
}
/// An unavailable array is not an authoritative empty inventory.
pub(crate) fn checked_array(value: Cf) -> Option<Array> {
    if value.is_null() || unsafe { CFGetTypeID(value) != CFArrayGetTypeID() } {
        return None;
    }
    Some(Array {
        owner: Some(Owned(unsafe { CFRetain(value) })),
        indices: 0..unsafe { CFArrayGetCount(value) },
    })
}
pub fn attr(element: Cf, key: &str) -> Option<Owned> {
    read_attr(element, key, &mut false)
}
fn read_attr(element: Cf, key: &str, busy: &mut bool) -> Option<Owned> {
    if element.is_null() {
        return None;
    }
    if key == "AXWindows" {
        crate::interaction_trace::count(crate::interaction_trace::Counter::AxInventory);
    }
    let dynamic_key;
    let name = if let Some(name) = common_attribute_key(key) {
        name
    } else {
        dynamic_key = NSString::from_str(key);
        &dynamic_key
    };
    let mut result = ptr::null();
    let code = unsafe { AXUIElementCopyAttributeValue(element, cf(name), &mut result) };
    *busy |= code == CANNOT_COMPLETE;
    if code == 0 { Owned::new(result) } else { None }
}
fn common_attribute_key(key: &str) -> Option<&'static NSString> {
    Some(match key {
        "AXChildren" => ns_string!("AXChildren"),
        "AXEnhancedUserInterface" => ns_string!("AXEnhancedUserInterface"),
        "AXFocusedUIElement" => ns_string!("AXFocusedUIElement"),
        "AXFocusedWindow" => ns_string!("AXFocusedWindow"),
        "AXFullScreen" => ns_string!("AXFullScreen"),
        "AXIdentifier" => ns_string!("AXIdentifier"),
        "AXMainWindow" => ns_string!("AXMainWindow"),
        "AXMinimized" => ns_string!("AXMinimized"),
        "AXModal" => ns_string!("AXModal"),
        "AXParent" => ns_string!("AXParent"),
        "AXPosition" => ns_string!("AXPosition"),
        "AXRole" => ns_string!("AXRole"),
        "AXSheets" => ns_string!("AXSheets"),
        "AXSize" => ns_string!("AXSize"),
        "AXSubrole" => ns_string!("AXSubrole"),
        "AXTitle" => ns_string!("AXTitle"),
        "AXTopLevelUIElement" => ns_string!("AXTopLevelUIElement"),
        "AXWindow" => ns_string!("AXWindow"),
        "AXWindows" => ns_string!("AXWindows"),
        _ => return None,
    })
}
// Borrow a toll-free bridged NSString only while its source is retained.
pub(crate) fn with_string<T>(value: Cf, f: impl FnOnce(&NSString) -> T) -> Option<T> {
    (!value.is_null() && unsafe { CFGetTypeID(value) == CFGetTypeID(cf(ns_string!(""))) })
        .then(|| f(unsafe { &*value.cast::<NSString>() }))
}
pub fn equals_text(value: Cf, text: &str) -> bool {
    !value.is_null() && unsafe { CFEqual(value, cf(&NSString::from_str(text))) }
}
pub fn auxiliary_window_role(role: Cf) -> bool {
    !role.is_null()
        && [
            ns_string!("AXMenu"),
            ns_string!("AXMenuBar"),
            ns_string!("AXPopover"),
            ns_string!("AXToolTip"),
        ]
        .into_iter()
        .any(|name| unsafe { CFEqual(role, cf(name)) })
}
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}
/// Only invoked by the explicit Accessibility button; never prompts on launch.
pub fn request_permission() {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    unsafe {
        let options: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
        let _: () = msg_send![&options, setObject:kCFBooleanTrue as *const AnyObject, forKey:&*NSString::from_str("AXTrustedCheckOptionPrompt")];
        AXIsProcessTrustedWithOptions(Retained::as_ptr(&options).cast());
    }
}
const CANNOT_COMPLETE: i32 = -25204;

/// Per-element AX timeouts for discovery only. A timeout is uncertainty,
/// never evidence of a closed window or permission to write its old frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadBudget {
    Live,
    Quick,
    Retry,
    Normal,
}
impl ReadBudget {
    pub(crate) fn for_attempt(attempt: usize) -> Self {
        match attempt {
            0 => Self::Quick,
            1 => Self::Retry,
            _ => Self::Normal,
        }
    }

    fn seconds(self) -> f32 {
        match self {
            Self::Live => 0.004,
            Self::Quick => 0.012,
            Self::Retry => 0.032,
            Self::Normal => 0.080,
        }
    }

    fn set(self, element: Cf) -> bool {
        !element.is_null()
            && unsafe {
                CFGetTypeID(element) == AXUIElementGetTypeID()
                    && AXUIElementSetMessagingTimeout(element, self.seconds()) == 0
            }
    }

    // Managed references are shared with placement. Restore their normal
    // timeout before returning, including early exits and unwinding.
    fn scoped<T>(
        self,
        element: Cf,
        read: impl FnOnce(&mut bool) -> Option<T>,
    ) -> Result<Option<T>, ()> {
        struct Restore(Cf);
        impl Drop for Restore {
            fn drop(&mut self) {
                ReadBudget::Normal.set(self.0);
            }
        }
        if !self.set(element) {
            return Ok(None);
        }
        let _restore = (self != Self::Normal).then(|| Restore(element));
        let mut busy = false;
        let value = read(&mut busy);
        if busy { Err(()) } else { Ok(value) }
    }
}

pub fn application(pid: i32) -> Option<Owned> {
    application_with_budget(pid, ReadBudget::Normal)
}
fn application_with_budget(pid: i32, budget: ReadBudget) -> Option<Owned> {
    let app = Owned::new(unsafe { AXUIElementCreateApplication(pid) })?;
    budget.set(app.0).then_some(app)
}
fn bounded_window(window: Cf) -> bool {
    ReadBudget::Normal.set(window)
}
pub fn window_id(window: Cf) -> Option<u32> {
    read_window_id(window, &mut false)
}
pub(crate) fn live_window_id(window: Cf) -> Result<Option<u32>, ()> {
    ReadBudget::Live.scoped(window, |busy| read_window_id(window, busy))
}
fn read_window_id(window: Cf, busy: &mut bool) -> Option<u32> {
    type GetId = unsafe extern "C" fn(Cf, *mut u32) -> i32;
    static GET_ID: std::sync::OnceLock<Option<GetId>> = std::sync::OnceLock::new();
    let get_id = GET_ID
        .get_or_init(|| {
            let symbol =
                unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr()) };
            (!symbol.is_null())
                .then(|| unsafe { std::mem::transmute::<*mut c_void, GetId>(symbol) })
        })
        .as_ref()?;
    let mut id = 0;
    let status = unsafe { get_id(window, &mut id) };
    *busy |= status == CANNOT_COMPLETE;
    (status == 0 && id != 0).then_some(id)
}
/// AXFocusedWindow is a new wrapper. It does not inherit the application's
/// timeout, and a remote control is not proof of a window owned by this PID.
pub(crate) fn focused_window(pid: i32) -> Option<Owned> {
    let window = attr(application(pid)?.0, "AXFocusedWindow")?;
    let mut owner = 0;
    (bounded_window(window.0)
        && unsafe { AXUIElementGetPid(window.0, &mut owner) } == 0
        && owner == pid)
        .then_some(window)
}
pub fn focused_id(pid: i32) -> Option<u32> {
    window_id(focused_window(pid)?.0)
}
/// An unavailable focus sample cannot invalidate a scene's saved selection.
pub(crate) fn scan_focus(pid: i32) -> Result<Option<u32>, ()> {
    let budget = ReadBudget::Retry;
    let app = application_with_budget(pid, budget).ok_or(())?;
    let mut busy = false;
    let Some(window) = read_attr(app.0, "AXFocusedWindow", &mut busy) else {
        return if busy { Err(()) } else { Ok(None) };
    };
    budget.scoped(window.0, |busy| read_window_id(window.0, busy))
}

pub(crate) fn scan_title(window: Cf, expected: Option<u32>) -> Result<Option<Owned>, ()> {
    ReadBudget::Retry.scoped(window, |busy| {
        if let Some(id) = expected
            && read_window_id(window, busy)? != id
        {
            return None;
        }
        read_attr(window, "AXTitle", busy)
    })
}
fn protected_focus_role(role: Cf) -> bool {
    !role.is_null()
        && [
            ns_string!("AXDialog"),
            ns_string!("AXSystemDialog"),
            ns_string!("AXSheet"),
            ns_string!("AXDrawer"),
            // Finder owns the floating preview. This is its AXSubrole, not a title.
            ns_string!("Quick Look"),
            ns_string!("AXSecureTextField"),
            ns_string!("AXMenu"),
            ns_string!("AXMenuItem"),
            ns_string!("AXMenuBarItem"),
        ]
        .into_iter()
        .any(|name| unsafe { CFEqual(role, cf(name)) })
}
fn pointer_focus_role_excluded(role: Cf) -> bool {
    auxiliary_window_role(role) || protected_focus_role(role) || equals_text(role, "AXDesktop")
}

fn excluded_role(element: Cf, excluded: impl Fn(Cf) -> bool) -> bool {
    ["AXRole", "AXSubrole"]
        .iter()
        .any(|key| attr(element, key).is_some_and(|role| excluded(role.0)))
}

// A window, its focused control and the application each take one AX
// round trip on implementations that support batched reads. Cache only keys.
struct FocusKeys<const N: usize> {
    names: [&'static str; N],
    keys: Keys,
}

impl<const N: usize> FocusKeys<N> {
    fn new(names: [&'static str; N]) -> Self {
        let refs = names.map(|key| cf(common_attribute_key(key).expect("static focus attribute")));
        let objects = refs.as_ptr().cast::<*const objc2::runtime::AnyObject>();
        let keys =
            unsafe { objc2::msg_send![objc2::class!(NSArray), arrayWithObjects:objects, count:N] };
        Self { names, keys }
    }

    fn protected(&self, element: Cf, check: impl FnOnce([Cf; N]) -> bool) -> bool {
        ReadBudget::Retry
            .scoped(element, |_| Some(self.read(element, check)))
            .ok()
            .flatten()
            .unwrap_or(true)
    }

    fn read(&self, element: Cf, check: impl FnOnce([Cf; N]) -> bool) -> bool {
        let mut values = ptr::null();
        let status = unsafe {
            AXUIElementCopyMultipleAttributeValues(
                element,
                objc2::rc::Retained::as_ptr(&self.keys).cast(),
                0,
                &mut values,
            )
        };
        if !allows_individual_reads(status) {
            return true;
        }
        if status == 0
            && let Some(values) = Owned::new(values)
        {
            let entries = array(values.0);
            if entries.len() == N {
                let mut fields = [ptr::null(); N];
                for (field, value) in fields.iter_mut().zip(entries) {
                    if let Some(error) = attribute_error(value) {
                        if !allows_individual_reads(error) {
                            return true;
                        }
                    } else {
                        *field = value;
                    }
                }
                return check(fields);
            }
        }
        let mut busy = false;
        let values = self.names.map(|key| {
            if busy {
                None
            } else {
                read_attr(element, key, &mut busy)
            }
        });
        busy || check(
            values
                .each_ref()
                .map(|value| value.as_ref().map_or(ptr::null(), |v| v.0)),
        )
    }
}

thread_local! {
    static APP_FOCUS: FocusKeys<2> = FocusKeys::new(["AXFocusedWindow", "AXFocusedUIElement"]);
    static POINTER_APP_FOCUS: FocusKeys<3> = FocusKeys::new(["AXFocusedWindow", "AXFocusedUIElement", "AXMainWindow"]);
    static CONTROL_FOCUS: FocusKeys<4> = FocusKeys::new(["AXRole", "AXSubrole", "AXTopLevelUIElement", "AXWindow"]);
    static WINDOW_FOCUS: FocusKeys<5> = FocusKeys::new(["AXRole", "AXSubrole", "AXModal", "AXSheets", "AXFullScreen"]);
}

fn protected_window_fields(
    [role, subrole, modal, sheets, full]: [Cf; 5],
    pointer: bool,
    target: bool,
) -> bool {
    let excluded = if target {
        pointer_focus_role_excluded
    } else {
        protected_focus_role
    };
    excluded(role)
        || excluded(subrole)
        || boolean(modal) == Some(true)
        || array(sheets).next().is_some()
        || (pointer && boolean(full) == Some(true))
}

// A parent window can report AXStandardWindow, AXModal=false and no
// AXSheets while the application actually holds focus in an attached sheet.
// Check the incoming owner even if the pointer came from a different app.
pub(crate) fn accepts_pointer_focus(window: Cf, owner: i32, front: i32) -> bool {
    !WINDOW_FOCUS
        .with(|keys| keys.protected(window, |fields| protected_window_fields(fields, true, true)))
        && !protected_focus(owner, owner == front)
}

/// Modal dialogs and sheets keep keyboard ownership even when the pointer rests
/// on another app. Secure input is checked separately and needs no AX access.
pub fn focus_is_protected(pid: i32) -> bool {
    protected_focus(pid, false)
}

pub(crate) fn pointer_focus_is_protected(pid: i32) -> bool {
    protected_focus(pid, true)
}

fn protected_focus(pid: i32, pointer: bool) -> bool {
    if crate::tile_rules::application_id(pid).is_some_and(|id| {
        if pointer {
            crate::system_panels::protected_host(&id)
        } else {
            transient_system_bundle(&id)
        }
    }) {
        return true;
    }
    protected_focus_elements(pid, pointer)
}

fn popover(role: Cf, subrole: Cf) -> bool {
    [role, subrole]
        .into_iter()
        .any(|value| !value.is_null() && unsafe { CFEqual(value, cf(ns_string!("AXPopover"))) })
}

// Chromium extension popups can be ordinary layer-zero AXWindows with no
// focused control. AXUnknown alone also occurs on real document windows.
fn pointer_panel(role: Cf, subrole: Cf, window: Cf, main: Cf) -> bool {
    popover(role, subrole)
        || (!main.is_null()
            && !subrole.is_null()
            && !unsafe { CFEqual(window, main) }
            && [ns_string!("AXUnknown"), ns_string!("AXFloatingWindow")]
                .into_iter()
                .any(|name| unsafe { CFEqual(subrole, cf(name)) }))
}

pub(crate) fn protected_focus_elements(pid: i32, pointer: bool) -> bool {
    let Some(app) = application_with_budget(pid, ReadBudget::Retry) else {
        return false;
    };
    let check = |window: Cf, control: Cf, main: Cf| {
        let protected = |host| {
            WINDOW_FOCUS.with(|keys| {
                keys.protected(host, |fields| {
                    protected_window_fields(fields, pointer, false)
                        || (pointer && pointer_panel(fields[0], fields[1], host, main))
                })
            })
        };
        if !window.is_null() && protected(window) {
            return true;
        }
        // A remote sheet can own the focused control while AXFocusedWindow
        // still returns the document. No AXValue, title or text is requested.
        !control.is_null()
            && CONTROL_FOCUS.with(|keys| {
                keys.protected(control, |[role, subrole, top, parent]| {
                    // AXWindow deliberately skips the enclosing AXSheet.
                    let host = if top.is_null() { parent } else { top };
                    protected_focus_role(role)
                        || protected_focus_role(subrole)
                        || (pointer && popover(role, subrole))
                        || (!host.is_null()
                            && (window.is_null() || !unsafe { CFEqual(window, host) })
                            && protected(host))
                })
            })
    };
    if pointer {
        POINTER_APP_FOCUS.with(|keys| {
            keys.protected(app.0, |[window, control, main]| {
                check(window, control, main)
            })
        })
    } else {
        APP_FOCUS.with(|keys| {
            keys.protected(app.0, |[window, control]| {
                check(window, control, ptr::null())
            })
        })
    }
}
pub fn raise(window: Cf) -> bool {
    unsafe { AXUIElementPerformAction(window, cf(ns_string!("AXRaise"))) == 0 }
}

/// Press only a uniquely named, enabled New Window command in the target's
/// File menu. Never post Cmd+N to the active app or choose a New Document item.
pub(crate) fn request_new_window(pid: i32, allowed: impl FnOnce() -> bool) -> bool {
    let Some(menu_bar) = application(pid).and_then(|app| attr(app.0, "AXMenuBar")) else {
        return false;
    };
    let Some(top) = attr(menu_bar.0, "AXChildren") else {
        return false;
    };
    let named = |item, names: &[&str]| {
        attr(item, "AXTitle")
            .is_some_and(|title| names.iter().any(|name| equals_text(title.0, name)))
    };
    let mut command = None;
    for file in array(top.0).take(24).filter(|&item| {
        named(
            item,
            &[
                "File",
                "Archivo",
                "Fichier",
                "Ablage",
                "Datei",
                "Arquivo",
                "Ficheiro",
                "Bestand",
                "ファイル",
            ],
        )
    }) {
        let Some(menus) = attr(file, "AXChildren") else {
            continue;
        };
        for menu in array(menus.0).take(2) {
            let Some(items) = attr(menu, "AXChildren") else {
                continue;
            };
            for item in array(items.0).take(80) {
                if !named(
                    item,
                    &[
                        "New Window",
                        "New Finder Window",
                        "Nueva ventana",
                        "Nueva ventana del Finder",
                        "Nouvelle fenêtre",
                        "Nouvelle fenêtre Finder",
                        "Neues Fenster",
                        "Neues Finder-Fenster",
                        "Nova janela",
                        "Nova janela do Finder",
                        "Nieuw venster",
                        "Nieuw Finder-venster",
                        "新規ウインドウ",
                        "新規 Finder ウインドウ",
                    ],
                ) || !attr(item, "AXRole").is_some_and(|role| equals_text(role.0, "AXMenuItem"))
                    || !flag(item, "AXEnabled")
                {
                    continue;
                }
                if command.is_some() {
                    return false;
                }
                command = Owned::new(unsafe { CFRetain(item) });
            }
        }
    }
    command.is_some_and(|item| {
        allowed()
            && matches!(
                unsafe { AXUIElementPerformAction(item.0, cf(ns_string!("AXPress"))) },
                0 | -25202 | -25204 // A timeout or invalidated menu item may have delivered.
            )
    })
}

/// Whether the native close might have been dispatched, not whether it closed.
/// AXPress can invalidate its own target or time out after delivery. Never retry
/// such a press or report refusal from its reply; reconcile native membership.
pub fn request_close(window: Cf) -> bool {
    if window.is_null() || unsafe { CFGetTypeID(window) != AXUIElementGetTypeID() } {
        return false;
    }
    let Some(button) = attr(window, "AXCloseButton") else {
        return false;
    };
    if unsafe { CFGetTypeID(button.0) != AXUIElementGetTypeID() } || !flag(button.0, "AXEnabled") {
        return false;
    }
    let status = unsafe { AXUIElementPerformAction(button.0, cf(ns_string!("AXPress"))) };
    close_may_have_run(status)
}

fn close_may_have_run(status: i32) -> bool {
    matches!(status, 0 | -25202 | -25204) // Success, InvalidUIElement, CannotComplete.
}

/// Only the native invalid-element error confirms destruction. A timeout,
/// missing attribute or unavailable permission is not evidence of a close.
pub fn destroyed(window: Cf) -> bool {
    destroyed_checked(window, &mut false)
}

pub(crate) fn scan_destroyed(window: Cf) -> Result<bool, ()> {
    ReadBudget::Retry
        .scoped(window, |busy| Some(destroyed_checked(window, busy)))
        .map(|r| r == Some(true))
}

fn destroyed_checked(window: Cf, busy: &mut bool) -> bool {
    if window.is_null() || unsafe { CFGetTypeID(window) != AXUIElementGetTypeID() } {
        return false;
    }
    let mut value = ptr::null();
    let status =
        unsafe { AXUIElementCopyAttributeValue(window, cf(ns_string!("AXRole")), &mut value) };
    let _value = Owned::new(value);
    *busy |= status == CANNOT_COMPLETE;
    status == -25202 // kAXErrorInvalidUIElement
}
pub fn window_for_id(pid: i32, id: u32) -> Option<Owned> {
    let windows = attr(application(pid)?.0, "AXWindows")?;
    for window in array(windows.0) {
        if bounded_window(window) && window_id(window) == Some(id) {
            return Owned::new(unsafe { CFRetain(window) });
        }
    }
    None
}

/// AXWindows includes Finder's desktop surface, which has no WindowServer ID.
/// Skip only a positively identified desktop; any other missing ID leaves the
/// snapshot incomplete rather than silently making a real window disappear.
enum InventoryRow {
    Desktop,
    Window(u32),
}

fn inventory_window_id(window: Cf, budget: ReadBudget) -> Result<Option<InventoryRow>, ()> {
    budget.scoped(window, |busy| {
        if let Some(id) = read_window_id(window, busy) {
            return Some(InventoryRow::Window(id));
        }
        if *busy {
            return None;
        }
        read_attr(window, "AXSubrole", busy)
            .filter(|role| equals_text(role.0, "AXDesktop"))
            .map(|_| InventoryRow::Desktop)
    })
}

/// Strict inventory for callers that also use a missing ID as evidence.
pub fn application_windows(pid: i32) -> Option<std::collections::HashMap<u32, Owned>> {
    let inventory = window_inventory(pid)?;
    inventory.complete.then_some(inventory.windows)
}

pub(crate) struct WindowInventory<T = Owned> {
    pub(crate) windows: std::collections::HashMap<u32, T>,
    pub(crate) complete: bool,
}

impl<T> WindowInventory<T> {
    pub(crate) fn confirms_absence(&self, id: u32) -> bool {
        self.complete && !self.windows.contains_key(&id)
    }
}

/// Identified windows remain useful even when an unrelated AX row has no ID.
/// Only a complete inventory can be used as proof that a window is absent.
pub(crate) fn window_inventory(pid: i32) -> Option<WindowInventory> {
    scan_inventory(pid, ReadBudget::Normal).ok().flatten()
}

pub(crate) fn scan_inventory(pid: i32, budget: ReadBudget) -> Result<Option<WindowInventory>, ()> {
    let Some(app) = application_with_budget(pid, budget) else {
        return Ok(None);
    };
    let mut busy = false;
    let Some(windows) = read_attr(app.0, "AXWindows", &mut busy) else {
        return if busy { Err(()) } else { Ok(None) };
    };
    let Some(rows) = checked_array(windows.0) else {
        return Ok(None);
    };
    let inventory = collect_window_inventory(rows.map_while(|window| {
        match inventory_window_id(window, budget) {
            Ok(Some(InventoryRow::Window(id))) => {
                Some(Ok(Some((id, Owned(unsafe { CFRetain(window) })))))
            }
            Ok(Some(InventoryRow::Desktop)) => Some(Ok(None)),
            Ok(None) => Some(Err(())),
            Err(()) => {
                // A failed call stops this PID immediately. A partial set of
                // known IDs must never be treated as proof of absence.
                busy = true;
                None
            }
        }
    }));
    if busy { Err(()) } else { Ok(Some(inventory)) }
}

fn collect_window_inventory<T>(
    rows: impl Iterator<Item = Result<Option<(u32, T)>, ()>>,
) -> WindowInventory<T> {
    let mut inventory = WindowInventory {
        windows: std::collections::HashMap::new(),
        complete: true,
    };
    for row in rows {
        match row {
            Ok(Some((id, window))) => {
                inventory.windows.insert(id, window);
            }
            Ok(None) => {}
            Err(()) => inventory.complete = false,
        }
    }
    inventory
}
/// The AXTabGroup element identifies the native tabbed window across selected
/// NSWindow IDs. Retain that identity; tab buttons and titles are not stable.
pub(crate) fn native_tab_group(window: Cf, budget: ReadBudget) -> Result<Option<Owned>, ()> {
    let Some(children) = budget.scoped(window, |busy| read_attr(window, "AXChildren", busy))?
    else {
        return Ok(None);
    };
    for child in array(children.0) {
        // AX children do not inherit their parent's timeout. Stop at the
        // first transport error instead of waiting again for every control.
        if budget
            .scoped(child, |busy| read_attr(child, "AXRole", busy))?
            .is_some_and(|role| unsafe { CFEqual(role.0, cf(ns_string!("AXTabGroup"))) })
        {
            return Ok(Owned::new(unsafe { CFRetain(child) }));
        }
    }
    Ok(None)
}
pub(crate) fn scan_minimized(window: Cf, budget: ReadBudget) -> Option<bool> {
    budget
        .scoped(window, |busy| {
            geometry_flag(window, ns_string!("AXMinimized"), busy)
        })
        .ok()
        .flatten()
}

pub fn flag(element: Cf, name: &str) -> bool {
    attr(element, name)
        .and_then(|v| boolean(v.0))
        .unwrap_or(false)
}

pub(crate) fn can_minimize_window(window: Cf) -> bool {
    !flag(window, "AXMinimized") && settable(window, ns_string!("AXMinimized"))
}

/// CannotComplete means the request may already have reached the application.
pub(crate) fn request_minimize(window: Cf) -> bool {
    matches!(
        write_geometry(window, ns_string!("AXMinimized"), unsafe { kCFBooleanTrue }),
        0 | -25204
    )
}

pub(crate) fn restore_minimized_window(window: Cf, identified: bool) -> bool {
    !window.is_null()
        && attr(window, "AXRole").is_some_and(|v| equals_text(v.0, "AXWindow"))
        && attr(window, "AXSubrole").is_none_or(|v| {
            equals_text(v.0, "AXStandardWindow")
                || equals_text(v.0, "AXUnknown")
                || (identified && equals_text(v.0, "AXDialog"))
        })
        && !flag(window, "AXModal")
        && !flag(window, "AXFullScreen")
        && !system_utility_window(window)
        && flag(window, "AXMinimized")
        && geometry_allowed()
        && matches!(
            unsafe {
                AXUIElementSetAttributeValue(window, cf(ns_string!("AXMinimized")), kCFBooleanFalse)
            },
            0 | -25204
        )
}
pub fn boolean(value: Cf) -> Option<bool> {
    (!value.is_null() && unsafe { CFGetTypeID(value) == CFBooleanGetTypeID() })
        .then(|| unsafe { CFBooleanGetValue(value) })
}
type Geometry = (NSPoint, NSSize);
type Keys = objc2::rc::Retained<objc2::runtime::AnyObject>;
fn geometry_keys(discover: bool) -> Keys {
    let keys = [
        cf(ns_string!("AXMinimized")),
        cf(ns_string!("AXFullScreen")),
        cf(ns_string!("AXPosition")),
        cf(ns_string!("AXSize")),
        cf(ns_string!("AXSubrole")),
        cf(ns_string!("AXModal")),
    ];
    let count: usize = if discover { 6 } else { 4 };
    let objects = keys.as_ptr().cast::<*const objc2::runtime::AnyObject>();
    unsafe { objc2::msg_send![objc2::class!(NSArray), arrayWithObjects:objects, count:count] }
}

thread_local! {
    static GEOMETRY_KEYS: Keys = geometry_keys(false);
    static DISCOVERY_KEYS: Keys = geometry_keys(true);
}

/// Read a fresh snapshot; only the attribute names survive between calls.
pub fn geometry(window: Cf) -> Option<Geometry> {
    read_geometry(window, false, &mut false)
}

pub(crate) fn scan_geometry(window: Cf, budget: ReadBudget) -> Result<Option<Geometry>, ()> {
    budget.scoped(window, |busy| read_geometry(window, false, busy))
}

pub(crate) fn standard_geometry(window: Cf) -> Result<Option<Geometry>, ()> {
    ReadBudget::Normal.scoped(window, |busy| read_geometry(window, true, busy))
}

pub(crate) fn scan_identified_geometry(
    window: Cf,
    id: u32,
    budget: ReadBudget,
) -> Result<Option<Geometry>, ()> {
    budget.scoped(window, |busy| {
        if read_window_id(window, busy)? != id {
            return None;
        }
        read_geometry(window, false, busy)
    })
}

/// Query standard/non-modal status in the same round trip as geometry.
/// Settable checks remain independent and mandatory for each fresh wrapper.
pub(crate) fn scan_tileable(window: Cf, budget: ReadBudget) -> Result<Option<Geometry>, ()> {
    budget.scoped(window, |busy| {
        let frame = read_geometry(window, true, busy)?;
        if system_utility_window_checked(window, busy)
            || *busy
            || !read_settable(window, ns_string!("AXPosition"), busy)
            || !read_settable(window, ns_string!("AXSize"), busy)
        {
            return None;
        }
        Some(frame)
    })
}

fn read_geometry(window: Cf, discover: bool, busy: &mut bool) -> Option<Geometry> {
    if window.is_null() {
        return None;
    }
    let mut values = ptr::null();
    let keys = if discover {
        &DISCOVERY_KEYS
    } else {
        &GEOMETRY_KEYS
    };
    let status = keys.with(|keys| unsafe {
        AXUIElementCopyMultipleAttributeValues(
            window,
            objc2::rc::Retained::as_ptr(keys).cast(),
            0,
            &mut values,
        )
    });
    if !allows_individual_reads(status) {
        *busy |= status == CANNOT_COMPLETE;
        return None;
    }
    if status == 0
        && let Some(values) = Owned::new(values)
    {
        let mut entries = array(values.0);
        if entries.len() == if discover { 6 } else { 4 } {
            let mut failed = false;
            let mut fields = [ptr::null(); 6];
            for (slot, value) in fields.iter_mut().zip(&mut entries) {
                *slot = value;
                if let Some(error) = attribute_error(value) {
                    *busy |= error == CANNOT_COMPLETE;
                    failed |= !allows_individual_reads(error);
                }
            }
            if failed {
                return None;
            }
            let [m, f, p, s, role, modal] = fields;
            let (minimized, fullscreen) = (boolean(m), boolean(f));
            if minimized == Some(true) || fullscreen == Some(true) {
                return None;
            }
            if discover && !standard_window(window, Some(role), Some(modal), busy) {
                return None;
            }
            if (minimized.is_none() && geometry_flag(window, ns_string!("AXMinimized"), busy)?)
                || (fullscreen.is_none()
                    && geometry_flag(window, ns_string!("AXFullScreen"), busy)?)
            {
                return None;
            }
            if let Some(frame) = decode_geometry(p, s) {
                return Some(frame);
            }
            // Only the position or size needs to be recovered.
            return position_size_checked(window, busy);
        }
    }
    if discover && !standard_window(window, None, None, busy) {
        return None;
    }
    geometry_individual_checked(window, busy)
}

fn standard_window(window: Cf, role: Option<Cf>, modal: Option<Cf>, busy: &mut bool) -> bool {
    let standard = |role| unsafe { CFEqual(role, cf(ns_string!("AXStandardWindow"))) };
    let is_standard = match role.filter(|r| {
        !r.is_null()
            && unsafe { CFGetTypeID(*r) == CFGetTypeID(cf(ns_string!("AXStandardWindow"))) }
    }) {
        Some(value) => standard(value),
        None => read_attr(window, "AXSubrole", busy).is_some_and(|v| standard(v.0)),
    };
    is_standard
        && modal.and_then(boolean).map_or_else(
            || geometry_flag(window, ns_string!("AXModal"), busy) == Some(false),
            |is_modal| !is_modal,
        )
}

fn attribute_error(value: Cf) -> Option<i32> {
    let mut error = 0_i32;
    (!value.is_null()
        && unsafe {
            CFGetTypeID(value) == AXValueGetTypeID()
                && AXValueGetValue(value, 5, ptr::addr_of_mut!(error).cast())
        })
    .then_some(error)
}

// Only unsupported/incomplete batches warrant extra IPC. Invalid, busy and
// disconnected elements are unknown, not a reason to issue four more calls.
fn allows_individual_reads(status: i32) -> bool {
    matches!(status, 0 | -25205 | -25208 | -25212)
}
fn geometry_flag(window: Cf, name: &NSString, busy: &mut bool) -> Option<bool> {
    let mut out = ptr::null();
    let status = unsafe { AXUIElementCopyAttributeValue(window, cf(name), &mut out) };
    *busy |= status == CANNOT_COMPLETE;
    match status {
        0 => boolean(Owned::new(out)?.0),
        -25205 | -25208 | -25212 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
fn geometry_individual(window: Cf) -> Option<Geometry> {
    geometry_individual_checked(window, &mut false)
}
fn geometry_individual_checked(window: Cf, busy: &mut bool) -> Option<Geometry> {
    if geometry_flag(window, ns_string!("AXMinimized"), busy)?
        || geometry_flag(window, ns_string!("AXFullScreen"), busy)?
    {
        return None;
    }
    position_size_checked(window, busy)
}

fn position_size_checked(window: Cf, busy: &mut bool) -> Option<Geometry> {
    let p = read_attr(window, "AXPosition", busy)?;
    let s = read_attr(window, "AXSize", busy)?;
    decode_geometry(p.0, s.0)
}

/// Read-only observation, not placement authority. AppKit can expose the
/// restore rectangle of a minimized window even when Quartz drops its row.
pub(crate) fn reported_position_size(window: Cf) -> Option<(NSPoint, NSSize)> {
    position_size_checked(window, &mut false)
}

fn decode_geometry(p: Cf, s: Cf) -> Option<Geometry> {
    decode_rect(p, s).filter(|(_, size)| size.width > 40. && size.height > 40.)
}

fn decode_rect(p: Cf, s: Cf) -> Option<Geometry> {
    let mut point = NSPoint::new(0., 0.);
    let mut size = NSSize::new(0., 0.);
    let valid = unsafe {
        !p.is_null()
            && !s.is_null()
            && CFGetTypeID(p) == AXValueGetTypeID()
            && CFGetTypeID(s) == AXValueGetTypeID()
            && AXValueGetValue(p, 1, (&mut point as *mut NSPoint).cast())
            && AXValueGetValue(s, 2, (&mut size as *mut NSSize).cast())
    };
    (valid
        && point.x.is_finite()
        && point.y.is_finite()
        && size.width.is_finite()
        && size.height.is_finite()
        && size.width > 0.
        && size.height > 0.)
        .then_some((point, size))
}
// Some custom title bars expose both tabs and the trailing spacer as
// actionless AXGroups. Only the spacer ends at the window edge inside a
// wider title strip. In particular a tab overlay spans its entire parent.
fn trailing_spacer(point: NSPoint, window: Geometry, bar: Geometry, gap: Geometry) -> bool {
    let (w, ws) = window;
    let (b, bs) = bar;
    let (g, gs) = gap;
    let right = w.x + ws.width;
    b.y == w.y
        && g.y == w.y
        && (20.0..=60.0).contains(&bs.height)
        && gs.height == bs.height
        && b.x >= w.x
        && b.x <= w.x + 120.
        && g.x >= b.x + 24.
        && b.x + bs.width == right
        && g.x + gs.width == right
        && point.x >= g.x + 5.
        && point.x < right - 26.
        && point.y >= g.y
        && point.y < g.y + gs.height
}

// A window-sized container is not by itself a draggable surface.
// Accept only the strip above its sole inset content view, corroborated
// by the window's native title. Never treat the text itself as empty.
fn title_background(point: NSPoint, window: Geometry, title: Geometry, content: Geometry) -> bool {
    let (w, ws) = window;
    let (t, ts) = title;
    let (c, cs) = content;
    let inset = c.y - w.y;
    (20.0..=60.0).contains(&inset)
        && c.x == w.x
        && cs.width == ws.width
        && cs.height + inset == ws.height
        && t.y >= w.y
        && t.y + ts.height <= c.y
        && t.x >= w.x
        && t.x + ts.width <= w.x + ws.width
        && point.y >= w.y + 6.
        && point.y <= c.y - 3.
        && point.x >= w.x + 85.
        && point.x < w.x + ws.width - 26.
        && (point.x < t.x - 2.
            || point.x > t.x + ts.width + 2.
            || point.y <= t.y - 2.
            || point.y >= t.y + ts.height + 2.)
}

fn title_group(hit: Cf, window: Cf, point: NSPoint) -> Option<bool> {
    let rect = |el| decode_rect(attr(el, "AXPosition")?.0, attr(el, "AXSize")?.0);
    let is_element = |el: Cf| unsafe { !el.is_null() && CFGetTypeID(el) == AXUIElementGetTypeID() };
    let frame = reported_position_size(window)?;
    let group = rect(hit)?;
    let mut names = ptr::null();
    if unsafe { AXUIElementCopyActionNames(hit, &mut names) } != 0
        || checked_array(Owned::new(names)?.0)?.len() != 0
    {
        return None;
    }
    let mut children = checked_array(attr(hit, "AXChildren")?.0)?;
    if group == frame && children.len() == 1 {
        let content = children.next()?;
        let title = attr(window, "AXTitleUIElement")?;
        if !is_element(content)
            || !is_element(title.0)
            || !equals_text(attr(content, "AXRole")?.0, "AXGroup")
            || !equals_text(attr(title.0, "AXRole")?.0, "AXStaticText")
            || !unsafe { CFEqual(attr(title.0, "AXParent")?.0, window) }
        {
            return None;
        }
        return Some(title_background(
            point,
            frame,
            rect(title.0)?,
            rect(content)?,
        ));
    }
    if children.len() != 0 {
        return None;
    }
    let parent = attr(hit, "AXParent")?;
    if !is_element(parent.0) || !equals_text(attr(parent.0, "AXRole")?.0, "AXGroup") {
        return None;
    }
    Some(trailing_spacer(point, frame, rect(parent.0)?, group))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TitleHit {
    Background,
    Label,
}

pub(crate) fn title_hit(point: NSPoint, pid: i32, id: u32) -> Option<TitleHit> {
    let root = Owned::new(unsafe { AXUIElementCreateSystemWide() })?;
    let mut hit = ptr::null();
    unsafe {
        AXUIElementSetMessagingTimeout(root.0, 0.08);
    }
    if unsafe { AXUIElementCopyElementAtPosition(root.0, point.x as f32, point.y as f32, &mut hit) }
        != 0
    {
        return None;
    }
    let hit = Owned::new(hit)?;
    let role = attr(hit.0, "AXRole")?;
    let window = attr(hit.0, "AXWindow").unwrap_or_else(|| hit.clone());
    let mut owner = 0;
    if unsafe {
        CFGetTypeID(window.0) != AXUIElementGetTypeID()
            || AXUIElementGetPid(window.0, &mut owner) != 0
    } || owner != pid
        || window_id(window.0) != Some(id)
    {
        return None;
    }
    if equals_text(role.0, "AXWindow")
        || equals_text(role.0, "AXToolbar")
        || (equals_text(role.0, "AXGroup") && title_group(hit.0, window.0, point)?)
    {
        Some(TitleHit::Background)
    } else if equals_text(role.0, "AXStaticText")
        && unsafe { CFEqual(attr(window.0, "AXTitleUIElement")?.0, hit.0) }
    {
        Some(TitleHit::Label)
    } else {
        None
    }
}
pub fn window_at(point: NSPoint, front_pid: i32) -> Option<(Owned, i32)> {
    let mut hits =
        crate::window_server::pointer_hits(point, Some(front_pid))?.map(|(pid, id, _)| (pid, id));
    let first = hits.next()?;
    let NSPoint { x, y } = point;
    // AX knows which overlays actually receive input (the Dock also publishes
    // a transparent full-screen window). Use it to reject menus/Mission Control,
    // then use compositor geometry to distinguish sibling application windows.
    let root = Owned::new(unsafe { AXUIElementCreateSystemWide() })?;
    unsafe {
        AXUIElementSetMessagingTimeout(root.0, 0.08);
    }
    let mut hit = ptr::null();
    if unsafe { AXUIElementCopyElementAtPosition(root.0, x as f32, y as f32, &mut hit) } != 0 {
        return None;
    }
    let hit = Owned::new(hit)?;
    // A sheet, secure field or remote service may resolve AXWindow to its
    // host, or lie on top of a different application's layer-zero window.
    // Reject the actual hit before either fallback can look through it.
    let mut surface_pid = 0;
    if unsafe { AXUIElementGetPid(hit.0, &mut surface_pid) } != 0
        || surface_pid == std::process::id() as i32
        || crate::tile_rules::application_id(surface_pid)
            .as_deref()
            .is_some_and(transient_system_bundle)
        || excluded_role(hit.0, pointer_focus_role_excluded)
    {
        return None;
    }
    let hit_window = attr(hit.0, "AXTopLevelUIElement")
        .or_else(|| attr(hit.0, "AXWindow"))
        .or_else(|| {
            let role = attr(hit.0, "AXRole")?;
            unsafe { CFEqual(role.0, cf(ns_string!("AXWindow"))) }.then_some(hit)
        })?;
    // A compositor-corroborated real window may omit its subrole or report
    // AXUnknown (including browser windows). Reject known auxiliary/modal
    // surfaces, not every value other than AXStandardWindow.
    let mut hit_pid = 0;
    if unsafe { AXUIElementGetPid(hit_window.0, &mut hit_pid) } != 0
        || hit_pid == std::process::id() as i32
        || !accepts_pointer_focus(hit_window.0, hit_pid, front_pid)
    {
        return None;
    }
    let hit_id = window_id(hit_window.0);
    let (owner, id) = crate::focus::pointer_target(first, hits, hit_pid, hit_id);
    if hit_pid == owner && hit_id == Some(id) {
        return Some((hit_window, hit_pid));
    }
    let window = window_for_id(owner, id)?;
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(window.0, &mut pid) } != 0
        || pid != owner
        || pid == std::process::id() as i32
        || !accepts_pointer_focus(window.0, owner, front_pid)
    {
        return None;
    }
    Some((window, pid))
}
pub fn focus(window: Cf, pid: i32) -> bool {
    if crate::desktop_mode::active() {
        return false;
    }
    let Some(app) = application(pid) else {
        return false;
    };
    // Raising a background window alone does not make its app active.
    crate::interaction_trace::mark(crate::interaction_trace::Stage::NativeRequest);
    unsafe {
        AXUIElementSetAttributeValue(app.0, cf(ns_string!("AXFrontmost")), kCFBooleanTrue);
    }
    focus_only_window(window)
}

pub(crate) fn focus_only_window(window: Cf) -> bool {
    crate::interaction_trace::mark(crate::interaction_trace::Stage::NativeRequest);
    unsafe {
        AXUIElementSetAttributeValue(window, cf(ns_string!("AXMain")), kCFBooleanTrue);
        AXUIElementSetAttributeValue(window, cf(ns_string!("AXFocused")), kCFBooleanTrue);
        AXUIElementPerformAction(window, cf(ns_string!("AXRaise"))) == 0
    }
}
pub struct Observer {
    handle: Owned,
    pub geometry_fallback: bool,
}
impl Observer {
    pub fn new(pid: i32, window: Option<Cf>, geometry_fallback: bool) -> Option<Self> {
        let app = application(pid)?;
        let mut observer = ptr::null();
        if unsafe { AXObserverCreate(pid, changed, &mut observer) } != 0 {
            return None;
        }
        let this = Self {
            handle: Owned::new(observer)?,
            geometry_fallback,
        };
        for name in [
            "AXFocusedWindowChanged",
            "AXSheetCreated",
            "AXFocusedUIElementChanged",
            "AXMainWindowChanged",
            "AXWindowCreated",
            "AXApplicationHidden",
            "AXApplicationShown",
        ] {
            this.subscribe(app.0, name);
        }
        if let Some(w) = window {
            if geometry_fallback {
                this.subscribe(w, "AXMoved");
                this.subscribe(w, "AXResized");
            }
            for name in [
                "AXUIElementDestroyed",
                "AXWindowMiniaturized",
                "AXWindowDeminiaturized",
            ] {
                this.subscribe(w, name);
            }
        }
        unsafe {
            CFRunLoopAddSource(
                CFRunLoopGetMain(),
                AXObserverGetRunLoopSource(observer),
                kCFRunLoopCommonModes,
            );
        }
        Some(this)
    }
    fn subscribe(&self, element: Cf, name: &str) {
        unsafe {
            AXObserverAddNotification(
                self.handle.0,
                element,
                cf(&NSString::from_str(name)),
                ptr::null_mut(),
            );
        }
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        unsafe {
            CFRunLoopRemoveSource(
                CFRunLoopGetMain(),
                AXObserverGetRunLoopSource(self.handle.0),
                kCFRunLoopCommonModes,
            );
        }
    }
}
extern "C" fn changed(_: Cf, _: Cf, notification: Cf, _: *mut c_void) {
    crate::window_server::queue_accessibility_event(
        equals_text(notification, "AXFocusedWindowChanged")
            || equals_text(notification, "AXMainWindowChanged"),
    );
}

/// Dock publishes presentation transitions independently of the frontmost app.
/// Notification names are documented by yabai's mission_control.c (MIT).
pub struct DesktopObserver {
    handle: Owned,
    pub pid: i32,
}
impl DesktopObserver {
    pub fn dock_pid() -> Option<i32> {
        use objc2::{class, msg_send};
        unsafe {
            let apps: crate::native::Obj = msg_send![class!(NSRunningApplication), runningApplicationsWithBundleIdentifier:ns_string!("com.apple.dock")];
            let app: crate::native::Obj = msg_send![apps, firstObject];
            if app.is_null() {
                None
            } else {
                Some(msg_send![app, processIdentifier])
            }
        }
    }
    pub fn new(pid: i32) -> Option<Self> {
        let app = application(pid)?;
        let mut raw = ptr::null();
        if unsafe { AXObserverCreate(pid, desktop_changed, &mut raw) } != 0 {
            return None;
        }
        let this = Self {
            handle: Owned::new(raw)?,
            pid,
        };
        for (name, _) in crate::desktop_mode::NOTIFICATIONS {
            if unsafe {
                AXObserverAddNotification(
                    this.handle.0,
                    app.0,
                    cf(&NSString::from_str(name)),
                    ptr::null_mut(),
                )
            } != 0
            {
                return None;
            }
        }
        unsafe {
            CFRunLoopAddSource(
                CFRunLoopGetMain(),
                AXObserverGetRunLoopSource(this.handle.0),
                kCFRunLoopCommonModes,
            );
        }
        Some(this)
    }
}
impl Drop for DesktopObserver {
    fn drop(&mut self) {
        unsafe {
            CFRunLoopRemoveSource(
                CFRunLoopGetMain(),
                AXObserverGetRunLoopSource(self.handle.0),
                kCFRunLoopCommonModes,
            );
        }
        crate::desktop_mode::update(crate::desktop_mode::Mode::Normal);
    }
}
extern "C" fn desktop_changed(_: Cf, _: Cf, notification: Cf, _: *mut c_void) {
    if let Some((_, mode)) = crate::desktop_mode::NOTIFICATIONS
        .iter()
        .find(|(name, _)| equals_text(notification, name))
    {
        crate::desktop_mode::update(*mode);
    }
}

/// Only standard, movable/resizable windows participate. Dialogs stay floating.
pub fn tileable(window: Cf) -> bool {
    tileable_geometry(window).is_some()
}
pub(crate) fn tileable_geometry(window: Cf) -> Option<(NSPoint, NSSize)> {
    movable_geometry(window).filter(|_| resizable(window))
}
pub fn resizable(window: Cf) -> bool {
    settable(window, ns_string!("AXSize"))
}
fn settable(window: Cf, name: &NSString) -> bool {
    read_settable(window, name, &mut false)
}
fn read_settable(window: Cf, name: &NSString, busy: &mut bool) -> bool {
    unsafe extern "C" {
        fn AXUIElementIsAttributeSettable(element: Cf, name: Cf, result: *mut bool) -> i32;
    }
    let mut result = false;
    let status = unsafe { AXUIElementIsAttributeSettable(window, cf(name), &mut result) };
    *busy |= status == CANNOT_COMPLETE;
    status == 0 && result
}
pub fn movable_standard(window: Cf) -> bool {
    movable_geometry(window).is_some()
}
pub(crate) fn movable_geometry(window: Cf) -> Option<(NSPoint, NSSize)> {
    // Keep the role, modal/minimized/fullscreen flags and geometry in one
    // snapshot. An unsupported batch retains the individual-read fallback.
    let frame = standard_geometry(window).ok()??;
    (!system_utility_window(window) && settable(window, ns_string!("AXPosition"))).then_some(frame)
}
fn finder_utility_identifier(identifier: Cf) -> bool {
    // Finder exposes its copy panel as a resizable AXStandardWindow.
    unsafe {
        CFEqual(identifier, cf(ns_string!("Info")))
            || CFEqual(identifier, cf(ns_string!("Inspector")))
            || CFEqual(identifier, cf(ns_string!("Progress")))
    }
}
fn excluded_system_window(
    bundle: Option<&str>,
    identifier: impl FnOnce() -> Option<Owned>,
) -> bool {
    bundle.is_some_and(transient_system_bundle)
        || (bundle == Some("com.apple.finder")
            && identifier().is_some_and(|value| finder_utility_identifier(value.0)))
}
pub(crate) use crate::system_panels::transient as transient_system_bundle;
fn system_utility_window(window: Cf) -> bool {
    system_utility_window_checked(window, &mut false)
}
fn system_utility_window_checked(window: Cf, busy: &mut bool) -> bool {
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(window, &mut pid) } != 0 {
        return true;
    }
    let bundle = crate::tile_rules::application_id(pid);
    excluded_system_window(bundle.as_deref(), || {
        read_attr(window, "AXIdentifier", busy)
    })
}
/// Temporarily suppress AppKit's own AX geometry animation, restoring the exact
/// app attribute when this transaction ends (Rectangle PR #285).
pub struct GeometrySession(Option<Owned>);
impl GeometrySession {
    pub fn shared(window: Cf) -> Option<std::rc::Rc<Self>> {
        thread_local! {static SESSIONS: std::cell::RefCell<std::collections::HashMap<i32,std::rc::Weak<GeometrySession>>> = std::cell::RefCell::new(std::collections::HashMap::new());}
        let mut pid = 0;
        if unsafe { AXUIElementGetPid(window, &mut pid) } != 0 {
            return None;
        }
        SESSIONS.with(|sessions| {
            let mut sessions = sessions.borrow_mut();
            if let Some(session) = sessions.get(&pid).and_then(std::rc::Weak::upgrade) {
                return Some(session);
            }
            sessions.retain(|_, session| session.strong_count() > 0);
            let session = std::rc::Rc::new(Self::new(window));
            sessions.insert(pid, std::rc::Rc::downgrade(&session));
            Some(session)
        })
    }
    pub fn new(window: Cf) -> Self {
        let mut pid = 0;
        if unsafe { AXUIElementGetPid(window, &mut pid) } != 0 {
            return Self(None);
        }
        let Some(app) = application(pid) else {
            return Self(None);
        };
        if flag(app.0, "AXEnhancedUserInterface")
            && unsafe {
                AXUIElementSetAttributeValue(
                    app.0,
                    cf(ns_string!("AXEnhancedUserInterface")),
                    kCFBooleanFalse,
                )
            } == 0
        {
            Self(Some(app))
        } else {
            Self(None)
        }
    }
}
impl Drop for GeometrySession {
    fn drop(&mut self) {
        if let Some(app) = &self.0 {
            unsafe {
                AXUIElementSetAttributeValue(
                    app.0,
                    cf(ns_string!("AXEnhancedUserInterface")),
                    kCFBooleanTrue,
                );
            }
        }
    }
}
/// Keep shared edges aligned and never pass fractional AX geometry to apps.
pub(crate) fn integral_frame(frame: objc2_foundation::NSRect) -> objc2_foundation::NSRect {
    let x = frame.origin.x.round();
    let y = frame.origin.y.round();
    crate::native::rect(
        x,
        y,
        (frame.origin.x + frame.size.width).round() - x,
        (frame.origin.y + frame.size.height).round() - y,
    )
}
fn geometry_allowed() -> bool {
    !crate::desktop_mode::active() && !crate::ui::geometry_barrier_pending()
}
fn write_geometry(window: Cf, attribute: &NSString, value: Cf) -> i32 {
    if !geometry_allowed() {
        return -25202;
    }
    crate::interaction_trace::mark(crate::interaction_trace::Stage::FirstAx);
    crate::interaction_trace::count(crate::interaction_trace::Counter::AxWrite);
    unsafe { AXUIElementSetAttributeValue(window, cf(attribute), value) }
}
pub fn set_frame(window: Cf, frame: objc2_foundation::NSRect) -> bool {
    crate::desktop_mode::refresh();
    set_frame_while(window, frame, || true)
}
/// The caller has refreshed presentation just before a bounded native batch.
pub(crate) fn set_frame_while(
    window: Cf,
    frame: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
) -> bool {
    place_while(window, frame, true, proceed)
}

/// Used only for an initial cross-display move whose current AX and Quartz
/// sizes are both exactly the requested size. A retry uses the full setter.
pub(crate) fn move_while(
    window: Cf,
    frame: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
) -> bool {
    place_while(window, frame, false, proceed)
}

fn place_while(
    window: Cf,
    frame: objc2_foundation::NSRect,
    resize: bool,
    proceed: impl Fn() -> bool,
) -> bool {
    if !proceed() || !geometry_allowed() || !bounded_window(window) {
        return false;
    }
    unsafe extern "C" {
        fn AXValueCreate(kind: u32, value: *const c_void) -> Cf;
    }
    if !frame.origin.x.is_finite()
        || !frame.origin.y.is_finite()
        || !frame.size.width.is_finite()
        || !frame.size.height.is_finite()
        || frame.size.width < 80.
        || frame.size.height < 60.
    {
        return false;
    }
    let _session = GeometrySession::shared(window);
    let frame = integral_frame(frame);
    let Some(p) = Owned::new(unsafe { AXValueCreate(1, (&frame.origin as *const NSPoint).cast()) })
    else {
        return false;
    };
    // A synchronous write can reenter AppKit: check barriers inside each setter.
    let failed = std::cell::Cell::new(false);
    let write = |attribute: &NSString, value: Cf| {
        if failed.get() || !proceed() {
            return false;
        }
        let status = write_geometry(window, attribute, value);
        if matches!(status, -25202 | -25204 | -25211) {
            failed.set(true);
        }
        status == 0
    };
    let position = || write(ns_string!("AXPosition"), p.0);
    if !resize {
        return position();
    }
    let Some(s) = Owned::new(unsafe { AXValueCreate(2, (&frame.size as *const NSSize).cast()) })
    else {
        return false;
    };
    apply_frame(|| write(ns_string!("AXSize"), s.0), position)
}

/// Intermediate animation frames only write attributes that changed. The final
/// frame uses set_frame's full transaction and is verified separately.
pub(crate) fn set_frame_step_while(
    window: Cf,
    previous: objc2_foundation::NSRect,
    next: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
) -> bool {
    frame_step(window, previous, next, proceed, 0.08)
}

/// Provisional neighbours have a shorter budget than the grabbed edge.
pub(crate) fn set_live_frame_step(
    window: Cf,
    previous: objc2_foundation::NSRect,
    next: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
) -> bool {
    transient_frame_step(window, previous, next, proceed, ReadBudget::Live.seconds())
}

/// Held resize must not wait on a busy application for the ordinary AX budget.
pub(crate) fn set_grabbed_frame_step(
    window: Cf,
    previous: objc2_foundation::NSRect,
    next: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
) -> bool {
    transient_frame_step(window, previous, next, proceed, 0.016)
}

fn transient_frame_step(
    window: Cf,
    previous: objc2_foundation::NSRect,
    next: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
    timeout: f32,
) -> bool {
    let accepted = frame_step(window, previous, next, proceed, timeout);
    ReadBudget::Normal.set(window);
    accepted
}
fn frame_step(
    window: Cf,
    previous: objc2_foundation::NSRect,
    next: objc2_foundation::NSRect,
    proceed: impl Fn() -> bool,
    timeout: f32,
) -> bool {
    let next = integral_frame(next);
    let changed = frame_changes(integral_frame(previous), next);
    if changed == (false, false) {
        // The first sample and rounded easing endpoints often coincide. No
        // native write means no need to enumerate WindowServer for permission.
        return true;
    }
    if !proceed()
        || !geometry_allowed()
        || window.is_null()
        || unsafe { CFGetTypeID(window) != AXUIElementGetTypeID() }
        || unsafe { AXUIElementSetMessagingTimeout(window, timeout) } != 0
    {
        return false;
    }
    unsafe extern "C" {
        fn AXValueCreate(kind: u32, value: *const c_void) -> Cf;
    }
    apply_changed_frame(
        changed,
        || proceed() && geometry_allowed(),
        || {
            let Some(value) =
                Owned::new(unsafe { AXValueCreate(2, (&next.size as *const NSSize).cast()) })
            else {
                return false;
            };
            write_geometry(window, ns_string!("AXSize"), value.0) == 0
        },
        || {
            let Some(value) =
                Owned::new(unsafe { AXValueCreate(1, (&next.origin as *const NSPoint).cast()) })
            else {
                return false;
            };
            write_geometry(window, ns_string!("AXPosition"), value.0) == 0
        },
    )
}
fn frame_changes(a: objc2_foundation::NSRect, b: objc2_foundation::NSRect) -> (bool, bool) {
    (
        (a.size.width - b.size.width).abs() >= 0.5 || (a.size.height - b.size.height).abs() >= 0.5,
        (a.origin.x - b.origin.x).abs() >= 0.5 || (a.origin.y - b.origin.y).abs() >= 0.5,
    )
}

fn apply_changed_frame(
    changed: (bool, bool),
    mut allowed: impl FnMut() -> bool,
    size: impl FnOnce() -> bool,
    position: impl FnOnce() -> bool,
) -> bool {
    if changed.0 && (!allowed() || !size()) {
        return false;
    }
    if changed.1 {
        // An AX size write can run a nested loop and enter Mission Control.
        // Authorization for that write does not authorize the next position.
        if !allowed() {
            return false;
        }
        return position();
    }
    true
}

// An app may clamp the first expansion against the old screen edge. Apply the
// size again at the final position so an expanded sibling fills its entire tile.
// Resizing can itself shift the origin (screen constraints/anchored edges), so
// commit the position once more after the final size.
fn apply_frame(mut size: impl FnMut() -> bool, mut position: impl FnMut() -> bool) -> bool {
    size();
    position();
    let sized = size();
    let moved = position();
    moved && sized
}
#[cfg(test)]
mod placement_tests {
    use super::*;
    #[test]
    fn title_background_requires_a_distinct_inset_content_view_and_avoids_the_label() {
        let rect = |x, y, w, h| (NSPoint::new(x, y), NSSize::new(w, h));
        let win = rect(1285., 41., 1265., 1334.);
        let title = rect(1371., 49., 105., 16.);
        let content = rect(1285., 71., 1265., 1304.);
        let hit = |x, y, c| title_background(NSPoint::new(x, y), win, title, c);
        assert!(hit(1918., 51., content));
        assert!(hit(1395., 47., content));
        assert!(!hit(1395., 51., content));
        assert!(!hit(1395., 45., content));
        assert!(!hit(1918., 71., content));
        assert!(!hit(1918., 51., win));
        assert!(!hit(1918., 51., rect(1285., 71., 1265., 50.)));
        assert!(!hit(1918., 51., rect(1285., 63., 1265., 1312.)));
        assert!(!hit(1918., 51., rect(1285., 71., 1200., 1304.)));
    }

    #[test]
    fn only_a_trailing_title_spacer_can_extend_the_grip_area() {
        let rect = |x, y, w, h| (NSPoint::new(x, y), NSSize::new(w, h));
        let win = rect(-1060., 41., 1060., 613.);
        for height in [40., 41.] {
            let bar = rect(-974., 41., 974., height);
            let gap = rect(-42., 41., 42., height);
            let tab = rect(-946., 41., 870., height);
            let test = |x, parent, child| trailing_spacer(NSPoint::new(x, 51.), win, parent, child);
            assert!(test(-32., bar, gap));
            assert!(test(-400., bar, rect(-656., 41., 656., height)));
            assert!(!test(-32., win, win));
            assert!(!test(-32., bar, bar));
            assert!(!test(-400., tab, tab));
            assert!(!test(-400., bar, tab));
            assert!(!test(-42., bar, gap));
            assert!(!test(-25., bar, gap));
            assert!(!test(-32., bar, rect(-42., 50., 42., height)));
        }
    }

    #[test]
    fn scan_timeouts_are_local_and_invalid_elements_do_not_imply_a_hung_owner() {
        assert_eq!(ReadBudget::for_attempt(0).seconds(), 0.012);
        assert_eq!(ReadBudget::for_attempt(1).seconds(), 0.032);
        assert_eq!(ReadBudget::for_attempt(2).seconds(), 0.080);
        for invalid in [ptr::null(), cf(ns_string!("not an AX element"))] {
            assert_eq!(scan_geometry(invalid, ReadBudget::Quick), Ok(None));
            assert_eq!(standard_geometry(invalid), Ok(None));
            assert!(movable_geometry(invalid).is_none());
            assert_eq!(scan_tileable(invalid, ReadBudget::Quick), Ok(None));
        }
    }

    #[test]
    fn discovery_rejects_dialogs_and_modal_windows_even_when_geometry_is_available() {
        let standard = Some(cf(ns_string!("AXStandardWindow")));
        let dialog = Some(cf(ns_string!("AXDialog")));
        let yes = Some(unsafe { kCFBooleanTrue });
        let no = Some(unsafe { kCFBooleanFalse });
        let mut busy = false;
        assert!(standard_window(ptr::null(), standard, no, &mut busy));
        assert!(!standard_window(ptr::null(), standard, yes, &mut busy));
        assert!(!standard_window(ptr::null(), dialog, no, &mut busy));
        assert!(!busy);
    }

    #[test]
    fn dead_ax_elements_do_not_trigger_individual_geometry_requests() {
        for error in [-25204, -25202, -25211] {
            assert!(!allows_individual_reads(error));
        }
        for supported_fallback in [-25205, -25208, -25212] {
            assert!(allows_individual_reads(supported_fallback));
        }
    }
    #[test]
    fn null_create_copy_results_do_not_construct_an_owner() {
        assert!(Owned::new(ptr::null()).is_none());
    }
    #[test]
    fn close_rejects_missing_and_non_ax_objects() {
        assert!(!request_close(ptr::null()));
        assert!(!request_close(cf(ns_string!("not an AX window"))));
    }
    #[test]
    fn ambiguous_close_replies_are_not_refusals() {
        assert!(close_may_have_run(-25204)); // The app can close after AX times out.
        assert!(close_may_have_run(-25202)); // The action can destroy its own target.
        assert!(!close_may_have_run(-25206)); // AXPress is not supported.
        assert!(!close_may_have_run(-25211)); // Accessibility is disabled.
    }

    #[test]
    #[ignore = "CPU-only AX key preparation benchmark; run with --release --ignored --nocapture"]
    fn benchmark_attribute_keys() {
        let keys = [
            "AXPosition",
            "AXSize",
            "AXRole",
            "AXSubrole",
            "AXFullScreen",
            "AXMinimized",
            "AXEnhancedUserInterface",
        ];
        let iterations = 50_000;
        let start = std::time::Instant::now();
        for _ in 0..iterations {
            for key in keys {
                let value = NSString::from_str(std::hint::black_box(key));
                assert!(unsafe { CFEqual(cf(&value), cf(common_attribute_key(key).unwrap())) });
            }
        }
        let old = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..iterations {
            for key in keys {
                let value = common_attribute_key(std::hint::black_box(key)).unwrap();
                assert!(unsafe { CFEqual(cf(value), cf(common_attribute_key(key).unwrap())) });
            }
        }
        let new = start.elapsed();
        let count = iterations * keys.len();
        println!(
            "attribute_keys samples={count} before_ns={:.1} after_ns={:.1} speedup={:.2}",
            old.as_nanos() as f64 / count as f64,
            new.as_nanos() as f64 / count as f64,
            old.as_secs_f64() / new.as_secs_f64()
        );
    }
    #[test]
    fn static_attribute_keys_preserve_names_and_unknown_attributes_use_the_fallback() {
        for key in [
            "AXChildren",
            "AXEnhancedUserInterface",
            "AXFocusedUIElement",
            "AXFocusedWindow",
            "AXFullScreen",
            "AXIdentifier",
            "AXMinimized",
            "AXModal",
            "AXParent",
            "AXPosition",
            "AXRole",
            "AXSheets",
            "AXSize",
            "AXSubrole",
            "AXWindow",
            "AXWindows",
        ] {
            let expected = NSString::from_str(key);
            assert!(unsafe { CFEqual(cf(common_attribute_key(key).unwrap()), cf(&expected)) });
        }
        for key in ["", "AXCustomAttribute", "AXRôle", "AXWindow "] {
            assert!(common_attribute_key(key).is_none());
        }
    }
    #[test]
    #[ignore = "read-only focused AX roles diagnostic; requires an interactive desktop"]
    fn inspect_native_focus_roles() {
        use objc2::{class, msg_send, runtime::AnyObject};
        objc2::rc::autoreleasepool(|_| unsafe {
            let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let front: *mut AnyObject = msg_send![ws, frontmostApplication];
            assert!(!front.is_null(), "An interactive session is required");
            let pid: i32 = msg_send![front, processIdentifier];
            println!("front_pid={pid} protected={}", focus_is_protected(pid));
            println!(
                "native_menu_open={:?}",
                crate::window_server::inspect_menu_open()
            );
            let root = Owned::new(AXUIElementCreateSystemWide()).unwrap();
            for (label, root) in [("system", root), ("front", application(pid).unwrap())] {
                let mut element = attr(root.0, "AXFocusedUIElement");
                for depth in 0..6 {
                    let Some(current) = element else { break };
                    for key in ["AXRole", "AXSubrole"] {
                        let value = attr(current.0, key);
                        let roles: Vec<_> = [
                            "AXMenu",
                            "AXMenuItem",
                            "AXMenuBar",
                            "AXMenuBarItem",
                            "AXWindow",
                            "AXApplication",
                            "AXTextField",
                            "AXSecureTextField",
                        ]
                        .into_iter()
                        .filter(|role| value.as_ref().is_some_and(|v| equals_text(v.0, role)))
                        .collect();
                        println!("{label} depth={depth} {key}={roles:?}");
                    }
                    element = attr(current.0, "AXParent");
                }
            }
        });
    }

    #[test]
    fn unidentified_sibling_keeps_two_verified_windows_without_proving_absence() {
        let rows = [Ok(Some((31, "first"))), Err(()), Ok(Some((42, "second")))];
        let inventory = collect_window_inventory(rows.into_iter());
        assert_eq!(
            inventory.windows,
            std::collections::HashMap::from([(31, "first"), (42, "second")])
        );
        assert!(!inventory.confirms_absence(99));

        let inventory = collect_window_inventory([rows[0], Ok(None), rows[2]].into_iter());
        assert!(inventory.confirms_absence(99)); // An identified AXDesktop is ignored.
        assert!(!inventory.confirms_absence(31));
    }
    #[test]
    #[ignore = "read-only Finder inventory; requires AX and a visible disposable Finder folder"]
    fn finder_desktop_does_not_hide_real_folder_windows() {
        objc2::rc::autoreleasepool(|_| {
            assert!(trusted(), "Accessibility is required");
            let pid = std::env::var("AMSPACE_FINDER_PID")
                .unwrap()
                .parse()
                .unwrap();
            let folder = std::env::var("AMSPACE_FINDER_WINDOW")
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(
                crate::tile_rules::application_id(pid).as_deref(),
                Some("com.apple.finder")
            );
            let app = application(pid).unwrap();
            let rows = attr(app.0, "AXWindows").unwrap();
            assert!(array(rows.0).any(|w| {
                window_id(w).is_none()
                    && attr(w, "AXSubrole").is_some_and(|role| equals_text(role.0, "AXDesktop"))
            }));
            let windows = application_windows(pid).expect("Finder inventory must remain valid");
            let window = windows
                .get(&folder)
                .expect("Folder must remain in inventory");
            assert!(tileable(window.0));
        });
    }

    #[test]
    #[ignore = "read-only AX benchmark; set AMSPACE_BENCH_PID to a process with a stable window"]
    fn benchmark_window_geometry() {
        use std::time::Instant;
        let pid = std::env::var("AMSPACE_BENCH_PID").unwrap().parse().unwrap();
        let windows = application_windows(pid).unwrap();
        let (&id, window) = windows
            .iter()
            .filter(|(_, w)| geometry_individual(w.0).is_some())
            .min_by_key(|(id, _)| **id)
            .expect("benchmark needs a non-minimized, non-fullscreen window");
        let expected = geometry_individual(window.0).unwrap();
        let mut samples = [Vec::new(), Vec::new()];
        for round in 0..10 {
            for variant in [round % 2, 1 - round % 2] {
                let read = [geometry_individual, geometry][variant];
                let start = Instant::now();
                for _ in 0..64 {
                    assert_eq!(read(window.0), Some(expected));
                }
                samples[variant].push(start.elapsed().as_secs_f64() * 1e6 / 64.);
            }
        }
        for (label, mut times) in ["individual", "batch"].into_iter().zip(samples) {
            times.sort_by(f64::total_cmp);
            println!(
                "window={id} {label}: {:.1} µs/read (median of 10 rounds)",
                (times[4] + times[5]) / 2.
            );
        }
    }
    #[test]
    fn array_traversal_retains_source_and_checks_types() {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        objc2::rc::autoreleasepool(|_| unsafe {
            let value = NSString::from_str("retained item");
            let source: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject:&*value];
            let mut entries = array(Retained::as_ptr(&source).cast());
            drop(source);
            drop(value);
            assert_eq!(entries.len(), 1);
            assert!(equals_text(entries.next().unwrap(), "retained item"));
            assert_eq!(entries.len(), 0);
            assert_eq!(entries.next(), None);
            assert_eq!(array(ptr::null()).len(), 0);
            assert_eq!(array(cf(ns_string!("not an array"))).next(), None);
        });
    }
    #[test]
    fn dialogs_sheets_and_password_fields_protect_keyboard_focus() {
        for role in [
            "AXDialog",
            "AXSystemDialog",
            "AXSheet",
            "AXDrawer",
            "AXSecureTextField",
        ] {
            assert!(protected_focus_role(cf(&NSString::from_str(role))));
        }
        for role in ["AXWindow", "AXStandardWindow", "AXTextField", "AXUnknown"] {
            assert!(!protected_focus_role(cf(&NSString::from_str(role))));
        }
        assert!(!protected_focus_role(ptr::null()));
        assert!(pointer_focus_role_excluded(cf(ns_string!("AXDesktop"))));
        for role in ["AXMenu", "AXMenuItem", "AXMenuBarItem"] {
            assert!(protected_focus_role(cf(&NSString::from_str(role))));
        }
        assert!(!protected_focus_role(cf(ns_string!("AXMenuBar"))));
    }
    #[test]
    fn pointer_panels_require_evidence_beyond_unknown_subrole() {
        let role = cf(ns_string!("AXWindow"));
        let unknown = cf(ns_string!("AXUnknown"));
        let popup = cf(ns_string!("AXPopover"));
        let document = cf(ns_string!("AXStandardWindow"));
        let window = cf(ns_string!("focused"));
        let main = cf(ns_string!("main"));
        let missing = ptr::null();
        assert!(pointer_panel(role, unknown, window, main));
        assert!(pointer_panel(
            role,
            cf(ns_string!("AXFloatingWindow")),
            window,
            main
        ));
        assert!(pointer_panel(popup, missing, window, missing));
        assert!(pointer_panel(role, popup, window, window));
        assert!(!pointer_panel(role, unknown, window, window));
        assert!(!pointer_panel(role, unknown, window, missing));
        assert!(!pointer_panel(role, document, window, main));
        assert!(!pointer_panel(role, missing, window, main));
    }
    #[test]
    fn protected_window_fields_distinguish_quick_look_sheets_modals_and_fullscreen() {
        let missing = ptr::null();
        let normal = [
            cf(ns_string!("AXWindow")),
            cf(ns_string!("AXUnknown")),
            missing,
            missing,
            missing,
        ];
        let yes = unsafe { kCFBooleanTrue };
        let attached = geometry_keys(false); // Any nonempty CFArray stands for AXSheets.
        for (index, value) in [
            (0, cf(ns_string!("AXSheet"))),
            (1, cf(ns_string!("AXSystemDialog"))),
            (1, cf(ns_string!("Quick Look"))),
            (2, yes),
            (3, objc2::rc::Retained::as_ptr(&attached).cast()),
        ] {
            let mut fields = normal;
            fields[index] = value;
            assert!(protected_window_fields(fields, false, false));
            assert!(protected_window_fields(fields, true, false));
            assert!(protected_window_fields(fields, true, true));
        }
        assert!(!protected_window_fields(normal, true, true));
        let mut folder = normal;
        folder[1] = cf(ns_string!("AXStandardWindow"));
        assert!(!protected_window_fields(folder, true, false));
        assert!(!protected_window_fields(folder, true, true));
        let mut fields = normal;
        fields[4] = yes;
        assert!(protected_window_fields(fields, true, false));
        assert!(!protected_window_fields(fields, false, false));
    }

    #[test]
    fn authentication_services_never_enter_a_layout_or_scene_as_normal_apps() {
        for agent in [
            "com.apple.LocalAuthentication.UIAgent",
            "com.apple.SecurityAgent",
            "com.apple.tcc.AuthorizationPromptService",
            "com.apple.AMSUIAuthenticationViewService",
            "com.apple.AMSUIPaymentViewService",
            "com.apple.StoreKit.UIService",
        ] {
            assert!(
                excluded_system_window(Some(agent), || panic!("no AX identifier needed")),
                "{agent}"
            );
        }
        for host in [
            "com.apple.AppStore",
            "com.apple.systempreferences",
            "com.apple.Safari",
            "org.example.SecurityAgent",
        ] {
            assert!(!transient_system_bundle(host), "{host}");
        }
    }

    #[test]
    fn finder_utility_windows_stay_out_of_the_grid_without_excluding_folders() {
        fn identifier(name: &NSString) -> Owned {
            Owned(unsafe { CFRetain(cf(name)) })
        }
        for name in [
            ns_string!("Info"),
            ns_string!("Inspector"),
            ns_string!("Progress"),
        ] {
            assert!(excluded_system_window(Some("com.apple.finder"), || {
                Some(identifier(name))
            }));
        }
        for name in [ns_string!("FinderWindow"), ns_string!("Progress report")] {
            assert!(!excluded_system_window(Some("com.apple.finder"), || {
                Some(identifier(name))
            }));
        }
        assert!(!excluded_system_window(Some("com.apple.finder"), || None));
        assert!(!excluded_system_window(Some("org.example.editor"), || {
            Some(identifier(ns_string!("Progress")))
        }));
        assert!(excluded_system_window(
            Some("com.apple.archiveutility"),
            || None
        ));
        assert!(excluded_system_window(
            Some("com.apple.accessibility.universalAccessAuthWarn"),
            || None
        ));
        assert!(!excluded_system_window(None, || None));
    }
    #[test]
    #[ignore = "metadata microbenchmark; run with --release --ignored --nocapture"]
    fn benchmark_window_metadata() {
        objc2::rc::autoreleasepool(|_| unsafe {
            use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
            let entry: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
            let value: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithInt:42i32];
            let keys = [
                ns_string!("kCGWindowNumber"),
                ns_string!("kCGWindowLayer"),
                ns_string!("kCGWindowOwnerPID"),
                ns_string!("kCGWindowAlpha"),
            ];
            for key in keys {
                let _: () = msg_send![&entry, setObject:&*value, forKey:key];
            }
            let entries: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
            for _ in 0..64 {
                let _: () = msg_send![&entries, addObject:&*entry];
            }
            let start = std::time::Instant::now();
            let mut sum = 0;
            for _ in 0..10_000 {
                for entry in array(std::hint::black_box(Retained::as_ptr(&entries).cast())) {
                    for key in keys {
                        sum += number(get(entry, key)).unwrap();
                    }
                }
            }
            assert_eq!(std::hint::black_box(sum), 64 * 10_000 * 4 * 42);
            println!(
                "metadata_ns_per_window={:.1}",
                start.elapsed().as_nanos() as f64 / 640_000.
            );
        });
    }
    #[test]
    fn unknown_or_missing_accessibility_role_does_not_hide_a_real_window() {
        for role in ["AXWindow", "AXUnknown", "AXDialog"] {
            assert!(!auxiliary_window_role(cf(&NSString::from_str(role))));
        }
        assert!(!auxiliary_window_role(ptr::null()));
        for role in ["AXMenu", "AXPopover", "AXToolTip"] {
            assert!(auxiliary_window_role(cf(&NSString::from_str(role))));
        }
    }
    #[test]
    fn native_pointer_focus_accepts_unknown_roles_but_not_auxiliary_or_modal_surfaces() {
        for role in ["AXWindow", "AXStandardWindow", "AXUnknown"] {
            assert!(!pointer_focus_role_excluded(cf(&NSString::from_str(role))));
        }
        assert!(!pointer_focus_role_excluded(ptr::null()));
        for role in [
            "AXMenu",
            "AXMenuBar",
            "AXMenuItem",
            "AXPopover",
            "AXToolTip",
            "AXDialog",
            "AXSystemDialog",
            "AXSheet",
            "AXSecureTextField",
        ] {
            assert!(pointer_focus_role_excluded(cf(&NSString::from_str(role))));
        }
    }
    #[test]
    fn fractional_window_opacity_is_not_truncated_to_transparent() {
        objc2::rc::autoreleasepool(|_| unsafe {
            use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
            for alpha in [0., 0.25, 0.95, 1.] {
                let number: Retained<AnyObject> =
                    msg_send![class!(NSNumber), numberWithDouble:alpha];
                assert_eq!(decimal(Retained::as_ptr(&number).cast()), Some(alpha));
            }
            assert_eq!(decimal(ptr::null()), None);
        });
    }
    #[test]
    fn final_resize_cannot_displace_the_requested_position() {
        use std::cell::Cell;
        let x = Cell::new(700.);
        let writes = Cell::new(0);
        assert!(apply_frame(
            || {
                writes.set(writes.get() + 1);
                // An app anchors its right edge when its final size changes.
                x.set(x.get() - 100.);
                true
            },
            || {
                x.set(-890.);
                true
            },
        ));
        assert_eq!(writes.get(), 2);
        assert_eq!(x.get(), -890.);
    }

    #[test]
    fn placement_reports_final_writes_even_when_initial_writes_fail() {
        use std::cell::Cell;
        let sizes = Cell::new(0);
        let positions = Cell::new(0);
        assert!(apply_frame(
            || {
                sizes.set(sizes.get() + 1);
                sizes.get() > 1
            },
            || {
                positions.set(positions.get() + 1);
                positions.get() > 1
            },
        ));
        assert!(!apply_frame(|| true, || false));
        assert!(!apply_frame(|| false, || true));
    }

    #[test]
    fn fractional_tiles_have_integer_final_geometry_and_shared_edges() {
        let a = integral_frame(crate::native::rect(-900., 41., 1660. / 3., 947.));
        let b = integral_frame(crate::native::rect(
            -900. + 1660. / 3. + 10.,
            41.,
            1660. / 3.,
            947.,
        ));
        assert_eq!(a.origin.x + a.size.width + 10., b.origin.x);
        for r in [a, b] {
            for value in [r.origin.x, r.origin.y, r.size.width, r.size.height] {
                assert_eq!(value, value.round());
            }
        }
    }

    #[test]
    fn animation_writes_only_changed_attributes() {
        let a = crate::native::rect(0., 0., 600., 400.);
        assert_eq!(frame_changes(a, a), (false, false));
        assert_eq!(
            frame_changes(a, crate::native::rect(20., 0., 600., 400.)),
            (false, true)
        );
        assert_eq!(
            frame_changes(a, crate::native::rect(0., 0., 700., 400.)),
            (true, false)
        );
        assert_eq!(
            frame_changes(a, crate::native::rect(0.1, 0.1, 600.1, 400.1)),
            (false, false)
        );
    }
    #[test]
    fn presentation_during_an_animation_size_write_cancels_the_remaining_position() {
        use std::cell::Cell;
        let allowed = Cell::new(true);
        let position = Cell::new(700.);
        assert!(!apply_changed_frame(
            (true, true),
            || allowed.get(),
            || {
                allowed.set(false);
                true
            },
            || {
                position.set(0.);
                true
            },
        ));
        assert_eq!(position.get(), 700.);
    }

    #[test]
    fn expansion_is_retried_after_moving_away_from_screen_edge() {
        use std::cell::Cell;
        let x = Cell::new(700.0_f64);
        let width = Cell::new(500.0_f64);
        assert!(apply_frame(
            || {
                width.set(1200.0_f64.min(1200. - x.get()));
                true
            },
            || {
                x.set(0.);
                true
            }
        ));
        assert_eq!(x.get() + width.get(), 1200.);
        assert_eq!(width.get(), 1200.);
    }
}
