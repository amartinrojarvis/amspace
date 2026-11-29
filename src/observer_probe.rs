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
        let mut observer = Process::using(pid, observed)?;
        observer.sync(pid);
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
