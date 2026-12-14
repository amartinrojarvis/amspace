//! Demand and authority are separate: a hint schedules discovery, never a write.
use super::*;
const FALLBACK: Duration = Duration::from_millis(500);
const FRAME: Duration = Duration::from_nanos(16_666_667);
const FIRST_SAMPLE: Duration = Duration::from_millis(80);
/// Owner budget for an identified window; a vague hint only waits out the
/// coverage recheck.
const IDENTIFIED_BUDGET: Duration = Duration::from_secs(8);
/// Separate cap for notices with no live row behind them (id-less lifecycle
/// or an id the last snapshot never listed).
const VAGUE_SLOTS: usize = 32;

struct Admission {
    at: Instant,
    expires: Instant,
    remaining: u8,
}

// Retained only while the original Quartz row is still present. A hung
// process gets one geometry timeout per pass, not one per open document.
struct BusyOwner {
    id: u32,
    epoch: u64,
    attempts: u8,
    recovered: bool,
    full_after: Option<Instant>,
    at: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Work {
    pub(super) reduced: bool,
    pub(super) press_owner: Option<i32>,
    pub(super) owners: HashSet<i32>,
    pub(super) reflow: HashSet<Workspace>,
    pub(super) inventory: bool,
    pub(super) authority_missing: bool,
    pub(super) full: bool,
    pub(super) grace_at: Option<Instant>,
    epoch: u64,
    busy: HashMap<i32, BusyOwner>,
    pub(super) timeouts: u64,
    pub(super) skipped: u64,
    rows: HashMap<u32, (i32, NSRect, u64)>,
    admissions: HashMap<(i32, Option<u32>), Admission>,
    hints: HashMap<(i32, Option<u32>), Admission>,
}
impl Work {
    pub(super) fn changes(&mut self, rows: &[(i32, u32, NSRect)], now: Instant) {
        self.epoch = self.epoch.wrapping_add(1);
        let generation = self.epoch;
        for &(pid, id, frame) in rows {
            match self.rows.insert(id, (pid, frame, generation)) {
                Some((old, bounds, _)) if old == pid && near(bounds, frame) => {}
                Some((old, _, _)) => {
                    self.owners.insert(old);
                    self.owners.insert(pid);
                    if old != pid {
                        self.admitted(old, id);
                        self.admit_later(pid, Some(id), now);
                    }
                }
                None => {
                    self.owners.insert(pid);
                    self.admit_later(pid, Some(id), now);
                }
            }
        }
        let admissions = &mut self.admissions;
        self.rows.retain(|&id, (old, _, seen)| {
            if *seen == generation {
                true
            } else {
                self.owners.insert(*old);
                admissions.remove(&(*old, Some(id)));
                false
            }
        });
        self.busy.retain(|pid, owner| {
            // A partial scan still visits siblings on the same desktop.
            // Respect the exhausted owner's cooldown on unrelated changes.
            // Its own events and explicit full inventories can probe sooner.
            if !self.full
                && !self.owners.is_empty()
                && !self.owners.contains(pid)
                && owner.full_after.is_some_and(|at| now < at)
            {
                owner.epoch = generation;
            }
            !owner.recovered && self.rows.get(&owner.id).is_some_and(|row| row.0 == *pid)
        });
    }

    pub(super) fn deferred(&self, pid: i32) -> bool {
        self.busy
            .get(&pid)
            .is_some_and(|b| b.epoch == self.epoch || b.at.is_some())
    }

    pub(super) fn scan_focus(&self, pid: i32) -> Result<Option<u32>, ()> {
        if self.deferred(pid) {
            return Err(());
        }
        ax::scan_focus(pid)
    }

