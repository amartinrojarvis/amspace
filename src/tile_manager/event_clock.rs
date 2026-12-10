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

#[derive(Default)]
pub(super) struct Work {
    pub(super) reduced: bool,
    pub(super) owners: HashSet<i32>,
    pub(super) reflow: HashSet<Workspace>,
    pub(super) inventory: bool,
    pub(super) authority_missing: bool,
    pub(super) full: bool,
    pub(super) grace_at: Option<Instant>,
    epoch: u64,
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
            return Some(Duration::from_millis(65));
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
