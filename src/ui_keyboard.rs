//! One bounded FIFO for discrete commands, never one dispatch block per key.
//! Only accepted semantic commands reach this file. The tap never calls AppKit.
use super::*;
use crate::interaction_trace::{self as trace, Source, Stage, Token};
use crate::{
    tile_hotkey::Action,
    tile_picker::{Input, Picker, Section},
};
use std::{ffi::c_void, sync::Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShortcutOrigin {
    Carbon,
    Priority,
}
#[derive(Clone, Copy)]
enum PanelAction {
    Key(Input, bool),
    Choice(isize),
}
#[derive(Clone, Copy)]
enum Request {
    Global {
        action: Action,
        origin: ShortcutOrigin,
        registration: u64,
        focus: u64,
    },
    Panel {
        id: isize,
        operation: PanelAction,
    },
}
#[derive(Clone, Copy)]
struct Command {
    token: Token,
    request: Request,
    received: Instant,
    epoch: u64,
    // Seconds since boot excluding sleep; absent/uncorrelated sources are not
    // reported as zero delay. Physical event time is not a compositor timestamp.
    source_seconds: Option<f64>,
}
const CAP: usize = 32;
const SLICE: usize = 8;
const TTL: Duration = Duration::from_millis(350);
static EPOCH: AtomicU64 = AtomicU64::new(0);
static FOCUS: AtomicU64 = AtomicU64::new(0);
static OVERFLOW: AtomicU64 = AtomicU64::new(0);
pub(super) fn invalidate() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}
pub(crate) fn focus_changed() {
    FOCUS.fetch_add(1, Ordering::AcqRel);
}
type Group = (u32, u64, i32, u32);
struct Fifo {
    items: [Option<Command>; CAP],
    head: usize,
    len: usize,
    armed: bool,
    group: Option<(u64, u64, Group)>,
}
impl Fifo {
    const fn new() -> Self {
        Self {
            items: [None; CAP],
            head: 0,
            len: 0,
            armed: false,
            group: None,
        }
    }
    fn push(&mut self, command: Command) -> Result<bool, ()> {
        // Do not evict an earlier accepted user action to make room for a later one.
        if self.len == CAP {
            return Err(());
        }
        self.items[(self.head + self.len) % CAP] = Some(command);
        self.len += 1;
        Ok(!std::mem::replace(&mut self.armed, true))
    }
    fn pop(&mut self) {
        self.items[self.head] = None;
        self.head = (self.head + 1) % CAP;
        self.len -= 1;
    }
    fn pending_cycles(&self) -> bool {
        self.len > 1
            && self.items[(self.head + 1) % CAP].is_some_and(|next| {
                matches!(
                    next.request,
                    Request::Global {
                        action: Action::NextTab | Action::PreviousTab,
                        ..
                    }
                )
            })
    }
}
static QUEUE: Mutex<Fifo> = Mutex::new(Fifo::new());
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        ctx: *mut c_void,
        callback: extern "C" fn(*mut c_void),
    );
    fn dispatch_after_f(
        time: u64,
        queue: *const c_void,
        ctx: *mut c_void,
        callback: extern "C" fn(*mut c_void),
    );
    fn dispatch_time(time: u64, nanos: i64) -> u64;
}
fn schedule(busy: bool) {
    unsafe {
        let main = ptr::addr_of!(_dispatch_main_q);
        if busy {
            dispatch_after_f(dispatch_time(0, 5_000_000), main, ptr::null_mut(), drain);
        } else {
            dispatch_async_f(main, ptr::null_mut(), drain);
        }
    }
}
fn enqueue(request: Request, source_seconds: Option<f64>) {
    let source = match request {
        Request::Global {
            origin: ShortcutOrigin::Carbon,
            ..
        } => Source::Carbon,
        Request::Global {
            origin: ShortcutOrigin::Priority,
            ..
        } => Source::Priority,
        Request::Panel { .. } => Source::Picker,
    };
    let command = Command {
        request,
        received: Instant::now(),
        epoch: EPOCH.load(Ordering::Acquire),
        token: trace::begin(source, source_seconds),
        source_seconds: source_seconds.filter(|s| s.is_finite() && *s > 0.),
    };
    let result = QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(command);
    if let Ok(wake) = result {
        if matches!(
            request,
            Request::Global {
                action: Action::SendSpace(_),
                ..
            }
        ) {
            SEND_QUEUED.fetch_add(1, Ordering::Relaxed);
        }
        if wake {
            schedule(false);
        }
    } else {
        trace::mark_for(command.token, Stage::Dropped);
        OVERFLOW.fetch_add(1, Ordering::Relaxed);
    }
}
pub(crate) fn queue_shortcut(
    action: Action,
    generation: u64,
    origin: ShortcutOrigin,
    source_seconds: Option<f64>,
) {
    enqueue(
        Request::Global {
            action,
            origin,
            registration: generation,
            focus: FOCUS.load(Ordering::Acquire),
        },
        source_seconds,
    );
}
fn panel_request(panel: Obj, operation: PanelAction, source: Option<f64>) {
    if panel.is_null() {
        return;
    }
    let id: isize = unsafe { msg_send![panel, windowNumber] };
    if id > 0 {
        enqueue(Request::Panel { id, operation }, source);
    }
}
pub(crate) fn layout_picker_key(panel: Obj, key: u16, shift: bool, source_seconds: Option<f64>) {
    if let Some(input) = crate::tile_picker::key_input(key, 1, shift) {
        panel_request(
            panel,
            PanelAction::Key(input, matches!(key, 125 | 126)),
            source_seconds,
        );
    }
}
pub(crate) fn cancel_layout_picker(panel: Obj) {
    panel_request(panel, PanelAction::Key(Input::Cancel, false), None);
}
pub(super) fn choice(sender: Obj) {
    if !sender.is_null() {
        unsafe {
            panel_request(
                msg_send![sender, window],
                PanelAction::Choice(msg_send![sender, tag]),
                None,
            );
        }
    }
}
pub(super) fn overflows() -> u64 {
    OVERFLOW.load(Ordering::Relaxed)
}

