//! Independent border/tiler interest on one native subscription. A callback only
//! records a hint; a missing owner/window is never a destructive operation.
use super::*;
use crate::interaction_trace::{self as trace, Source, Token};
use std::sync::atomic::AtomicU64;

pub(super) const TILE: u32 = 1 << 5;
const EVENTS: [u32; 9] = [804, 806, 807, 808, 815, 816, 723, 1325, 1326];
const ALL: u32 = (1 << EVENTS.len()) - 1;
const LIFECYCLE_GEOMETRY: u32 = ALL & !(1 << 3 | 1 << 6); // Ordering alone only affects clipping.
static REGISTERED: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicU64 = AtomicU64::new(0);

// Only the main thread installs subscriptions. A refusal retains individual
// successes; a later subscription change retries only missing notifications.
fn register(api: &Api, wanted: u32) {
    let mut mask = REGISTERED.load(Ordering::Acquire);
    if mask & wanted == wanted {
        return;
    }
    for (bit, event) in EVENTS.into_iter().enumerate() {
        let flag = 1 << bit;
        if wanted & flag != 0
            && mask & flag == 0
            && unsafe { (api.register)(notification, event, ptr::null_mut()) } == 0
        {
            mask |= flag;
        }
    }
    REGISTERED.store(mask, Ordering::Release);
}
struct WatchSet {
    border: Vec<u32>,
    tiling: Vec<u32>,
    snapshot: bool,
    confirmed: Option<Vec<u32>>,
}
static WATCH: Mutex<WatchSet> = Mutex::new(WatchSet {
    border: Vec::new(),
    tiling: Vec::new(),
    snapshot: false,
    confirmed: Some(Vec::new()),
});
impl WatchSet {
    fn sync(&mut self, api: &Api) {
        let mut all = Vec::with_capacity(self.border.len() + self.tiling.len());
        all.extend_from_slice(&self.border);
        all.extend_from_slice(&self.tiling);
        all.sort_unstable();
        all.dedup();
        update_subscription(&mut self.confirmed, all, |ids| unsafe {
            (api.watch)((api.connection)(), ids.as_ptr(), ids.len() as i32) == 0
        });
    }
}
pub(super) fn watch_border(ids: Vec<u32>) {
    let Some(api) = api() else {
        return;
    };
    if !ids.is_empty() || ENABLED.load(Ordering::Acquire) {
        register(api, ALL);
    }
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if watch.border != ids || watch.confirmed.is_none() {
        watch.border = ids;
        watch.sync(api);
    }
}
pub(super) fn border_covered() -> bool {
    REGISTERED.load(Ordering::Acquire) == ALL && WATCH.lock().is_ok_and(|w| w.confirmed.is_some())
}
pub(crate) fn tiling_covered() -> bool {
    ACTIVE.load(Ordering::Acquire)
        && REGISTERED.load(Ordering::Acquire) & LIFECYCLE_GEOMETRY == LIFECYCLE_GEOMETRY
        && WATCH
            .lock()
            .is_ok_and(|w| w.snapshot && w.confirmed.is_some())
}
pub(crate) fn set_tiling_interest(enabled: bool) -> bool {
    if ACTIVE.swap(enabled, Ordering::AcqRel) != enabled {
        EPOCH.fetch_add(1, Ordering::AcqRel);
        *PENDING_TILES.lock().unwrap_or_else(|e| e.into_inner()) = TileEvents::new();
        if let Some(api) = api() {
            if enabled {
                register(api, LIFECYCLE_GEOMETRY);
            }
            let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
            watch.snapshot = false;
            if !watch.tiling.is_empty() || watch.confirmed.is_none() {
                watch.tiling.clear();
                watch.sync(api);
            }
        }
    }
    tiling_covered()
}
pub(super) fn missing_inventory() {
    if ACTIVE.load(Ordering::Acquire) {
        WATCH.lock().unwrap_or_else(|e| e.into_inner()).snapshot = false;
    }
}
/// Piggybacks on the compositor list already obtained for reconciliation. A
/// failed snapshot does not unsubscribe a still-live window or prove coverage.
pub(super) fn observe_ids(windows: &[(i32, u32, NSRect)]) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let Some(api) = api() else {
        return;
    };
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if !watch.snapshot
        || REGISTERED.load(Ordering::Acquire) & LIFECYCLE_GEOMETRY != LIFECYCLE_GEOMETRY
    {
        register(api, LIFECYCLE_GEOMETRY);
    }
    watch.snapshot = true;
    if watch.confirmed.is_some()
        && watch.tiling.len() == windows.len()
        && windows
            .iter()
            .all(|(_, id, _)| watch.tiling.binary_search(id).is_ok())
    {
        return;
    }
    watch.tiling.clear();
    watch.tiling.extend(windows.iter().map(|(_, id, _)| *id));
    watch.tiling.sort_unstable();
    watch.tiling.dedup();
    watch.sync(api);
}

