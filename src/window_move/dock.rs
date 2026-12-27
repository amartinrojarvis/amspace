//! Foreground-only keyboard transfer. The Dock carries a specific native
//! window ID, independently of the cursor, the title and the app's controls.
use super::*;

type Send = unsafe extern "C" fn(i32, u32);
fn sender() -> Option<Send> {
    static API: OnceLock<Option<Send>> = OnceLock::new();
    *API.get_or_init(|| unsafe {
        let p = libc::dlsym(
            libc::RTLD_DEFAULT,
            c"CoreDockSendDragWindowMessage".as_ptr(),
        );
        (!p.is_null()).then(|| std::mem::transmute::<*mut libc::c_void, Send>(p))
    })
}

// The Dock tracks a session-wide operation. Only end a hold we started.
// Taking this guard also releases it on cancellation, sleep or an error.
struct Hold {
    send: Send,
    id: u32,
}
impl Hold {
    fn begin(send: Send, id: u32) -> Self {
        unsafe { send(1, id) };
        Self { send, id }
    }
}
impl Drop for Hold {
    fn drop(&mut self) {
        unsafe { (self.send)(2, self.id) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Prepare,
    Fade,
    Moving { from: usize, to: usize },
    Landed,
    Returning { from: usize, to: usize },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leg {
    Direct(keys::Key),
    Steps,
}
fn leg(from: usize, end: usize, route: Leg) -> usize {
    match route {
        Leg::Direct(_) => end,
        Leg::Steps if from < end => from + 1,
        Leg::Steps => from - 1,
    }
}
pub(super) struct Carry {
    pid: i32,
    id: u32,
    source: Workspace,
    frame: NSRect,
    path: Vec<u64>,
    right: bool,
    outward: Leg,
    back: Option<Leg>,
    send: Send,
    hold: Option<Hold>,
    phase: Phase,
    since: Instant,
    seen: Option<Instant>,
    activity: veil::Activity,
    posted: u32,
    pub(super) veil: Option<veil::Veil>,
}
fn pointer_on(display: u32) -> bool {
    tile_manager::pointer().and_then(ws::display_at) == Some(display)
}

impl Carry {
    pub(super) fn begin(
        pid: i32,
        id: u32,
        frame: NSRect,
        source: Workspace,
        target: u64,
        stay: bool,
        smooth: bool,
    ) -> Result<Self, &'static str> {
        let send = sender().ok_or(crate::i18n::tr(
            "Esta versión de macOS no ofrece el traslado seguro entre escritorios.",
        ))?;
        let (path, right) = spaces::transfer_path(source.0, source.1, target).ok_or(crate::i18n::tr(
            "El trayecto incluye una pantalla completa o ha cambiado el orden de los escritorios.",
        ))?;
        let select = |target| keys::numbered(target).map_or(Leg::Steps, Leg::Direct);
        let outward = select(target);
        let back = stay.then(|| select(source.1));
        if outward == Leg::Steps {
            if keys::arrow(right).is_none() {
                return Err(crate::i18n::tr(manual::ARROWS));
            }
            if !pointer_on(source.0) {
                return Err(crate::i18n::tr(
                    "Activa el atajo de Mission Control del escritorio de destino o sitúa el puntero en la pantalla de la ventana.",
                ));
            }
        }
        let activity = veil::Activity::current();
        let veil = smooth
            .then(|| veil::Veil::begin(source.0, pid, id))
            .flatten();
        Ok(Self {
            pid,
            id,
            source,
            frame,
            path,
            right,
            outward,
            back,
            send,
            hold: None,
            phase: Phase::Prepare,
            since: Instant::now(),
            seen: None,
            activity,
            posted: 0,
            veil,
        })
    }
    fn enter(&mut self, phase: Phase) {
        if std::env::var_os("AMSPACE_TRACE_TRANSFERS").is_some() {
            eprintln!(
                "dock pid={} id={} phase={phase:?} prev={:?} held={} cover={}",
                self.pid,
                self.id,
                self.since.elapsed(),
                self.hold.is_some(),
                self.veil.is_some()
            );
        }
        self.phase = phase;
        self.since = Instant::now();
        self.seen = None;
    }
    fn hop(&mut self, from: usize, back: bool) -> Result<(), &'static str> {
        let stop = crate::i18n::tr(manual::STOP);
        let (route, end) = if back {
            (self.back.ok_or(stop)?, 0)
        } else {
            (self.outward, self.path.len() - 1)
        };
        let to = leg(from, end, route);
        let dest = self.path[to];
        if !self.valid_route()
            || spaces::window_space(self.id)
                != Some(if back {
                    *self.path.last().ok_or(stop)?
                } else {
                    self.path[from]
                })
            || !spaces::visible_desktops().contains(&(self.source.0, self.path[from]))
        {
            return Err(stop);
        }
        let key = match route {
            Leg::Direct(key) if keys::numbered(dest) == Some(key) => Some(key),
            Leg::Direct(_) => return Err(stop),
            Leg::Steps if back => None,
            Leg::Steps if pointer_on(self.source.0) => Some(keys::arrow(self.right).ok_or(stop)?),
            Leg::Steps => return Err(stop),
        };
        if !back && from == 0 {
            if super::current_document(self.pid, self.id, self.source) != Some(self.frame) {
                return Err(stop);
            }
            self.hold = Some(Hold::begin(self.send, self.id));
        }
        if let Some(key) = key {
            if !key.post() {
                return Err(stop);
            }
            self.posted += 1;
            if let Some(veil) = &mut self.veil {
                veil.posted_arrow();
            }
        } else {
            // A navigation swipe explicitly addresses this display and is
            // only allowed once the Dock has released the carried window.
            crate::space_switch::swipe(!self.right, self.source.0).ok_or(stop)?;
        }
        self.enter(if back {
            Phase::Returning { from, to }
        } else {
            Phase::Moving { from, to }
        });
        Ok(())
    }
    fn valid_route(&self) -> bool {
        spaces::transfer_path(self.source.0, self.source.1, self.path[self.path.len() - 1])
            .is_some_and(|(path, right)| self.path == path && self.right == right)
    }
    pub(super) fn step(
        &mut self,
        placements: &mut Vec<KeyboardPlacement>,
    ) -> Result<bool, &'static str> {
        let stop = crate::i18n::tr(manual::STOP);
        let elapsed = self.since.elapsed();
        if elapsed > Duration::from_secs(2)
            || crate::focus::secure_input()
            || crate::desktop_mode::active()
            || crate::ui::geometry_barrier_pending()
            || super::buttons_down()
            || ws::transfer_owner_pid(self.id) != Some(self.pid)
            || self.activity.intervened(&mut self.posted)
        {
            return Err(stop);
        }
        if self
            .veil
            .as_mut()
            .is_some_and(|v| v.expired() || v.interrupted())
        {
            self.veil = None;
        }
        let last = self.path.len() - 1;
        let target = self.path[last];
        let visible = spaces::visible_desktops()
            .into_iter()
            .find(|&(d, _)| d == self.source.0)
            .ok_or(stop)?
            .1;
        match self.phase {
            Phase::Prepare => {
                if let Some(v) = &self.veil {
                    match v.capture(elapsed) {
                        veil::Capture::Waiting => return Ok(false),
                        veil::Capture::Ready
                            if super::current_document(self.pid, self.id, self.source)
                                == Some(self.frame)
                                && v.show()
                                && v.pin() =>
                        {
                            self.enter(Phase::Fade);
                            return Ok(false);
                        }
                        _ => self.veil = None,
                    }
                }
                self.hop(0, false)?;
            }
            Phase::Fade => {
                if visible != self.source.1 {
                    return Err(stop);
                }
                // Wait for AppKit's completion instead of adding a fixed
                // pause, including when Reduce Motion disables animation.
                if self.veil.as_ref().is_some_and(veil::Veil::opaque) {
                    self.hop(0, false)?;
                } else if elapsed >= Duration::from_millis(350) {
                    return Err(stop);
                }
            }
            Phase::Moving { from, to } | Phase::Returning { from, to } => {
                let back = matches!(self.phase, Phase::Returning { .. });
                if !manual::crossing(visible, self.path[from], self.path[to], self.seen.is_some())
                    .ok_or(stop)?
                {
                    return Ok(false);
                }
                if !back && to == last {
                    self.hold = None;
                    self.enter(Phase::Landed);
                    return Ok(false);
                }
                if spaces::window_space(self.id) != Some(if back { target } else { visible }) {
                    return Ok(false);
                }
                // On the last hop the parent already verifies two consecutive
                // samples. Only intermediate hops need a separate dwell.
                if back && to == 0 {
                    if self.seen.replace(Instant::now()).is_none() {
                        return Ok(false);
                    }
                    return self.valid_route().then_some(true).ok_or(stop);
                }
                if self.seen.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(60)
                {
                    return Ok(false);
                }

                self.hop(to, back)?;
            }
            Phase::Landed => {
                if visible != target {
                    return Err(stop);
                }
                if spaces::window_space(self.id) != Some(target) {
                    return Ok(false);
                }

                if self.back.is_none() {
                    return Ok(true);
                }
                if manual::place_arrival(placements, self.pid, self.id, (self.source.0, target))? {
                    self.since = Instant::now();
                    return Ok(false);
                }
                self.hop(last, true)?;
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_is_exactly_once_even_when_a_pending_operation_is_dropped() {
        use std::sync::Mutex;
        static CALLS: Mutex<Vec<(i32, u32)>> = Mutex::new(Vec::new());
        unsafe extern "C" fn record(action: i32, id: u32) {
            CALLS.lock().unwrap().push((action, id));
        }
        let mut slot = Some(Hold::begin(record, 123));
        drop(slot.take());
        drop(slot);
        let cancelled = Some(Hold::begin(record, 456));
        drop(cancelled);
        assert_eq!(
            *CALLS.lock().unwrap(),
            [(1, 123), (2, 123), (1, 456), (2, 456)]
        );
    }
    #[test]
    fn fallback_only_advances_one_hop_at_a_time() {
        assert_eq!(leg(0, 5, Leg::Steps), 1);
        assert_eq!(leg(3, 0, Leg::Steps), 2);
    }
}