fn expired(command: &Command) -> bool {
    if command.received.elapsed() > TTL {
        return true;
    }
    // Quartz, NSEvent and Carbon specify uptime. Reject a genuinely stale native
    // delivery, but do not infer a delay from a missing or future/uncorrelated clock.
    command.source_seconds.is_some_and(|source| {
        let now = trace::uptime_ns() as f64 * 1e-9;
        now >= source && now - source > TTL.as_secs_f64()
    })
}
extern "C" fn drain(_: *mut c_void) {
    autoreleasepool(|_| drain_main());
}
fn drain_main() {
    let mut busy = false;
    for _ in 0..SLICE {
        let (command, next_cycle, group) = {
            let q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(c) = q.items[q.head] else {
                break;
            };
            (c, q.pending_cycles(), q.group)
        };
        let send = matches!(
            command.request,
            Request::Global {
                action: Action::SendSpace(_),
                ..
            }
        );
        let mut retain_group = None;
        if command.epoch == EPOCH.load(Ordering::Acquire) && !geometry_barrier_pending() {
            if expired(&command) {
                trace::mark_for(command.token, Stage::Dropped);
                if send {
                    SEND_EXPIRED.fetch_add(1, Ordering::Relaxed);
                }
            } else {
                let mut target = ptr::null_mut();
                let result = APP.with(|state| {
                    deliver_shortcut(
                        state,
                        command.received,
                        command.epoch,
                        EPOCH.load(Ordering::Acquire),
                        command,
                        |app, c| {
                            target = Retained::as_ptr(&app.target) as Obj;
                            retain_group = execute(app, c, next_cycle, group);
                        },
                    )
                });
                if !target.is_null() {
                    resume_parked_input(target);
                }
                if result == ShortcutDelivery::Busy {
                    if send {
                        SEND_RETRIED.fetch_add(1, Ordering::Relaxed);
                    }
                    busy = true;
                    break;
                }
            }
        } else {
            trace::mark_for(command.token, Stage::Dropped);
        }
        let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        q.pop();
        q.group = retain_group;
    }
    let again = {
        let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        if q.len == 0 {
            q.armed = false;
            q.group = None;
            false
        } else {
            true
        }
    };
    if again {
        schedule(busy);
    }
}
fn execute(
    app: &mut App,
    command: Command,
    next_cycle: bool,
    prior: Option<(u64, u64, Group)>,
) -> Option<(u64, u64, Group)> {
    let _scope = trace::enter(command.token);
    trace::mark(Stage::Delivered);
    match command.request {
        Request::Global {
            action,
            origin,
            registration,
            focus,
        } => {
            if registration != crate::shortcuts::generation()
                || (origin == ShortcutOrigin::Priority) != app.shortcuts.priority
            {
                trace::mark(Stage::Rejected);
                return None;
            }
            let cycle = matches!(action, Action::NextTab | Action::PreviousTab);
            let changed = focus != FOCUS.load(Ordering::Acquire);
            let anchor = if cycle && (next_cycle || changed) {
                app.tile_manager.front_group_anchor()
            } else {
                None
            };
            if changed
                && !matches!(
                    action,
                    Action::Desktop(_) | Action::Layouts | Action::Scene(_)
                )
                && !(cycle
                    && anchor.is_some()
                    && prior == anchor.map(|g| (command.epoch, focus, g)))
            {
                trace::mark(Stage::Rejected);
                return None;
            }
            if matches!(action, Action::SendSpace(_)) {
                SEND_DELIVERED.fetch_add(1, Ordering::Relaxed);
            }
            app.shortcut_action(action);
            if next_cycle {
                anchor.map(|g| (command.epoch, focus, g))
            } else {
                None
            }
        }
        Request::Panel { id, operation } => {
            let Some(picker) = app.layout_picker.as_mut().filter(|p| p.is_panel_id(id)) else {
                trace::mark(Stage::Rejected);
                return None;
            };
            if matches!(operation, PanelAction::Key(Input::Move(_), _)) {
                picker.keyboard_navigation();
            }
            match operation {
                PanelAction::Key(Input::Template(index), _) => {
                    if picker.direct(Section::Templates, index) {
                        app.commit_picker();
                    }
                }
                PanelAction::Key(Input::Scene(index), _) => {
                    if picker.direct(Section::Scenes, index) {
                        app.commit_picker();
                    }
                }
                PanelAction::Key(Input::Page(section, direction), _) => {
                    page(app, section, direction);
                }
                PanelAction::Key(Input::Move(offset), row) => {
                    picker.move_selection(offset * if row { picker.columns as isize } else { 1 })
                }
                PanelAction::Key(Input::Library, _) | PanelAction::Choice(-2) => {
                    app.dismiss_layout_picker();
                    app.scene_action(130);
                }
                PanelAction::Key(Input::Confirm, _) => app.commit_picker(),
                PanelAction::Key(Input::Cancel, _) => app.dismiss_layout_picker(),
                PanelAction::Choice(-1) => app.dismiss_layout_picker(),
                PanelAction::Choice(tag) if tag < 0 => {
                    if let Some((section, direction)) = Picker::mouse_page(tag) {
                        page(app, section, direction);
                    }
                }
                PanelAction::Choice(index) => {
                    if picker.choose(index as usize) {
                        app.commit_picker();
                    }
                }
            }
            None
        }
    }
}

