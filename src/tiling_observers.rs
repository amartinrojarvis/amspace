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
    focus_pending: bool,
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
        unsafe {
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        }
        Some(Self {
            handle,
            app,
            create,
            focus_pending: true,
            windows: HashMap::new(),
        })
    }
    fn sync(&mut self, pid: i32) -> Sync {
        if self.focus_pending {
            self.focus_pending = add(
                self.handle.0,
                self.app.0,
                ns_string!("AXFocusedWindowChanged"),
                context(pid, 0),
            ) == TRANSPORT;
        }
        let Some(list) = attr(self.app.0, "AXWindows") else {
            return Sync::RETRY;
        };
        if unsafe { CFGetTypeID(list.0) != CFArrayGetTypeID() } {
            return Sync::INCOMPLETE;
        }
        let mut complete = self.create;
        let mut authoritative = true;
        let mut transport = false;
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
                transport = true;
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
        Sync {
            covered: complete && authoritative,
            retry: transport || self.focus_pending,
        }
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
struct Sync {
    covered: bool,
    retry: bool,
}
impl Sync {
    const INCOMPLETE: Self = Self {
        covered: false,
        retry: false,
    };
    const RETRY: Self = Self {
        covered: false,
        retry: true,
    };
}

const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

#[derive(Default)]
struct Recovery {
    used: usize,
    at: Option<Instant>,
}
impl Recovery {
    fn finish(&mut self, now: Instant, retry: bool) {
        if !retry {
            *self = Self::default();
        } else if let Some(delay) = RETRY_DELAYS.get(self.used) {
            self.used += 1;
            self.at = Some(now + *delay);
        } else {
            self.at = None;
        }
    }

    fn promote(&mut self, now: Instant) -> bool {
        if self.at.is_some_and(|at| at <= now) {
            self.at = None;
            return true;
        }
        false
    }
}

struct Owner {
    running: Retained<AnyObject>,
    process: Option<Process>,
    seen: u64,
    pending: bool,
    complete: bool,
    attempt: Option<Instant>,
    recovery: Recovery,
}
#[derive(Default)]
pub(crate) struct TilingObservers {
    owners: HashMap<i32, Owner>,
    generation: u64,
    listed: bool,
    complete: bool,
    retry_at: Option<Instant>,
}
impl TilingObservers {
    pub(crate) fn clear(&mut self) {
        self.owners.clear();
        self.listed = false;
        self.complete = false;
        self.retry_at = None;
    }
    pub(crate) fn covered(&self) -> bool {
        self.complete
    }
    pub(crate) fn has_pending(&self) -> bool {
        self.owners.values().any(|p| p.pending)
    }
    pub(crate) fn retry_at(&self) -> Option<Instant> {
        self.retry_at
    }
    pub(crate) fn promote_retries(&mut self, now: Instant) {
        for owner in self.owners.values_mut() {
            owner.pending |= owner.recovery.promote(now);
        }
        self.update_retry_at();
    }
    pub(crate) fn window_change(&mut self, pid: i32) {
        if let Some(owner) = self.owners.get_mut(&pid) {
            if owner.pending || owner.recovery.at.is_some() {
                return;
            }
            owner.pending = true;
            if owner.process.is_some() {
                owner.recovery = Recovery::default();
            }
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
                            && !owner.pending
                            && owner.recovery.at.is_none()
                            && owner
                                .attempt
                                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
                        {
                            owner.pending = true;
                            owner.recovery = Recovery::default();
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
                        recovery: Recovery::default(),
                    },
                );
            }
            if self.listed {
                self.owners.retain(|_, o| o.seen == self.generation);
            }
            self.coverage();
            self.update_retry_at();
        }
    }
    pub(crate) fn install_next(&mut self) -> Option<i32> {
        self.install_next_using(Process::new)
    }

    fn install_next_using(&mut self, install: impl FnOnce(i32) -> Option<Process>) -> Option<i32> {
        let (&pid, owner) = self.owners.iter_mut().find(|(_, o)| o.pending)?;
        if unsafe { msg_send![&owner.running, isTerminated] } {
            self.owners.remove(&pid);
            self.coverage();
            self.update_retry_at();
            return None;
        }
        owner.pending = false;
        owner.recovery.at = None;
        owner.attempt = Some(Instant::now());
        let installing = owner.process.is_none();
        if owner.process.is_none() {
            owner.process = install(pid);
        }
        let before = owner.complete;
        let result = owner.process.as_mut().map_or(Sync::RETRY, |p| p.sync(pid));
        owner.complete = result.covered;
        owner.recovery.finish(Instant::now(), result.retry);
        let reconcile = (installing && owner.process.is_some()) || (!before && owner.complete);
        self.coverage();
        self.update_retry_at();
        reconcile.then_some(pid)
    }
    fn update_retry_at(&mut self) {
        self.retry_at = self.owners.values().filter_map(|o| o.recovery.at).min();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_observer_failure_retries_then_disarms_on_recovery() {
        let start = Instant::now();
        let mut retry = Recovery::default();
        retry.finish(start, true);
        assert!(!retry.promote(start));
        assert!(retry.promote(start + Duration::from_secs(1)));
        assert!(!retry.promote(start + Duration::from_secs(1)));
        retry.finish(start + Duration::from_secs(1), false);
        assert!(retry.at.is_none());
        retry.finish(start + Duration::from_secs(3), true);
        assert_eq!(retry.at, Some(start + Duration::from_secs(4)));
    }

    #[test]
    fn a_persistently_failed_or_unsupported_observer_does_not_poll() {
        let start = Instant::now();
        let mut retry = Recovery::default();
        retry.finish(start, true);
        assert!(retry.promote(start + Duration::from_secs(1)));
        retry.finish(start + Duration::from_secs(1), true);
        assert!(!retry.promote(start + Duration::from_secs(2)));
        assert!(retry.promote(start + Duration::from_secs(3)));
        retry.finish(start + Duration::from_secs(3), true);
        assert!(retry.at.is_none());
        retry.finish(start, false);
        assert!(retry.at.is_none());
    }
}
