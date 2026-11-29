//! Demand and authority are separate: a hint schedules discovery, never a write.
use super::*;
const FALLBACK: Duration = Duration::from_millis(500);
const FRAME: Duration = Duration::from_nanos(16_666_667);
#[derive(Default)]
pub(super) struct Work {
    pub(super) reduced: bool,
    pub(super) owners: HashSet<i32>,
    pub(super) inventory: bool,
    pub(super) authority_missing: bool,
    pub(super) full: bool,
    pub(super) grace_at: Option<Instant>,
    epoch: u64,
    rows: HashMap<u32, (i32, NSRect, u64)>,
    admissions: HashMap<i32, (Instant, Instant, u8)>,
}
impl Work {
    pub(super) fn changes(&mut self, rows: &[(i32, u32, NSRect)]) {
        self.epoch = self.epoch.wrapping_add(1);
        let generation = self.epoch;
        for &(pid, id, frame) in rows {
            match self.rows.insert(id, (pid, frame, generation)) {
                Some((old, bounds, _)) if old == pid && near(bounds, frame) => {}
                Some((old, _, _)) => {
                    self.owners.insert(old);
                    self.owners.insert(pid);
                }
                None => {
                    self.owners.insert(pid);
                    self.admit_later(pid, Instant::now());
                }
            }
        }
        self.rows.retain(|_, (old, _, seen)| {
            if *seen == generation {
                true
            } else {
                self.owners.insert(*old);
                false
            }
        });
    }
    pub(super) fn admit_later(&mut self, pid: i32, now: Instant) {
        if self.admissions.len() < 32 {
            self.admissions.entry(pid).or_insert((
                now + Duration::from_millis(80),
                now + FALLBACK,
                2,
            ));
        }
    }
    pub(super) fn admitted(&mut self, pid: i32) {
        self.admissions.remove(&pid);
    }
    pub(super) fn due(&mut self, now: Instant) {
        self.admissions.retain(|&pid, (at, expires, left)| {
            if now >= *expires {
                return false;
            }
            if now >= *at {
                self.inventory = true;
                if pid > 0 {
                    self.owners.insert(pid);
                }
                *left -= 1;
                *at = now + Duration::from_millis(180);
            }
            *left != 0
        });
    }
    pub(super) fn reset_pending(&mut self) {
        self.owners.clear();
        self.admissions.clear();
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
    pub(crate) fn mouse_motion(&mut self, defaults: Obj, point: NSPoint, period: Duration) {
        if !self.native_pointer_captured()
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
        if self.dirty || self.events.inventory || self.events.full {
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
                    .map(|(at, expires, _)| (*at).min(*expires)),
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
                if !self.captured_id(owner, id)
                    && !self.live.touched_id(id)
                    && let Some(pid) = owner
                {
                    self.events.owners.insert(pid);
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
        }
        if lifecycle && id.is_none() {
            self.events
                .admit_later(owner.unwrap_or_default(), Instant::now());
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
    fn unchanged_snapshot_stays_quiet_and_reused_id_invalidates_both_owners() {
        let mut work = Work::default();
        let frame = rect(0., 0., 800., 500.);
        work.changes(&[(101, 9, frame)]);
        work.owners.clear();
        work.changes(&[(101, 9, frame)]);
        assert!(work.owners.is_empty());
        work.changes(&[(102, 9, frame)]);
        assert_eq!(work.owners, HashSet::from([101, 102]));
        work.owners.clear();
        work.changes(&[]);
        assert_eq!(work.owners, HashSet::from([102]));
    }
}
