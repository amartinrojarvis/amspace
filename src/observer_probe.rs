//! Receiver used only by --check-tiling-observers; the registration path is the production one.
use super::*;
use std::cell::RefCell;
thread_local! { static NOTICES:RefCell<Vec<(i32,u32,String)>>=const{RefCell::new(Vec::new())}; }
extern "C" fn observed(_: Cf, _: Cf, name: Cf, ctx: *mut c_void) {
    if name.is_null() {
        return;
    }
    let key = ctx as usize as u64;
    let pid = (key >> 32) as i32;
    let id = key as u32;
    let name = unsafe { &*name.cast::<NSString>() }.to_string();
    NOTICES.with_borrow_mut(|log| log.push((pid, id, name)));
}
pub(crate) struct ObserverProbe {
    pid: i32,
    _observer: Process,
}
impl ObserverProbe {
    pub(crate) fn new(pid: i32) -> Option<Self> {
        NOTICES.with_borrow_mut(Vec::clear);
        let running: Option<Retained<AnyObject>> = unsafe {
            msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier:pid]
        };
        let mut observers = TilingObservers::default();
        observers.owners.insert(
            pid,
            Owner {
                running: running?,
                process: None,
                seen: 0,
                pending: true,
                complete: false,
                attempt: None,
                recovery: Recovery::default(),
            },
        );
        assert_eq!(observers.install_next_using(|_| None), None);
        assert!(!observers.has_pending());
        let deadline = observers.retry_at()?;
        observers.promote_retries(deadline - Duration::from_millis(1));
        assert!(!observers.has_pending());
        observers.promote_retries(deadline);
        if observers.install_next_using(|id| Process::using(id, observed)) != Some(pid) {
            return None;
        }
        assert!(
            observers.retry_at().is_none(),
            "el fixture dejó armada una recuperación AX"
        );
        let observer = observers.owners.remove(&pid)?.process?;
        println!(
            "PASS: alta AX recuperada tras una instalación fallida, sin otro evento ni plazo residual."
        );
        Some(Self {
            pid,
            _observer: observer,
        })
    }
    pub(crate) fn received(&self, id: u32, signal: &str) -> bool {
        NOTICES.with_borrow(|log| {
            log.iter().any(|(pid, window, actual)| {
                *pid == self.pid
                    && *window == id
                    && (actual == signal || (signal == "AXResized" && actual == "AXWindowResized"))
            })
        })
    }
}