const CAPACITY: usize = 32;
#[derive(Clone, Copy, Default)]
struct Hint {
    pid: Option<i32>,
    id: Option<u32>,
    lifecycle: bool,
    title: bool,
}
pub(crate) struct TileEvents {
    pub(super) trace: Token,
    data: [Hint; CAPACITY],
    len: usize,
    overflow: bool,
}
impl TileEvents {
    const fn new() -> Self {
        Self {
            trace: Token::EMPTY,
            data: [Hint {
                pid: None,
                id: None,
                lifecycle: false,
                title: false,
            }; CAPACITY],
            len: 0,
            overflow: false,
        }
    }
    pub(crate) fn overflowed(&self) -> bool {
        self.overflow
    }
    pub(crate) fn changes(&self) -> impl Iterator<Item = (Option<i32>, Option<u32>, bool)> + '_ {
        self.data[..self.len]
            .iter()
            .filter(|h| !h.title)
            .map(|h| (h.pid, h.id, h.lifecycle))
    }
    pub(crate) fn titles(&self) -> impl Iterator<Item = (i32, u32)> + '_ {
        self.data[..self.len]
            .iter()
            .filter(|h| h.title)
            .filter_map(|h| Some((h.pid?, h.id?)))
    }
    fn push(&mut self, hint: Hint) {
        if self.overflow {
            return;
        }
        if let Some(old) = self.data[..self.len]
            .iter_mut()
            .find(|h| h.pid == hint.pid && h.id == hint.id && h.title == hint.title)
        {
            old.lifecycle |= hint.lifecycle;
        } else if self.len < CAPACITY {
            self.data[self.len] = hint;
            self.len += 1;
        } else {
            self.len = 0;
            self.overflow = true;
        }
    }
    fn merge(&mut self, old: &Self) {
        self.trace = self.trace.join(old.trace);
        if old.overflow {
            self.len = 0;
            self.overflow = true;
        } else {
            for &hint in &old.data[..old.len] {
                self.push(hint);
            }
        }
    }
}
static PENDING_TILES: Mutex<TileEvents> = Mutex::new(TileEvents::new());
pub(super) fn take() -> (u64, TileEvents) {
    let mut pending = PENDING_TILES.lock().unwrap_or_else(|e| e.into_inner());
    (
        EPOCH.load(Ordering::Acquire),
        std::mem::replace(&mut *pending, TileEvents::new()),
    )
}
pub(super) fn restore(epoch: u64, batch: &TileEvents) {
    let mut pending = PENDING_TILES.lock().unwrap_or_else(|e| e.into_inner());
    if ACTIVE.load(Ordering::Acquire) && epoch == EPOCH.load(Ordering::Acquire) {
        pending.merge(batch);
    }
}
fn queue(pid: Option<i32>, id: Option<u32>, lifecycle: bool, title: bool, source: Source) {
    if !ACTIVE.load(Ordering::Acquire) || pid == Some(std::process::id() as i32) {
        return;
    }
    {
        let mut pending = PENDING_TILES.lock().unwrap_or_else(|e| e.into_inner());
        if pending.len == 0 && !pending.overflow {
            pending.trace = trace::begin(source, None);
        }
        pending.push(Hint {
            pid,
            id,
            lifecycle,
            title,
        });
    }
    enqueue(TILE);
}
pub(crate) fn queue_tiling_activation(pid: Option<i32>) {
    // Identify newly visible rows on the first scan. Activation alone is
    // not evidence of a late AXWindowCreated. An unknown owner still needs
    // the conservative lifecycle path, as does a merged creation notice.
    queue(pid, None, pid.is_none(), false, Source::Workspace);
}
pub(crate) fn queue_tiling_lifecycle(pid: Option<i32>) {
    queue(pid, None, true, false, Source::Workspace);
}
pub(crate) fn queue_tiling_ax(pid: i32, id: Option<u32>, lifecycle: bool) {
    queue(Some(pid), id, lifecycle, false, Source::Ax);
}
pub(crate) fn queue_tiling_title(pid: i32, id: u32) {
    queue(Some(pid), Some(id), false, true, Source::Ax);
}
pub(super) static EMPTY: TileEvents = TileEvents::new();
pub(super) fn compositor(event: u32, id: Option<u32>, border: u32) {
    if !ACTIVE.load(Ordering::Acquire) || border != 0 && id == Some(border) {
        return;
    }
    match event {
        // No documented per-window identity in these global message payloads.
        1325 | 1326 => queue(None, None, true, false, Source::WindowServer),
        804 | 806 | 807 | 815 | 816 => {
            // Do not block synchronous registration by trying to reacquire WATCH
            // from a native callback. An ambiguous hint grants no authority.
            if let Some(id) = id
                && WATCH
                    .try_lock()
                    .is_ok_and(|w| w.tiling.binary_search(&id).is_err())
            {
                return;
            }
            queue(
                None,
                id,
                !matches!(event, 806 | 807),
                false,
                Source::WindowServer,
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifecycle_survives_reentrant_geometry_and_reused_window_id() {
        let mut interrupted = TileEvents::new();
        interrupted.push(Hint {
            pid: Some(15),
            id: Some(42),
            lifecycle: true,
            title: false,
        });
        let mut later = TileEvents::new();
        for pid in [15, 16] {
            for _ in 0..40 {
                later.push(Hint {
                    pid: Some(pid),
                    id: Some(42),
                    lifecycle: false,
                    title: false,
                });
            }
        }
        later.merge(&interrupted);
        assert_eq!(
            later.changes().collect::<Vec<_>>(),
            [(Some(15), Some(42), true), (Some(16), Some(42), false)]
        );
    }
    #[test]
    fn overflowing_a_burst_preserves_only_the_need_for_an_inventory() {
        let mut all = TileEvents::new();
        for id in 0..=CAPACITY as u32 {
            all.push(Hint {
                pid: None,
                id: Some(id),
                lifecycle: false,
                title: false,
            });
        }
        let mut next = TileEvents::new();
        next.merge(&all);
        assert!(next.overflowed());
        assert_eq!(next.changes().count(), 0);
    }
}
