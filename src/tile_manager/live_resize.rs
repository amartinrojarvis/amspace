//! Optional writes to neighbours only. A refused/slow call yields the remainder
//! of this gesture to macOS. No backlog and no provisional state in Desktop.
use super::*;

#[derive(Default)]
pub(super) struct Live {
    enabled: bool,
    halted: bool,
    last_batch: Option<Instant>,
    sent: HashMap<u32, NSRect>,
    touched: Option<Workspace>,
    period: Option<Duration>,
}
impl Live {
    pub(super) fn begin(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.halted = false;
        self.last_batch = None;
        self.sent.clear();
        self.touched = None;
        self.period = None;
    }
    pub(super) fn wanted(&self) -> bool {
        self.enabled && !self.halted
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
        Some(now + (period / 2).min(Duration::from_millis(4)))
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
            self.live.halted = true;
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
            let allowed = || Instant::now() < until && !crate::ui::input_boundary_pending();
            if !allowed() {
                self.live.halted = true;
                break;
            }
            let Some(from) = ws::owned_visible_frame(w.pid, id) else {
                continue;
            };
            if ax::integral_frame(from) == target {
                continue;
            }
            if spaces::window_space(id) != Some(key.1) || ax::window_id(w.element.0) != Some(id) {
                continue;
            }
            if !allowed() {
                self.live.halted = true;
                break;
            }
            self.live.touched = Some(key);
            let accepted = ax::set_frame_step_while(w.element.0, from, target, allowed);
            if !accepted || !allowed() {
                self.live.halted = true;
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
    fn slow_provider_cannot_build_a_backlog_or_leak_into_a_new_gesture() {
        let mut live = Live::default();
        let now = Instant::now();
        let period = Duration::from_millis(6);
        live.begin(true);
        live.clock(period);
        assert_eq!(live.open(now), Some(now + period / 2));
        assert_eq!(live.open(now + Duration::from_millis(2)), None);
        live.halted = true;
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
