//! Opt-in, bounded, process-local latency evidence. No titles, keys, window
//! identities, coordinates, or per-event formatting. stdout stays available for
//! the diagnostic's verdict. WindowServer observations are not physical pixels.
use std::{
    cell::Cell,
    io::{self, Write},
    sync::{Mutex, OnceLock},
};

const CAP: usize = 8192;
#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    Press,
    Motion,
    Release,
    TabDrag,
    TabControl,
    Carbon,
    Priority,
    Picker,
    Workspace,
    Ax,
    WindowServer,
}
#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Delivered,
    Preview,
    FirstAx,
    NativeRequest,
    Eligible,
    Observed,
    Confirmed,
    NoChange,
    Rejected,
    Superseded,
    Dropped,
    AllConfirmed,
}
const STAGES: &[&str] = &[
    "delivered",
    "preview",
    "first_ax",
    "native_request",
    "eligible",
    "observed",
    "confirmed",
    "no_change",
    "rejected",
    "superseded",
    "dropped",
    "all_confirmed",
];
#[derive(Clone, Copy)]
pub(crate) enum Counter {
    Tick,
    Fallback,
    DisplayFrame,
    AxInventory,
    WsInventory,
    PresentationRead,
    AxWrite,
    MousePark,
    TabPark,
}
const COUNTERS: &[&str] = &[
    "tick",
    "fallback",
    "display_frame",
    "ax_inventory",
    "ws_inventory",
    "presentation_read",
    "ax_write",
    "mouse_park",
    "tab_park",
];
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Token(u64);
#[derive(Clone, Copy)]
struct Record {
    id: u64,
    source: Source,
    origin: u64,
    received: u64,
    at: [u64; STAGES.len()],
    frames: TargetSet,
    hand: Option<u32>,
}
#[derive(Default, Clone, Copy)]
struct TargetSet {
    ids: [u32; 32],
    count: usize,
    confirmed: u32,
    overflow: bool,
}
impl TargetSet {
    fn plan(&mut self, id: u32) -> bool {
        if self.ids[..self.count].contains(&id) {
            return false;
        }
        if self.count == self.ids.len() {
            self.overflow = true;
            return true;
        }
        self.ids[self.count] = id;
        self.count += 1;
        true
    }
    fn observe(&mut self, id: u32) -> bool {
        if let Some(i) = self.ids[..self.count].iter().position(|&n| n == id) {
            self.confirmed |= 1 << i;
        }
        self.count > 0 && !self.overflow && self.confirmed.count_ones() as usize == self.count
    }
}
struct Log {
    next: u64,
    lost: u64,
    stale_marks: u64,
    invalid_clock: u64,
    slots: Box<[Option<Record>]>,
    count: [u64; COUNTERS.len()],
}
impl Log {
    fn new() -> Self {
        Self {
            next: 0,
            lost: 0,
            stale_marks: 0,
            invalid_clock: 0,
            slots: vec![None; CAP].into_boxed_slice(),
            count: [0; COUNTERS.len()],
        }
    }
    fn push(&mut self, source: Source, origin: Option<f64>, received: u64) -> Token {
        self.next += 1;
        let id = self.next;
        let origin_ns = origin.and_then(|s| {
            let ns = (s * 1e9).round() as u64;
            (s.is_finite() && ns > 0 && ns <= received).then_some(ns)
        });
        if origin.is_some() && origin_ns.is_none() {
            self.invalid_clock += 1;
        }
        let slot = &mut self.slots[(id - 1) as usize % CAP];
        if slot.is_some() {
            self.lost += 1;
        }
        *slot = Some(Record {
            id,
            source,
            origin: origin_ns.unwrap_or(0),
            received,
            at: [0; STAGES.len()],
            frames: TargetSet::default(),
            hand: None,
        });
        Token(id)
    }
    fn mark(&mut self, id: Token, stage: Stage, now: u64) {
        if let Some(record) = &mut self.slots[(id.0 - 1) as usize % CAP]
            && record.id == id.0
        {
            let at = &mut record.at[stage as usize];
            if *at == 0 {
                *at = now;
            }
        } else {
            self.stale_marks += 1;
        }
    }
}
static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
thread_local! { static CURRENT: Cell<Token> = const {Cell::new(Token(0))}; }
unsafe extern "C" {
    fn clock_gettime_nsec_np(clock: libc::clockid_t) -> u64;
}
pub(crate) fn uptime_ns() -> u64 {
    unsafe { clock_gettime_nsec_np(libc::CLOCK_UPTIME_RAW) }
}
pub(crate) fn configure() {
    if std::env::var_os("AMSPACE_TRACE_TILING").is_some_and(|v| v == "1") {
        LOG.get_or_init(|| Mutex::new(Log::new()));
        extern "C" fn flush() {
            dump();
        }
        unsafe {
            libc::atexit(flush);
        }
    }
}
pub(crate) fn begin(source: Source, event_uptime_s: Option<f64>) -> Token {
    let Some(log) = LOG.get() else {
        return Token(0);
    };
    let now = uptime_ns();
    log.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(source, event_uptime_s, now)
}
impl Token {
    pub(crate) const EMPTY: Self = Self(0);
    pub(crate) fn current() -> Self {
        if LOG.get().is_some() {
            CURRENT.get()
        } else {
            Self(0)
        }
    }
    /// Never attach a shared unscoped write to just one of two distinct inputs.
    pub(crate) fn join(self, other: Self) -> Self {
        if self == Self::EMPTY {
            other
        } else if other == Self::EMPTY || self == other {
            self
        } else {
            Self(u64::MAX)
        }
    }
    pub(crate) fn present(self) -> bool {
        self.0 != 0 && self.0 != u64::MAX
    }
}
pub(crate) struct Scope(Option<Token>);
pub(crate) fn enter(token: Token) -> Scope {
    Scope(LOG.get().map(|_| CURRENT.replace(token)))
}
impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(old) = self.0 {
            CURRENT.set(old);
        }
    }
}
pub(crate) fn mark(stage: Stage) {
    mark_for(Token::current(), stage);
}
pub(crate) fn mark_for(token: Token, stage: Stage) {
    if token.present()
        && let Some(log) = LOG.get()
    {
        let now = uptime_ns();
        log.lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark(token, stage, now);
    }
}
enum TargetEvent {
    Hand,
    Plan,
    Observed,
    Confirmed,
}
fn target_event(id: u32, event: TargetEvent) {
    let token = Token::current();
    if !token.present() {
        return;
    }
    let Some(log) = LOG.get() else {
        return;
    };
    let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(row) = &mut log.slots[(token.0 - 1) as usize % CAP]
        && row.id == token.0
    {
        match event {
            TargetEvent::Hand => row.hand = Some(id),
            TargetEvent::Observed => {
                if row.hand != Some(id) && row.at[Stage::Observed as usize] == 0 {
                    row.at[Stage::Observed as usize] = uptime_ns();
                }
            }
            TargetEvent::Confirmed => {
                let now = uptime_ns();
                if row.at[Stage::Confirmed as usize] == 0 {
                    row.at[Stage::Confirmed as usize] = now;
                }
                if row.frames.observe(id) && row.at[Stage::AllConfirmed as usize] == 0 {
                    row.at[Stage::AllConfirmed as usize] = now;
                }
            }
            TargetEvent::Plan => {
                if row.frames.plan(id) {
                    row.at[Stage::AllConfirmed as usize] = 0;
                }
            }
        }
    } else {
        log.stale_marks += 1;
    }
}
pub(crate) fn planned(id: u32) {
    target_event(id, TargetEvent::Plan);
}
pub(crate) fn confirmed(id: u32) {
    target_event(id, TargetEvent::Confirmed);
}
pub(crate) fn hand(id: u32) {
    target_event(id, TargetEvent::Hand);
}
pub(crate) fn observed(id: u32) {
    target_event(id, TargetEvent::Observed);
}
pub(crate) fn count(which: Counter) {
    if let Some(log) = LOG.get() {
        log.lock().unwrap_or_else(|e| e.into_inner()).count[which as usize] += 1;
    }
}
/// Flush once diagnostics/producers have finished. Missing stages are absent,
/// not zero-duration successes. Report overwritten slots and any stale marks.
pub(crate) fn dump() {
    let Some(log) = LOG.get() else {
        return;
    };
    let (mut records, counts, lost, stale, invalid) = {
        let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
        let rows: Vec<_> = log.slots.iter_mut().filter_map(Option::take).collect();
        (
            rows,
            std::mem::take(&mut log.count),
            std::mem::take(&mut log.lost),
            std::mem::take(&mut log.stale_marks),
            std::mem::take(&mut log.invalid_clock),
        )
    };
    records.sort_unstable_by_key(|r| r.id);
    let mut out = io::BufWriter::new(io::stderr().lock());
    for row in records {
        let _ = write!(
            out,
            "AMSPACE_TRACE {{\"id\":{},\"source\":\"{:?}\",\"received_ns\":{}",
            row.id, row.source, row.received
        );
        if row.origin != 0 {
            let _ = write!(out, ",\"origin_ns\":{}", row.origin);
        }
        for (name, at) in STAGES.iter().zip(row.at) {
            if at != 0 {
                let _ = write!(out, ",\"{name}_ns\":{at}");
            }
        }
        let _ = writeln!(out, "}}");
    }
    let _ = write!(
        out,
        "AMSPACE_COUNTS {{\"overwritten\":{lost},\"stale_marks\":{stale},\"invalid_clocks\":{invalid}"
    );
    for (name, value) in COUNTERS.iter().zip(counts) {
        let _ = write!(out, ",\"{name}\":{value}");
    }
    let _ = writeln!(out, "}}");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_confirmation_never_attaches_to_new_input_in_reused_slot() {
        let mut log = Log::new();
        let old = log.push(Source::Carbon, Some(1.), 2_000_000_000);
        for _ in 0..CAP - 1 {
            log.push(Source::Motion, None, 2_100_000_000);
        }
        let new = log.push(Source::Release, Some(20.), 3_000_000_000);
        log.mark(old, Stage::Confirmed, 3_100_000_000);
        log.mark(new, Stage::FirstAx, 3_150_000_000);
        log.mark(new, Stage::FirstAx, 3_160_000_000);
        let row = log.slots[0].unwrap();
        assert_eq!((log.lost, log.stale_marks, log.invalid_clock), (1, 1, 1));
        assert_eq!(
            (
                row.origin,
                row.at[Stage::Confirmed as usize],
                row.at[Stage::FirstAx as usize]
            ),
            (0, 0, 3_150_000_000)
        );
        let mut targets = TargetSet::default();
        assert!(targets.plan(50));
        assert!(targets.plan(12));
        assert!(!targets.observe(50));
        assert!(!targets.observe(50));
        assert!(targets.observe(12));
    }
}