    pub(super) fn read_frame<T>(
        &mut self,
        pid: i32,
        id: u32,
        read: impl FnOnce(ax::ReadBudget) -> Result<Option<T>, ()>,
    ) -> Option<T> {
        if self.deferred(pid) {
            self.skipped = self.skipped.saturating_add(1);
            return None;
        }
        let budget = self.busy.get(&pid).map_or(ax::ReadBudget::Quick, |owner| {
            // Exhaustion must not turn every unrelated event into an 80 ms
            // stall. Allow a longer probe only on a later real event.
            if owner.full_after.is_some_and(|at| Instant::now() < at) {
                ax::ReadBudget::Quick
            } else {
                ax::ReadBudget::for_attempt(owner.attempts.into())
            }
        });
        // The global mouse monitor cannot replay a missed press. Only the
        // pressed app gets the retry budget during this read-only inventory.
        // Keep the normal cooldown of any previously unresponsive owner.
        let budget = if self.press_owner == Some(pid) && !self.busy.contains_key(&pid) {
            ax::ReadBudget::Retry
        } else {
            budget
        };
        let Ok(frame) = read(budget) else {
            self.timeouts = self.timeouts.saturating_add(1);
            let owner = self.busy.entry(pid).or_insert(BusyOwner {
                id,
                epoch: self.epoch,
                attempts: 0,
                recovered: false,
                full_after: None,
                at: None,
            });
            owner.id = id;
            owner.recovered = false;
            owner.epoch = self.epoch;
            // Do not renew a spent budget on the retry itself. Subsequent
            // real events can still recover without reactivating a timer.
            if let Some(delay) = [250, 1000].get(owner.attempts as usize) {
                owner.attempts += 1;
                owner.at = Some(Instant::now() + Duration::from_millis(*delay));
            } else if budget == ax::ReadBudget::Normal {
                owner.full_after = Some(Instant::now() + Duration::from_secs(2));
            }
            return None;
        };
        // Commit recovery only on the next inventory. A different
        // sibling can still time out during this pass.
        if frame.is_some()
            && let Some(owner) = self.busy.get_mut(&pid)
            && owner.id == id
        {
            owner.recovered = true;
        }
        frame
    }

    pub(super) fn admit_later(&mut self, pid: i32, id: Option<u32>, now: Instant) {
        let key = (pid, id);
        let observed = id.is_some_and(|id| self.rows.get(&id).is_some_and(|row| row.0 == pid));
        let pending = if observed {
            // A real row gets its own finite budget even after an event flood.
            self.hints.remove(&key);
            &mut self.admissions
        } else if self.hints.len() < VAGUE_SLOTS {
            &mut self.hints
        } else {
            return;
        };
        pending.entry(key).or_insert_with(|| Admission {
            at: now + FIRST_SAMPLE,
            // Only an identified window warrants delayed owner-local AX
            // discovery. Never extend a full-desktop wake for a vague hint.
            expires: now
                + if observed {
                    IDENTIFIED_BUDGET
                } else {
                    FALLBACK
                },
            remaining: if observed { 6 } else { 2 },
        });
    }
    pub(super) fn admitted(&mut self, pid: i32, id: u32) {
        // An AX sibling can arrive before this one, even in the same scan.
        self.admissions.remove(&(pid, Some(id)));
        self.hints.remove(&(pid, Some(id)));
    }
    pub(super) fn due(&mut self, now: Instant) {
        for (&pid, owner) in &mut self.busy {
            if owner.at.is_some_and(|at| at <= now) {
                owner.at = None;
                self.owners.insert(pid);
                self.inventory = true;
            }
        }
        let mut keep = |&(pid, _): &(i32, Option<u32>), entry: &mut Admission| {
            if now >= entry.expires {
                return false;
            }
            if now >= entry.at {
                self.inventory = true;
                if pid > 0 {
                    self.owners.insert(pid);
                } else {
                    self.full = true;
                }
                entry.remaining -= 1;
                let delay = match entry.remaining {
                    1 if entry.expires <= now + FALLBACK => 180,
                    5 => 180,
                    4 => 400,
                    3 => 800,
                    2 => 1600,
                    _ => 2400,
                };
                entry.at = now + Duration::from_millis(delay);
            }
            entry.remaining != 0
        };
        self.admissions.retain(&mut keep);
        self.hints.retain(keep);
    }
    pub(super) fn reset_pending(&mut self) {
        self.owners.clear();
        self.busy.clear();
        self.reflow.clear();
        // Only interrupted admissions must look new on resume. Settled rows
        // remain valid diff baselines; cancelling a drag need not scan every app.
        for id in self.admissions.keys().filter_map(|&(_, id)| id) {
            self.rows.remove(&id);
        }
        self.admissions.clear();
        self.hints.clear();
        self.inventory = false;
        self.grace_at = None;
    }
}
impl Manager {
    pub(crate) fn gesture_captured(&self) -> bool {
        self.native_pointer_captured() || self.tab_drag.is_some()
    }
    pub(crate) fn native_pointer_captured(&self) -> bool {
        self.drag.is_some() || !self.gesture_candidates.is_empty()
    }
    pub(crate) fn captured_id(&self, pid: Option<i32>, id: u32) -> bool {
        self.drag
            .iter()
            .chain(&self.gesture_candidates)
            .any(|d| d.id == id && pid.is_none_or(|pid| d.pid == pid))
    }
    /// A fallback may only advance an existing native move. In particular,
    /// geometry written by live resize must never feed back into another write.
    pub(crate) fn can_recover_motion(&self) -> bool {
        self.pressed
            && self.mouse_release_pending.is_none()
            && self.tab_drag.is_none()
            && self.space_quiet_until.is_none()
            && self.drag.as_ref().map_or_else(
                || self.gesture_candidates.iter().any(|d| d.native_captured),
                |drag| drag.native_captured && !drag.resized,
            )
    }
    pub(crate) fn animating_magnetic_edge(&self) -> bool {
        self.mouse_release_pending.is_none()
            && !self.magnet_disabled
            && self
                .drag
                .as_ref()
                .is_some_and(|d| d.magnet.animating_edge())
    }