fn page(app: &mut App, section: Section, direction: isize) {
    let Some(current) = app.layout_picker.as_ref() else {
        return;
    };
    let Some(pages) = current.pages_after(section, direction) else {
        return;
    };
    let target = Retained::as_ptr(&app.target) as Obj;
    let defaults = Retained::as_ptr(&app.defaults) as Obj;
    if let Some(mut picker) = Picker::with_pages(current.context.clone(), target, defaults, pages) {
        picker.keyboard_navigation();
        // A fresh panel number invalidates key and mouse commands queued
        // against cards on the previous page.
        app.layout_picker = Some(picker);
        app.layout_picker.as_ref().unwrap().show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn command(action: Action) -> Command {
        Command {
            request: Request::Global {
                action,
                origin: ShortcutOrigin::Carbon,
                registration: 4,
                focus: 0,
            },
            received: Instant::now(),
            source_seconds: None,
            epoch: 4,
            token: Token::default(),
        }
    }
    #[test]
    fn distinct_presses_keep_order_under_backpressure_without_rearming() {
        let mut q = Fifo::new();
        for i in 0..CAP {
            assert_eq!(
                q.push(command(if i == 0 {
                    Action::PreviousTab
                } else {
                    Action::NextTab
                })),
                Ok(i == 0)
            );
        }
        assert_eq!(q.push(command(Action::Float)), Err(()));
        assert!(q.pending_cycles());
        for i in 0..CAP {
            assert!(
                matches!(q.items[q.head].unwrap().request,Request::Global {action,..} if action == if i==0 {Action::PreviousTab} else {Action::NextTab})
            );
            q.pop();
        }
        assert_eq!(q.len, 0);
    }
    #[test]
    fn expired_order_cannot_target_a_new_window_after_nested_ax() {
        let mut sent = command(Action::Float);
        sent.received = Instant::now() - Duration::from_millis(400);
        assert!(expired(&sent));
        let mut fresh = command(Action::Float);
        fresh.source_seconds = Some(trace::uptime_ns() as f64 * 1e-9 - 1.);
        assert!(expired(&fresh));
        fresh.source_seconds = None;
        assert!(!expired(&fresh));
    }
}
