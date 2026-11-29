//! AX notifications for Mosaico, independent of the focused-window border.
//! A callback never queries AX, enumerates windows, or allocates an action.
use super::*;
use crate::native::Obj;
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicI32, Ordering},
    time::{Duration, Instant},
};

const TRANSPORT: i32 = -25204;
fn success(status: i32) -> bool {
    matches!(status, 0 | -25209)
}
fn unsupported(status: i32) -> bool {
    matches!(status, -25207 | -25208)
}
static FRONT: AtomicI32 = AtomicI32::new(0);
pub(crate) fn note_front_pid(pid: i32) {
    FRONT.store(pid, Ordering::Release);
}
fn context(pid: i32, id: u32) -> *mut c_void {
    ((pid as u64) << 32 | u64::from(id)) as usize as *mut c_void
}
fn signals() -> [&'static NSString; 6] {
    [
        ns_string!("AXUIElementDestroyed"),
        ns_string!("AXWindowMiniaturized"),
        ns_string!("AXWindowDeminiaturized"),
        ns_string!("AXMoved"),
        ns_string!("AXResized"),
        ns_string!("AXTitleChanged"),
    ]
}
const REQUIRED: u8 = 0b1_1111;
unsafe extern "C" {
    fn AXObserverRemoveNotification(observer: Cf, element: Cf, name: Cf) -> i32;
}
struct Watched {
    element: Owned,
    mask: u8,
    alternate: u8,
    seen: bool,
    retry: bool,
}
struct Process {
    handle: Owned,
    app: Owned,
    create: bool,
    windows: HashMap<u32, Watched>,
}
fn add(handle: Cf, element: Cf, name: &NSString, ctx: *mut c_void) -> i32 {
    unsafe { AXObserverAddNotification(handle, element, cf(name), ctx) }
}
fn signal_name(index: usize, alternate: u8) -> &'static NSString {
    match (index, alternate & (1 << index) != 0) {
        (3, true) => ns_string!("AXWindowMoved"),
        (4, true) => ns_string!("AXWindowResized"),
        _ => signals()[index],
    }
}
impl Process {
    fn new(pid: i32) -> Option<Self> {
        Self::using(pid, changed)
    }
    fn using(pid: i32, callback: extern "C" fn(Cf, Cf, Cf, *mut c_void)) -> Option<Self> {
        let app = application(pid)?;
        let mut handle = ptr::null();
        if unsafe { AXObserverCreate(pid, callback, &mut handle) } != 0 {
            return None;
        }
        let handle = Owned::new(handle)?;
        let source = unsafe { AXObserverGetRunLoopSource(handle.0) };
        if source.is_null() {
            return None;
        }
        // Window-created is intentionally on the application, including when
        // it has no windows yet; destruction/title on individual windows only.
        let status = add(
            handle.0,
            app.0,
            ns_string!("AXWindowCreated"),
            context(pid, 0),
        );
        if status == TRANSPORT {
            return None;
        }
        let create = success(status);
        let _ = add(
            handle.0,
            app.0,
            ns_string!("AXFocusedWindowChanged"),
            context(pid, 0),
        );
        unsafe {
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        }
        Some(Self {
            handle,
            app,
            create,
            windows: HashMap::new(),
        })
    }
    fn sync(&mut self, pid: i32) -> bool {
        let Some(list) = attr(self.app.0, "AXWindows") else {
            return false;
        };
        if unsafe { CFGetTypeID(list.0) != CFArrayGetTypeID() } {
            return false;
        }
        let mut complete = self.create;
        let mut authoritative = true;
        for item in self.windows.values_mut() {
            item.seen = false;
        }
        for raw in array(list.0) {
            let id = match inventory_window_id(raw) {
                Ok(Some(id)) => id,
                Ok(None) => continue,
                Err(()) => {
                    authoritative = false;
                    continue;
                }
            };
            if self
                .windows
                .get(&id)
                .is_some_and(|w| !unsafe { CFEqual(w.element.0, raw) })
                && let Some(old) = self.windows.remove(&id)
            {
                Self::remove(self.handle.0, &old);
            }
            let w = self.windows.entry(id).or_insert_with(|| Watched {
                element: Owned(unsafe { CFRetain(raw) }),
                mask: 0,
                alternate: 0,
                seen: true,
                retry: true,
            });
            w.seen = true;
            if !w.retry {
                complete &= w.mask & REQUIRED == REQUIRED;
                continue;
            }
            w.retry = false;
            for (i, name) in signals().into_iter().enumerate() {
                if w.mask & (1 << i) != 0 {
                    continue;
                }
                let mut status = add(self.handle.0, raw, name, context(pid, id));
                if unsupported(status) && matches!(i, 3 | 4) {
                    status = add(self.handle.0, raw, signal_name(i, 1 << i), context(pid, id));
                    if success(status) {
                        w.alternate |= 1 << i;
                    }
                }
                if success(status) {
                    w.mask |= 1 << i;
                }
                if status == TRANSPORT {
                    w.retry = true;
                    break;
                }
            }
            complete &= w.mask & REQUIRED == REQUIRED;
            if w.retry {
                authoritative = false;
                break;
            }
        }
        // A partial read is not evidence of destruction; retain unseen observers
        // until an authoritative AXWindows list or process termination arrives.
        if authoritative {
            self.windows.retain(|_, w| {
                if !w.seen {
                    Self::remove(self.handle.0, w);
                }
                w.seen
            });
        }
        complete && authoritative
    }
    fn remove(handle: Cf, w: &Watched) {
        for i in 0..signals().len() {
            if w.mask & (1 << i) != 0 {
                unsafe {
                    AXObserverRemoveNotification(
                        handle,
                        w.element.0,
                        cf(signal_name(i, w.alternate)),
                    );
                }
            }
        }
    }
}
impl Drop for Process {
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
extern "C" fn changed(_: Cf, _: Cf, notice: Cf, ctx: *mut c_void) {
    let key = ctx as usize as u64;
    let pid = (key >> 32) as i32;
    let id = key as u32;
    if pid <= 0 || notice.is_null() {
        return;
    }
    let is = |name: &NSString| unsafe { CFEqual(notice, cf(name)) };
    if is(ns_string!("AXFocusedWindowChanged")) {
        if pid == FRONT.load(Ordering::Acquire) {
            crate::ui::keyboard_focus_changed();
        }
    } else if is(ns_string!("AXTitleChanged")) {
        if id != 0 {
            crate::window_server::queue_tiling_title(pid, id);
        }
    } else {
        let geometry = is(ns_string!("AXMoved"))
            || is(ns_string!("AXResized"))
            || is(ns_string!("AXWindowMoved"))
            || is(ns_string!("AXWindowResized"));
        crate::window_server::queue_tiling_ax(pid, (id != 0).then_some(id), !geometry);
    }
}
struct Owner {
    running: Retained<AnyObject>,
    process: Option<Process>,
    seen: u64,
    pending: bool,
    complete: bool,
    attempt: Option<Instant>,
}
#[derive(Default)]
pub(crate) struct TilingObservers {
    owners: HashMap<i32, Owner>,
    generation: u64,
    listed: bool,
    complete: bool,
}
impl TilingObservers {
    pub(crate) fn clear(&mut self) {
        self.owners.clear();
        self.listed = false;
        self.complete = false;
    }
    pub(crate) fn covered(&self) -> bool {
        self.complete
    }
    pub(crate) fn has_pending(&self) -> bool {
        self.owners.values().any(|p| p.pending)
    }
    pub(crate) fn window_change(&mut self, pid: i32) {
        if let Some(owner) = self.owners.get_mut(&pid) {
            owner.pending = true;
            self.complete = false;
        }
    }
    pub(crate) fn refresh(&mut self) {
        unsafe {
            self.generation = self.generation.wrapping_add(1);
            let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let front: Obj = msg_send![ws, frontmostApplication];
            if !front.is_null() {
                note_front_pid(msg_send![front, processIdentifier]);
            }
            let apps: Obj = msg_send![ws, runningApplications];
            self.listed = !apps.is_null();
            if !self.listed {
                self.complete = false;
                return;
            }
            let count: usize = msg_send![apps, count];
            for i in 0..count {
                let running: Obj = msg_send![apps,objectAtIndex:i];
                let pid: i32 = msg_send![running, processIdentifier];
                let policy: isize = msg_send![running, activationPolicy];
                if pid <= 0 || pid == std::process::id() as i32 || !matches!(policy, 0 | 1) {
                    continue;
                }
                if let Some(owner) = self.owners.get_mut(&pid) {
                    let same: bool = msg_send![&owner.running,isEqual:running];
                    if same {
                        owner.seen = self.generation;
                        if !owner.complete
                            && owner
                                .attempt
                                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                        {
                            owner.pending = true;
                        }
                        continue;
                    }
                }
                let Some(running) = Retained::retain(running) else {
                    self.listed = false;
                    continue;
                };
                self.owners.insert(
                    pid,
                    Owner {
                        running,
                        process: None,
                        seen: self.generation,
                        pending: true,
                        complete: false,
                        attempt: None,
                    },
                );
            }
            if self.listed {
                self.owners.retain(|_, o| o.seen == self.generation);
            }
            self.coverage();
        }
    }
    pub(crate) fn install_next(&mut self) -> Option<i32> {
        let (&pid, owner) = self.owners.iter_mut().find(|(_, o)| o.pending)?;
        owner.pending = false;
        owner.attempt = Some(Instant::now());
        let installing = owner.process.is_none();
        if owner.process.is_none() {
            owner.process = Process::new(pid);
        }
        let before = owner.complete;
        owner.complete = owner.process.as_mut().is_some_and(|p| p.sync(pid));
        let reconcile = (installing && owner.process.is_some()) || (!before && owner.complete);
        self.coverage();
        reconcile.then_some(pid)
    }
    fn coverage(&mut self) {
        self.complete = self.listed && self.owners.values().all(|o| o.complete && !o.pending);
    }
}

// Only the opt-in executable check creates this receiver. No extra branch,
// lock or clock is added to production AX delivery.
#[path = "observer_probe.rs"]
mod probe;
pub(crate) use probe::ObserverProbe;