    pub(crate) fn mouse_motion(&mut self, defaults: Obj, point: NSPoint, period: Duration) {
        // A queued display/geometry sample describes motion before button-up.
        // Once the watchdog sees up, only a real boundary may advance the
        // gesture. Feeding the old sample in as "down" would cancel the drop.
        if !self.native_pointer_captured()
            || self.mouse_release_pending.is_some()
            || self.tab_drag.is_some()
            || crate::ui::geometry_barrier_pending()
            || crate::desktop_mode::active()
        {
            return;
        }
        self.live.clock(period);
        self.tick_pointer_sample(defaults, true, None, || 1, || Some(point));
    }
    pub(crate) fn capture_watchdog(&mut self, now: Instant) {
        let buttons: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        if self.tab_drag.is_some() {
            self.observe_tab_pointer(buttons & 1 != 0, now);
        } else {
            self.defer_native_release(None, buttons & 1 != 0, now);
        }
    }
    pub(crate) fn set_reduce_motion(&mut self, reduced: bool) {
        self.events.reduced = reduced;
        if reduced {
            self.animated = Some(false);
            if let Some(drag) = &mut self.drag {
                drag.magnet.stop_edge_animation();
            }
            self.magnet_glow.stop_elastic();
        }
    }
    pub(crate) fn missing_authority(&self) -> bool {
        self.events.authority_missing
    }
    pub(crate) fn next_wake(&self, now: Instant, motion_covered: bool) -> Option<Duration> {
        if self.presentation != crate::desktop_mode::Mode::Normal {
            return None;
        }
        if let Some(until) = self.space_quiet_until {
            return Some(until.saturating_duration_since(now));
        }
        if self.space_reentry.is_some() {
            // A missing Space can abort the tick before observe_reentry
            // consumes an attempt. Let the shared coverage fallback wake us.
            return (!self.events.authority_missing || self.events.inventory)
                .then_some(Duration::from_millis(65));
        }
        if self.gesture_captured() {
            // Missing up cancels, never confirms by timeout. The visual clock
            // handles continuous samples; this deadline only checks capture health.
            return Some(self.mouse_release_pending.map_or_else(
                || {
                    if motion_covered || self.tab_drag.is_some() {
                        Duration::from_millis(120)
                    } else {
                        FRAME
                    }
                },
                |t| (t + Duration::from_millis(350)).saturating_duration_since(now),
            ));
        }
        if let Some(drop) = self.pending_drop.as_ref().filter(|drop| drop.tab.is_some()) {
            return Some(
                Duration::from_millis(32).min(drop.expires.saturating_duration_since(now)),
            );
        }
        if self.events.authority_missing && !self.events.inventory {
            return None;
        }
        if !self.direct.is_empty() {
            return Some(Duration::ZERO);
        }
        if let Some(drop) = &self.pending_drop {
            return Some(FRAME.min(drop.expires.saturating_duration_since(now)));
        }
        if !self.transitions.is_empty() {
            return Some(if self.animated == Some(false) {
                Duration::ZERO
            } else {
                FRAME
            });
        }
        if self.dirty || self.events.inventory || self.events.full || !self.events.reflow.is_empty()
        {
            return Some(Duration::ZERO);
        }
        let times = self
            .verifications
            .values()
            .map(|v| v.due)
            .chain(self.events.grace_at)
            .chain(self.events.busy.values().filter_map(|b| b.at))
            .chain(
                self.events
                    .admissions
                    .values()
                    .chain(self.events.hints.values())
                    .map(|entry| entry.at.min(entry.expires)),
            )
            .chain(
                self.space_settle
                    .filter(|&t| t > now)
                    .map(|t| t.min(now + Duration::from_millis(100))),
            )
            .chain(
                self.desktop_resume_until
                    .filter(|&t| t > now)
                    .map(|t| t.min(now + Duration::from_millis(100))),
            );
        times.min().map(|at| at.saturating_duration_since(now))
    }
    pub(crate) fn fallback_scan(&mut self) {
        self.events.inventory = true;
        if self.events.authority_missing {
            self.last_area_update = None;
        }
    }
    pub(crate) fn native_change(
        &mut self,
        pid: Option<i32>,
        id: Option<u32>,
        lifecycle: bool,
    ) -> bool {
        if pid == Some(std::process::id() as i32) {
            return false;
        }
        let owner = pid.or_else(|| id.and_then(|i| self.windows.get(&i).map(|w| w.pid)));
        if let Some(id) = id
            && !lifecycle
        {
            if self.gesture_captured() {
                // A later receipt can resolve a delayed native drag at its
                // last pointer sample. Unrelated changes survive until up.
                if !self.captured_id(owner, id) && !self.live.touched_id(id) {
                    if let Some(pid) = owner {
                        self.events.owners.insert(pid);
                    }
                    self.events.inventory = true;
                }
                return false;
            }
            if let Some(w) = self.windows.get(&id)
                && owner == Some(w.pid)
            {
                if self.transitions.contains_key(&id) {
                    return false;
                }
                if let Some(v) = self.verifications.get(&id) {
                    return ws::bounds(id).is_some_and(|r| near(r, v.target));
                }
                if let Some(actual) = ws::bounds(id)
                    && (self.observed_frames.get(&id).is_some_and(|old| {
                        old.pid == w.pid && old.space == w.space && near(old.frame, actual)
                    }) || self
                        .constrained
                        .get(&id)
                        .is_some_and(|(_, yielded)| near(*yielded, actual)))
                {
                    return false;
                }
            }
        }
        self.events.inventory = true;
        if let Some(pid) = owner {
            self.events.owners.insert(pid);
        } else if lifecycle {
            // An overflow or ownerless lifecycle notice can change AX without
            // changing any WindowServer row. A diff alone cannot recover it.
            self.events.full = true;
        }
        if lifecycle && id.is_none_or(|id| !self.windows.contains_key(&id)) {
            self.events
                .admit_later(owner.unwrap_or_default(), id, Instant::now());
        }
        !self.gesture_captured()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_motion_does_not_poll_an_exhausted_process() {
        let now = Instant::now();
        let frame = rect(0., 0., 800., 500.);
        let mut rows = [(101, 1, frame), (202, 2, frame)];
        let mut w = Work::default();
        w.changes(&rows, now);
        for (pid, id, _) in rows {
            w.admitted(pid, id);
        }
        for attempt in 0..3 {
            w.owners.clear();
            assert_eq!(w.read_frame::<u32>(101, 1, |_| Err(())), None);
            if attempt < 2 {
                let deadline = w.busy[&101].at.unwrap();
                w.due(deadline);
                w.changes(&rows, deadline);
            }
        }
        let start = w.busy[&101].full_after.unwrap() - Duration::from_secs(2);
        for tick in 1..=120 {
            w.owners.clear();
            rows[1].2.origin.x += 8.;
            w.changes(&rows, start + Duration::from_millis(tick * 10));
            assert_eq!(
                w.read_frame::<u32>(101, 1, |_| panic!("unrelated AX probe")),
                None
            );
            assert_eq!(w.read_frame(202, 2, |_| Ok(Some(2))), Some(2));
        }
        assert_eq!((w.timeouts, w.skipped), (3, 120));
        w.owners.insert(101);
        w.changes(&rows, start + Duration::from_millis(1300));
        assert_eq!(w.read_frame(101, 1, |_| Ok(Some(1))), Some(1));
        w.changes(&rows, start + Duration::from_millis(1400));
        assert!(w.busy.is_empty());
    }

    #[test]
    fn three_simulated_days_of_owner_churn_reach_idle_without_retained_work() {
        let start = Instant::now();
        let mut m = Manager::default();
        for minute in 0..72 * 60 {
            let now = start + Duration::from_secs(minute * 60);
            let count = [5, 20, 50, 100][minute as usize % 4];
            let rows: Vec<_> = (1..=count)
                .map(|id| {
                    (
                        100 + minute as i32 * 100 + id as i32,
                        id,
                        rect(0., 0., 800., 500.),
                    )
                })
                .collect();
            let w = &mut m.events;
            w.due(now);
            w.changes(&rows, now);
            for &(pid, id, _) in &rows {
                if id % 3 != 0 {
                    w.admitted(pid, id);
                }
                if id % 5 == 0 {
                    w.read_frame::<u32>(pid, id, |_| Err(()));
                }
                w.admit_later(pid, None, now);
            }
            assert_eq!(w.rows.len(), count as usize);
            assert_eq!(w.busy.len(), count as usize / 5);
            assert_eq!(w.admissions.len(), count as usize / 3);
            assert!(w.hints.len() <= VAGUE_SLOTS);
            w.owners.clear();
            w.inventory = false;
            if minute % 13 == 0 {
                w.reset_pending();
            }
        }
        let end = start + Duration::from_secs(72 * 3600);
        m.events.due(end);
        m.events.changes(&[], end);
        m.events.owners.clear();
        m.events.inventory = false;
        assert!(m.events.rows.is_empty() && m.events.busy.is_empty());
        assert!(m.events.hints.is_empty() && m.events.admissions.is_empty());
        assert_eq!(m.next_wake(end, true), None);
    }

    #[test]
    fn press_budget_is_local_to_the_owner_and_does_not_override_backoff() {
        let mut w = Work {
            press_owner: Some(7),
            ..Work::default()
        };
        let sample = |budget| Ok(Some(budget));
        assert_eq!(w.read_frame(7, 1, sample), Some(ax::ReadBudget::Retry));
        assert_eq!(w.read_frame(8, 2, sample), Some(ax::ReadBudget::Quick));
        w.press_owner = None;
        assert_eq!(w.read_frame(7, 1, sample), Some(ax::ReadBudget::Quick));
        w.press_owner = Some(7);
        w.read_frame::<()>(7, 1, |_| Err(()));
        assert!(w.read_frame::<()>(7, 1, |_| panic!()).is_none());
    }
    #[test]
    fn stalled_owner_yields_to_healthy_windows_and_exhausts_its_own_budget() {
        let now = Instant::now();
        let frame = rect(0., 0., 800., 500.);
        let rows = [(101, 1, frame), (101, 2, frame), (202, 3, frame)];
        let mut m = Manager::default();
        let w = &mut m.events;
        w.changes(&rows, now);
        for (pid, id, _) in rows {
            w.admitted(pid, id);
        }
        for pass in 0..3 {
            w.inventory = false;
            w.owners.clear();
            // The one window that responds changes on every retry.
            let stalled = 1 + pass % 2;
            assert_eq!(
                w.read_frame(101, 3 - stalled, |budget| {
                    assert_eq!(budget, ax::ReadBudget::for_attempt(pass as usize));
                    Ok(Some(1))
                }),
                Some(1)
            );
            assert_eq!(
                w.read_frame::<u32>(101, stalled, |budget| {
                    assert_eq!(budget, ax::ReadBudget::for_attempt(pass as usize));
                    Err(())
                }),
                None
            );
            for _ in 0..1000 {
                assert_eq!(
                    w.read_frame::<u32>(101, 3 - stalled, |_| unreachable!()),
                    None
                );
            }
            assert_eq!(
                w.read_frame(202, 3, |budget| {
                    assert_eq!(budget, ax::ReadBudget::Quick);
                    Ok(Some(2))
                }),
                Some(2)
            );
            if pass < 2 {
                let deadline = w.busy[&101].at.unwrap();
                w.due(deadline - Duration::from_nanos(1));
                assert!(!w.inventory);
                w.due(deadline);
                assert!(w.inventory);
                assert_eq!(w.owners, HashSet::from([101]));
                w.changes(&rows, deadline);
            }
        }
        assert_eq!((w.timeouts, w.skipped), (3, 3000));
        assert_eq!(m.next_wake(now, true), None);
        m.events.changes(&rows, now);
        assert_eq!(
            m.events.read_frame(101, 1, |budget| {
                assert_eq!(budget, ax::ReadBudget::Quick);
                Ok(Some(7))
            }),
            Some(7)
        );
        m.events.changes(&rows, now);
        assert!(m.events.busy.is_empty());
    }

    #[test]
    fn expired_budget_only_probes_again_on_an_event_and_resets_with_the_window() {
        let frame = rect(0., 0., 800., 500.);
        let now = Instant::now();
        let mut work = Work::default();
        let rows = [(41, 5, frame), (41, 6, frame)];
        work.changes(&rows, now);
        for (_, id, _) in rows {
            work.admitted(41, id);
        }
        for expected in [
            ax::ReadBudget::Quick,
            ax::ReadBudget::Retry,
            ax::ReadBudget::Normal,
        ] {
            assert_eq!(
                work.read_frame::<u32>(41, 5, |budget| {
                    assert_eq!(budget, expected);
                    Err(())
                }),
                None
            );
            if let Some(at) = work.busy[&41].at {
                work.due(at);
            }
            work.changes(&rows, now);
        }
        work.inventory = false;
        work.owners.clear();
        work.due(now + Duration::from_secs(30));
        assert!(!work.inventory && work.owners.is_empty());
        work.busy.get_mut(&41).unwrap().full_after = Some(now);
        assert_eq!(
            work.read_frame::<u32>(41, 5, |budget| {
                assert_eq!(budget, ax::ReadBudget::Normal);
                Err(())
            }),
            None
        );
        assert!(work.busy[&41].at.is_none());
        work.changes(&rows[1..], now);
        assert!(work.busy.is_empty());
        assert_eq!(
            work.read_frame(41, 6, |budget| {
                assert_eq!(budget, ax::ReadBudget::Quick);
                Ok(Some(12))
            }),
            Some(12)
        );
    }

    #[test]
    fn repeated_process_churn_and_pause_do_not_retain_old_geometry_retries() {
        let now = Instant::now();
        let frame = rect(0., 0., 800., 500.);
        let mut w = Work::default();
        for pid in 1..=20_000 {
            w.changes(&[(pid, 1, frame)], now);
            assert!(w.busy.is_empty());
            assert_eq!(w.rows.len(), 1);
            assert_eq!(w.admissions.len(), 1);
            w.owners.clear();
            w.admitted(pid, 1);
            assert_eq!(w.read_frame::<u32>(pid, 1, |_| Err(())), None);
            if pid % 7 == 0 {
                w.reset_pending();
                assert!(w.busy.is_empty());
            }
        }
        w.changes(&[], now);
        w.owners.clear();
        w.due(now + Duration::from_secs(86_400));
        assert!(w.owners.is_empty() && w.rows.is_empty() && w.busy.is_empty());
        assert!(!w.inventory);
    }

    #[test]
    fn unavailable_desktop_during_reentry_yields_to_slow_recovery() {
        let start = Instant::now();
        let mut m = Manager::default();
        m.screens_changed();
        for round in 0..1000 {
            let now = start + Duration::from_millis(round * 500);
            // No display yielded a usable Space. The failed read returns
            // before observe_reentry can spend one of its bounded attempts.
            m.missed_desktop_inventory();
            assert_eq!(m.next_wake(now, true), None);
            assert!(m.space_reentry.is_some());
            m.fallback_scan();
            assert!(m.next_wake(now, true).is_some());
        }
        m.events.authority_missing = false;
        let sample = ReentrySample {
            areas: vec![],
            windows: vec![],
            absent: vec![],
        };
        assert!(!m.observe_reentry(Some(sample.clone()), start));
        assert!(m.observe_reentry(Some(sample), start + Duration::from_millis(65)));
        assert!(m.space_reentry.is_none());
        assert_eq!(m.next_wake(start, true), Some(Duration::ZERO));
    }

    #[test]
    fn known_activation_reconciles_once_but_new_rows_keep_their_retries() {
        let now = Instant::now();
        let mut m = Manager::default();
        let frame = rect(0., 0., 800., 500.);
        let rows = [(101, 9, frame), (101, 10, frame)];
        m.events.changes(&rows[..1], now);
        m.events.admitted(101, 9);
        m.events.owners.clear();
        for _ in 0..10_000 {
            assert!(m.native_change(Some(101), None, false));
            assert!(m.events.inventory && !m.events.full);
            assert_eq!(m.events.owners, HashSet::from([101]));
            m.events.changes(&rows[..1], now);
            m.events.owners.clear();
            m.events.inventory = false;
            assert_eq!(m.next_wake(now, true), None);
        }
        m.events.changes(&rows, now);
        assert_eq!(m.next_wake(now, true), Some(FIRST_SAMPLE));
    }

    #[test]
    fn settled_engine_has_no_deadline_and_stale_hints_do_not_change_membership() {
        let mut m = Manager::default();
        let now = Instant::now();
        assert_eq!(m.next_wake(now, true), None);
        assert!(m.native_change(Some(100), None, true));
        assert!(m.windows.is_empty());
        assert_eq!(m.next_wake(now, true), Some(Duration::ZERO));
        m.events.inventory = false;
        assert!(m.next_wake(now, true).is_some());
        m.events.due(now + Duration::from_secs(1));
        assert_eq!(m.next_wake(now + Duration::from_secs(1), true), None);
    }
    #[test]
    fn ownerless_lifecycle_rescans_unchanged_rows_and_retries_then_goes_idle() {
        let mut m = Manager::default();
        let now = Instant::now();
        let rows = [(101, 9, rect(0., 0., 800., 500.))];
        m.events.changes(&rows, now);
        m.events.admitted(101, 9);
        m.events.owners.clear();

        assert!(m.native_change(None, None, true));
        let at = m.events.hints[&(0, None)].at;
        m.events.changes(&rows, now);
        assert!(m.events.owners.is_empty());
        assert!(m.events.full);
        for tick in [at, at + Duration::from_millis(180)] {
            m.events.inventory = false;
            m.events.full = false;
            m.events.due(tick);
            assert!(m.events.full);
            assert_eq!(m.next_wake(tick, true), Some(Duration::ZERO));
        }
        m.events.inventory = false;
        m.events.full = false;
        assert_eq!(m.next_wake(at + Duration::from_millis(180), true), None);
    }

    #[test]
    fn unchanged_snapshot_stays_quiet_and_reused_id_invalidates_both_owners() {
        let mut work = Work::default();
        let now = Instant::now();
        let frame = rect(0., 0., 800., 500.);
        work.changes(&[(101, 9, frame)], now);
        work.owners.clear();
        work.changes(&[(101, 9, frame)], now);
        assert!(work.owners.is_empty());
        work.changes(&[(102, 9, frame)], now);
        assert_eq!(work.owners, HashSet::from([101, 102]));
        work.owners.clear();
        work.changes(&[], now);
        assert_eq!(work.owners, HashSet::from([102]));
    }

    #[test]
    fn a_ready_sibling_does_not_cancel_the_delayed_windows_retry() {
        let mut work = Work::default();
        let now = Instant::now();
        let frame = rect(0., 0., 800., 500.);
        // WindowServer already lists both windows; only the first is in AX yet.
        work.changes(&[(101, 9, frame), (101, 10, frame)], now);
        work.admitted(101, 9);
        work.owners.clear();

        work.due(now + Duration::from_millis(80));
        assert!(work.inventory);
        assert_eq!(work.owners, HashSet::from([101]));

        // Once AX identifies the second, a settled desktop stays quiet.
        work.admitted(101, 10);
        work.owners.clear();
        work.inventory = false;
        work.due(now + Duration::from_millis(260));
        assert!(!work.inventory);
    }

    #[test]
    fn late_ax_window_wakes_just_its_owner_after_one_second() {
        let mut work = Work::default();
        let now = Instant::now();
        work.changes(&[(101, 9, rect(0., 0., 800., 500.))], now);
        for ms in [80, 260, 660, 1460] {
            work.owners.clear();
            work.due(now + Duration::from_millis(ms));
            assert_eq!(work.owners, HashSet::from([101]));
            assert!(!work.full);
        }
        work.admitted(101, 9);
        assert!(work.admissions.is_empty());
    }

    #[test]
    fn late_window_after_forty_ready_siblings_still_wakes_its_own_process() {
        let mut manager = Manager::default();
        let now = Instant::now();
        let frame = rect(0., 0., 800., 500.);
        let mut rows: Vec<_> = (1..=40).map(|id| (101, id, frame)).collect();
        rows.push((202, 41, frame));
        manager.events.changes(&rows, now);
        for id in 1..=40 {
            manager.events.admitted(101, id);
        }
        manager.events.owners.clear();
        manager.events.due(now + FIRST_SAMPLE);
        assert_eq!(manager.events.owners, HashSet::from([202]));
        assert!(!manager.events.full);
        manager.events.admitted(202, 41);
        manager.events.inventory = false;
        manager.events.owners.clear();
        manager.events.changes(&rows, now + FIRST_SAMPLE);
        assert!(manager.events.owners.is_empty());
        assert_eq!(manager.next_wake(now + FIRST_SAMPLE, true), None);
    }

    #[test]
    fn pause_and_resume_reconsiders_the_same_unresolved_row_once() {
        let mut manager = Manager::default();
        let now = Instant::now();
        let frame = rect(0., 0., 400., 300.);
        let rows = [(101, 9, frame), (202, 10, frame)];
        manager.events.changes(&rows, now);
        manager.events.admitted(101, 9);
        manager.events.reset_pending();
        assert_eq!(manager.next_wake(now, true), None);
        manager.events.changes(&rows, now);
        assert_eq!(manager.events.owners, HashSet::from([202]));
        manager.events.owners.clear();
        manager.events.due(now + FIRST_SAMPLE);
        assert_eq!(manager.events.owners, HashSet::from([202]));
        manager.events.admitted(202, 10);
        manager.events.inventory = false;
        manager.events.changes(&rows, now + FIRST_SAMPLE);
        assert_eq!(manager.next_wake(now + FIRST_SAMPLE, true), None);
    }

    #[test]
    fn a_flood_of_unlisted_ids_neither_displaces_nor_shortens_a_real_admission() {
        let mut work = Work::default();
        let now = Instant::now();
        for id in 1..=1000 {
            work.admit_later(101, Some(id), now);
        }
        assert_eq!(work.hints.len(), VAGUE_SLOTS);
        let frame = rect(0., 0., 800., 500.);
        // Promote a prior hint and discover an entirely new owner while saturated.
        work.changes(&[(101, 2, frame), (202, 1001, frame)], now);
        work.changes(&[(202, 1001, frame)], now); // first owner disappears
        work.owners.clear();
        work.due(now + Duration::from_secs(1));
        assert!(work.hints.is_empty());
        assert_eq!(work.owners, HashSet::from([202]));
        assert!(!work.full);
        work.owners.clear();
        work.due(now + IDENTIFIED_BUDGET);
        assert!(work.owners.is_empty());
        assert!(work.admissions.is_empty());
    }
}
