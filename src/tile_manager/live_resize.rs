//! Optional writes to neighbours only. A refused/slow call yields the remainder
//! of this gesture to macOS. No backlog and no provisional state in Desktop.
use super::*;

#[derive(Debug)]
enum Stop {
    Boundary,
    PreflightBudget,
    WriteBudget,
    WriteRefused,
}
#[derive(Default, Debug, PartialEq, Eq)]
enum Preflight {
    #[default]
    Initial,
    Deferred,
    Retried,
}
#[derive(Default, Debug)]
pub(super) struct Live {
    enabled: bool,
    stopped: Option<Stop>,
    preflight: Preflight,
    last_batch: Option<Instant>,
    sent: HashMap<u32, NSRect>,
    touched: Option<Workspace>,
    period: Option<Duration>,
}
impl Live {
    pub(super) fn begin(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.stopped = None;
        self.preflight = Preflight::Initial;
        self.last_batch = None;
        self.sent.clear();
        self.touched = None;
        self.period = None;
    }
    pub(super) fn wanted(&self) -> bool {
        self.enabled && self.stopped.is_none()
    }
    pub(super) fn clock(&mut self, period: Duration) {
        self.period = Some(period);
    }
    pub(super) fn touched_id(&self, id: u32) -> bool {
        self.sent.contains_key(&id)
    }
    fn open(&mut self, now: Instant) -> Option<Instant> {
        if !self.wanted() {
            return None;
        }
        let period = self.period.unwrap_or(Duration::from_nanos(16_666_667));
        if self
            .last_batch
            .is_some_and(|last| now.saturating_duration_since(last) < period)
        {
            return None;
        }
        self.last_batch = Some(now);
        // A slow compositor lookup can consume the whole first sample.
        // Give the one permitted retry at most half a refresh interval.
        // Once any write starts, never expand the ordinary budget.
        let retry = self.preflight == Preflight::Deferred;
        if retry {
            self.preflight = Preflight::Retried;
        }
        let cap = Duration::from_millis(if retry { 8 } else { 4 });
        Some(now + (period / 2).min(cap))
    }
    fn ready_to_write(&mut self, now: Instant, until: Instant, boundary: bool) -> bool {
        if boundary {
            self.stopped = Some(Stop::Boundary);
        } else if now < until {
            return true;
        } else {
            self.preflight_timeout();
        }
        false
    }
    fn check(&mut self, until: Instant) -> bool {
        self.ready_to_write(Instant::now(), until, crate::ui::input_boundary_pending())
    }
    fn preflight_timeout(&mut self) {
        if self.preflight != Preflight::Initial || self.touched.is_some() {
            self.stopped = Some(Stop::PreflightBudget);
        } else {
            // No write issued: allow one more real input sample, not a timer.
            self.preflight = Preflight::Deferred;
        }
    }
    fn finish(&mut self) -> Option<Workspace> {
        let scope = self.touched.take();
        self.begin(false);
        scope
    }
}
impl Manager {
    pub(super) fn end_live_resize(&mut self) {
        self.resize_guide = None;
        self.magnet_glow.hide();
        if let Some(key) = self.live.finish() {
            // If an IPC changed only size before cancellation, reconcile the
            // actual native frame. A stale proposal is never played backwards.
            self.events.inventory = true;
            for (&id, w) in &self.windows {
                if w.space == key {
                    self.events.owners.insert(w.pid);
                    self.observed_frames.remove(&id);
                }
            }
        }
    }
    pub(super) fn live_neighbours(
        &mut self,
        grabbed: u32,
        key: Workspace,
        expected: NSRect,
        frames: &[(u32, NSRect)],
    ) {
        let Some(until) = self.live.open(Instant::now()) else {
            return;
        };
        if self.events.authority_missing
            || area(key.0) != Some(expected)
            || !ax::trusted()
            || crate::focus::secure_input()
            || crate::ui::input_boundary_pending()
        {
            self.live.stopped = Some(Stop::Boundary);
            return;
        }
        for &(id, desired) in frames {
            if id == grabbed
                || self.floating.contains(&id)
                || self.inactive_tabs.contains(&id)
                || self.constrained.contains_key(&id)
            {
                continue;
            }
            let target = ax::integral_frame(desired);
            if self.live.sent.get(&id) == Some(&target) {
                continue;
            }
            let Some(w) = self.windows.get(&id).filter(|w| w.space == key) else {
                continue;
            };
            if self.events.deferred(w.pid) {
                continue;
            }
            if !self.live.check(until) {
                break;
            }
            let Some(from) = ws::owned_visible_frame(w.pid, id) else {
                continue;
            };
            if ax::integral_frame(from) == target {
                continue;
            }
            // A single Quartz lookup may already have exhausted this frame.
            // Do not queue Space or AX calls after the deadline.
            if !self.live.check(until) {
                break;
            }
            if spaces::window_space(id) != Some(key.1) {
                continue;
            }
            if !self.live.check(until) {
                break;
            }
            match ax::live_window_id(w.element.0) {
                Ok(Some(actual)) if actual == id => {}
                Ok(_) => continue,
                Err(()) => {
                    if crate::ui::input_boundary_pending() {
                        self.live.stopped = Some(Stop::Boundary);
                    } else {
                        self.live.preflight_timeout();
                    }
                    break;
                }
            }
            if !self.live.check(until) {
                break;
            }
            self.live.touched = Some(key);
            let allowed = || Instant::now() < until && !crate::ui::input_boundary_pending();
            let accepted = ax::set_live_frame_step(w.element.0, from, target, allowed);
            if !accepted || !allowed() {
                self.live.stopped = Some(if crate::ui::input_boundary_pending() {
                    Stop::Boundary
                } else if Instant::now() >= until {
                    Stop::WriteBudget
                } else {
                    Stop::WriteRefused
                });
                break;
            }
            self.live.sent.insert(id, target);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_deferred_first_validation_can_borrow_half_a_slow_refresh() {
        let now = Instant::now();
        for (period, first, retry) in [(33, 4, 8), (16, 4, 8), (12, 4, 6), (8, 4, 4), (6, 3, 3)] {
            let period = Duration::from_millis(period);
            let mut live = Live::default();
            live.begin(true);
            live.clock(period);
            let first_end = live.open(now).unwrap();
            assert_eq!(first_end - now, Duration::from_millis(first));
            assert!(!live.ready_to_write(first_end, first_end, false));
            let second = now + period;
            let second_end = live.open(second).unwrap();
            assert_eq!(second_end - second, Duration::from_millis(retry));
            assert!(live.ready_to_write(second, second_end, false));
            let third = second + period;
            assert_eq!(
                live.open(third).unwrap() - third,
                Duration::from_millis(first)
            );
            live.preflight_timeout();
            assert!(!live.wanted());
            assert!(live.finish().is_none());
        }
    }
    #[test]
    fn a_late_preflight_gets_one_real_sample_but_never_retries_a_write_or_boundary() {
        let mut live = Live::default();
        let now = Instant::now();
        let period = Duration::from_millis(16);
        live.begin(true);
        let first = live.open(now).unwrap();
        assert!(!live.ready_to_write(first, first, false));
        assert!(live.open(first).is_none());
        let next = now + period * 2;
        let second = live.open(next).unwrap();
        assert!(live.ready_to_write(next, second, false));
        assert!(!live.ready_to_write(second, second, false));
        assert!(live.open(next + period * 2).is_none());
        live.begin(true);
        live.touched = Some((1, 7));
        assert!(!live.ready_to_write(first, first, false));
        assert!(!live.wanted());
        live.begin(true);
        assert!(!live.ready_to_write(now, first, true));
        assert!(!live.wanted());
    }
    #[test]
    fn slow_provider_cannot_build_a_backlog_or_leak_into_a_new_gesture() {
        let mut live = Live::default();
        let now = Instant::now();
        let period = Duration::from_millis(6);
        live.begin(true);
        live.clock(period);
        assert_eq!(live.open(now), Some(now + period / 2));
        assert_eq!(live.open(now + Duration::from_millis(2)), None);
        live.stopped = Some(Stop::WriteBudget);
        live.touched = Some((1, 7));
        assert_eq!(live.open(now + period), None);
        assert_eq!(live.finish(), Some((1, 7)));
        assert_eq!(live.finish(), None);
        assert_eq!(live.open(now + period), None);
        live.begin(true);
        assert_eq!(
            live.open(now + period),
            Some(now + period + Duration::from_millis(4))
        );
    }
}
