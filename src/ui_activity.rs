//! Only a creation or a fresh process launch can start a background transfer.
//! Activation, geometry changes and relisting a Space are never creations.
use super::*;
use crate::{i18n::tr, tile_rules};
use std::collections::{HashMap, VecDeque};

type Key = (i32, u32);
const NEVER: &str = ":never:";
const CAP: usize = 32;
const MAX_AGE: Duration = Duration::from_millis(1200);
struct Notice {
    pid: i32,
    element: Option<ax::Owned>,
    since: Instant,
    retry: u8,
}
thread_local! {
    static HAS_CREATIONS:Cell<bool>=const {Cell::new(false)};
    static WATCH:Cell<bool>=const {Cell::new(false)};
    static INBOX:RefCell<[Option<Notice>;CAP]>=const {RefCell::new([const{None};CAP])};
}

// AX can reenter while the model is borrowed. Retain the exact source, never
// look up the front window later or perform an AX read inside the callback.
pub(crate) fn created(pid: i32, retain: impl FnOnce() -> ax::Owned) {
    if !WATCH.get() {
        return;
    }
    INBOX.with_borrow_mut(|inbox| {
        if let Some(slot) = inbox.iter_mut().find(|e| e.is_none()) {
            *slot = Some(Notice {
                pid,
                element: Some(retain()),
                since: Instant::now(),
                retry: 0,
            });
            HAS_CREATIONS.set(true);
            ws::queue_accessibility_event(false);
        }
    })
}
#[derive(Default)]
pub(super) struct Activity {
    pub enabled: bool,
    pub allow_late: bool,
    hints: Option<crate::quiet_open::Hints>,
    pending: VecDeque<Notice>,
    recent: VecDeque<(Key, Instant)>,
    pub marks: HashMap<u64, Vec<Key>>,
    pulse: Option<u64>,
    rules: HashMap<String, String>,
    controls: Option<Controls>,
}

fn late_enabled(d: Obj) -> bool {
    crate::window_move::space_moves_available()
        && crate::tile_manager::pref_or(d, "activity.allowLate", 1) != 0
}
fn resolve_rule<'a>(uuid: &str, mut desks: impl Iterator<Item = (&'a str, u64)>) -> Option<u64> {
    if uuid == NEVER || uuid.is_empty() {
        return None;
    }
    let mut matching = desks.by_ref().filter(|(u, _)| *u == uuid);
    let id = matching.next()?.1;
    (id != 0 && matching.next().is_none()).then_some(id)
}
fn unanimous(mut locations: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    let s = locations.next()??;
    (s != 0 && locations.all(|x| x == Some(s))).then_some(s)
}
pub(crate) fn origin(rows: &[ws::TransitionWindow], pid: i32, except: u32) -> Option<u64> {
    unanimous(
        rows.iter()
            .filter(|w| {
                w.pid == pid
                    && w.id != except
                    && w.layer == 0
                    && w.frame
                        .is_some_and(|r| r.size.width >= 80. && r.size.height >= 50.)
                    && ws::ordered_in(w.id) != Some(false)
            })
            .map(|w| spaces::window_space(w.id)),
    )
}
// LaunchServices often reparents an app to launchd. Do not guess its sender.
fn parent(pid: i32) -> Option<i32> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let len = std::mem::size_of_val(&info) as i32;
    let n =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), len) };
    let p = info.pbi_ppid as i32;
    (n == len && info.pbi_pid == pid as u32 && p > 1 && p != pid).then_some(p)
}
fn choose(
    rule: Option<Option<u64>>,
    background: bool,
    same: impl FnOnce() -> Option<u64>,
    launcher: impl FnOnce() -> Option<u64>,
) -> Option<u64> {
    match rule {
        Some(destination) => destination, // A removed desktop never falls back to another one.
        None if background => same().or_else(launcher),
        // A newly launched child can already have taken the front. Only
        // a confirmed direct parent, never a sibling guess, may route it.
        None => launcher(),
    }
}
pub(crate) fn regular(pid: i32) -> bool {
    unsafe {
        let app: Obj =
            msg_send![class!(NSRunningApplication),runningApplicationWithProcessIdentifier:pid];
        if app.is_null() {
            return false;
        }
        let policy: isize = msg_send![app, activationPolicy];
        policy == 0 && !msg_send![app, isTerminated]
    }
}
pub(super) fn front() -> Option<i32> {
    unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Obj = msg_send![workspace, frontmostApplication];
        (!app.is_null()).then(|| msg_send![app, processIdentifier])
    }
}
impl Activity {
    pub fn cancel(&mut self) {
        HAS_CREATIONS.set(false);
        INBOX.with_borrow_mut(|i| i.fill_with(|| None));
        self.pending.clear();
        if let Some(h) = self.hints.as_mut() {
            h.clear();
        }
    }
    pub fn suspend(&mut self) {
        WATCH.set(false);
        self.enabled = false;
        self.hints = None;
        self.cancel();
    }
    fn enqueue(&mut self, n: Notice) {
        if self.pending.len() < CAP && n.since.elapsed() < MAX_AGE {
            self.pending.push_back(n);
        }
    }
    fn remember(&mut self, key: Key) -> bool {
        self.recent
            .retain(|(_, t)| t.elapsed() < Duration::from_secs(3));
        if self.recent.iter().any(|&(k, _)| k == key) {
            return false;
        }
        if self.recent.len() >= CAP {
            self.recent.pop_front();
        }
        self.recent.push_back((key, Instant::now()));
        true
    }
    pub fn clear_visible(&mut self, visible: &[(u32, u64)]) -> bool {
        let before = self.marks.len();
        self.marks
            .retain(|id, _| !visible.iter().any(|&(_, s)| s == *id));
        before != self.marks.len()
    }
    pub fn dot(&self, space: u64, desktops: &[u64]) -> u8 {
        let matches = |id| {
            if space == 0 {
                desktops.contains(&id)
            } else {
                space == id
            }
        };
        if !self.marks.keys().copied().any(matches) {
            0
        } else if self.pulse.is_some_and(matches) {
            2
        } else {
            1
        }
    }
}
impl App {
    fn configure_hints(&mut self) {
        if !self.activity.allow_late {
            self.activity.hints = None;
        } else if self.activity.hints.is_none() {
            self.activity.hints = crate::quiet_open::Hints::bind();
        }
    }
    pub(super) fn configure_activity(&mut self) {
        let d = Retained::as_ptr(&self.defaults) as Obj;
        let enabled = !self.sleeping
            && !self.tiling_paused
            && !crate::desktop_mode::active()
            && unsafe { value(d, "activity.enabled") }
            && ax::trusted();
        self.activity.enabled = enabled;
        self.activity.allow_late = enabled && late_enabled(d);
        self.configure_hints();
        WATCH.set(enabled);
        if !enabled {
            self.activity.cancel();
        }
        if enabled {
            self.activity.rules = tile_rules::dictionary(d, ns_string!("activity.rules"))
                .into_iter()
                .collect();
        }
    }
    pub(super) fn activity_arrivals(&mut self) {
        if !self.activity.enabled || !HAS_CREATIONS.replace(false) {
            return;
        }
        let mut added = false;
        INBOX.with_borrow_mut(|inbox| {
            for slot in inbox.iter_mut() {
                if let Some(n) = slot.take() {
                    self.activity.enqueue(n);
                    added = true;
                }
            }
        });
        if added {
            self.run_activity();
        }
    }
    fn schedule_activity(&self, delay: f64) {
        schedule_app_callback(
            Retained::as_ptr(&self.target) as Obj,
            sel!(activityStep:),
            delay,
        );
    }
    fn run_activity(&mut self) {
        if !self.activity.enabled
            || self.sleeping
            || self.tiling_paused
            || self.switching.is_some()
            || self.layout_picker.is_some()
            || self.scene_owns_geometry()
            || self.tab_menu.is_some()
            || geometry_barrier_pending()
            || focus::secure_input()
            || crate::desktop_mode::active()
            || mouse_delivery::pending_count() != 0
            || self.tile_manager.gesture_captured()
            || self.tile_manager.tab_input_blocked()
        {
            self.activity.cancel();
            return;
        }
        if self.transfer.is_some() {
            return;
        }
        if let Some(mut n) = self.activity.pending.pop_front()
            && n.since.elapsed() < MAX_AGE
            && regular(n.pid)
            && !self.route_window(&n)
            && n.retry < 3
        {
            n.retry += 1;
            self.activity.enqueue(n);
        }
        if self.transfer.is_none() && !self.activity.pending.is_empty() {
            self.schedule_activity(
                if self.activity.pending.front().is_some_and(|n| n.retry == 0) {
                    0.005
                } else {
                    0.12
                },
            );
        }
    }
    // False means native identity is not yet available. Never re-send a move.
    fn route_window(&mut self, n: &Notice) -> bool {
        let pid = n.pid;
        let bundle = tile_rules::application_id(pid);
        if bundle.as_deref().is_some_and(ax::transient_system_bundle) {
            return true;
        }
        let exact = if let Some(element) = &n.element {
            let Ok(Some(id)) = ax::live_window_id(element.0) else {
                return false;
            };
            Some(id)
        } else {
            None
        };
        let Some(rows) = ws::transition_windows() else {
            return false;
        };
        let id = if let Some(id) = exact {
            id
        } else {
            // The first window may predate installation of the app observer.
            let mut ids = rows
                .iter()
                .filter(|w| {
                    w.pid == pid
                        && w.layer == 0
                        && w.frame.is_some()
                        && ws::ordered_in(w.id) != Some(false)
                })
                .map(|w| w.id);
            let Some(id) = ids.next() else { return false };
            if ids.next().is_some() {
                return true;
            }
            id
        };
        let key = (pid, id);
        // A delayed launch notification must not consume another request or
        // override a previous decision for this exact creation.
        if self
            .activity
            .recent
            .iter()
            .any(|&(k, t)| k == key && t.elapsed() < Duration::from_secs(3))
        {
            return true;
        }
        let Some(w) = rows
            .iter()
            .find(|w| w.id == id && w.pid == pid && w.layer == 0)
        else {
            return false;
        };
        let Some(space) = spaces::window_space(id) else {
            return false;
        };
        // Retry through the existing bounded queue without consuming a hint
        // while a secondary screen is missing from the native sample.
        let Some(inventory) = spaces::desktop_inventory().filter(|s| s.complete) else {
            return false;
        };
        if inventory.normal.is_empty() {
            return true;
        }
        let on_current = !inventory.is_hidden(space);
        if on_current && !self.activity.allow_late {
            return true;
        }
        if on_current && (!w.onscreen || w.frame.is_none()) {
            return false;
        }
        let hinted = bundle
            .as_ref()
            .and_then(|b| self.activity.hints.as_mut()?.take(b, n.since, &rows));
        if !on_current {
            if spaces::settings_desktops().iter().any(|d| d.id == space)
                && ws::ordered_in(id) != Some(false)
                && ax::window_for_id(pid, id).is_some_and(|e| {
                    ax::tileable(e.0)
                        && !ax::flag(e.0, "AXMinimized")
                        && !ax::flag(e.0, "AXFullScreen")
                })
                && self.activity.remember(key)
            {
                self.mark_activity(space, key);
            }
            return true;
        }
        let rule = bundle
            .and_then(|b| self.activity.rules.get(&b))
            .map(|uuid| {
                resolve_rule(
                    uuid,
                    spaces::settings_desktops()
                        .iter()
                        .filter_map(|s| Some((s.uuid.as_deref()?, s.id))),
                )
            });
        if hinted == Some(None) && rule.is_none() {
            self.activity.remember(key);
            return true;
        }
        let target = choose(
            rule.or(hinted),
            front().is_some_and(|p| p != pid),
            || origin(&rows, pid, id),
            || {
                if n.element.is_some() {
                    return None;
                }
                let p = parent(pid)?;
                if !regular(p)
                    || front() == Some(p)
                    || tile_rules::application_id(p).as_deref() == Some("com.apple.finder")
                {
                    return None;
                }
                origin(&rows, p, 0)
            },
        );
        let Some(target) = target else { return true };
        if !self.activity.remember(key)
            || !inventory.is_hidden(target)
            || n.since.elapsed() >= MAX_AGE
        {
            return true;
        }
        let d = Retained::as_ptr(&self.defaults) as Obj;
        if let Ok(p) = crate::window_move::Pending::start_expected(
            &mut self.tile_manager,
            d,
            crate::window_move::Destination::Background(target),
            Some(key),
        ) {
            self.supersede_pointer_focus();
            self.transfer = Some(p);
            self.schedule_transfer_tick();
        }
        true
    }
    pub(super) fn finish_activity(&mut self, arrived: bool, space: u64, key: Key) {
        if arrived && self.activity.enabled {
            self.mark_activity(space, key);
        }
        if !self.activity.pending.is_empty() {
            self.schedule_activity(0.01);
        }
    }
    fn mark_activity(&mut self, space: u64, key: Key) {
        let d = Retained::as_ptr(&self.defaults) as Obj;
        let style = crate::tile_manager::pref_or(d, "activity.style", 2);
        if style == 0
            || !spaces::desktop_inventory().is_some_and(|s| s.is_hidden(space))
            || spaces::window_space(key.1) != Some(space)
            || ws::transfer_owner_pid(key.1) != Some(key.0)
        {
            return;
        }
        let marks = &mut self.activity.marks;
        if marks.len() >= CAP && !marks.contains_key(&space) {
            return;
        }
        let ids = marks.entry(space).or_default();
        if ids.contains(&key) {
            return;
        }
        if ids.len() >= CAP {
            ids.remove(0);
        }
        ids.push(key);
        let reduced: bool = unsafe {
            let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            msg_send![ws, accessibilityDisplayShouldReduceMotion]
        };
        if style == 2 && !reduced {
            self.activity.pulse = Some(space);
            schedule_app_callback(
                Retained::as_ptr(&self.target) as Obj,
                sel!(activityFade:),
                0.48,
            );
        }
        self.status_appearance = None;
        self.refresh_space_display(false);
    }
}
pub(super) extern "C-unwind" fn step(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, App::run_activity);
}
pub(super) extern "C-unwind" fn fade(target: Obj, selector: Sel, _: Obj) {
    with_app_deferred(target, selector, |app| {
        if app.activity.pulse.take().is_some() {
            app.status_appearance = None;
            app.refresh_space_display(false);
        }
    });
}
pub(super) extern "C-unwind" fn launched(_: Obj, _: Sel, note: Obj) {
    if !WATCH.get() {
        return;
    }
    if let Some(pid) = workspace_owner(note).filter(|p| *p != std::process::id() as i32) {
        with_app(|a| {
            if a.activity.enabled && regular(pid) {
                a.activity.enqueue(Notice {
                    pid,
                    element: None,
                    since: Instant::now(),
                    retry: 0,
                });
                a.schedule_activity(0.035);
            }
        });
    }
}

struct Controls {
    apps: Obj,
    spaces: Obj,
    bundles: Vec<String>,
    desktops: Vec<String>,
}

impl App {
    pub(super) unsafe fn build_activity(&mut self, root: Obj, width: f64, target: Obj) {
        unsafe {
            let d = Retained::as_ptr(&self.defaults) as Obj;
            card(root, rect(0., 20., width, 350.));
            let heading = tr("Actividad en segundo plano");
            label(
                root,
                rect(18., 326., width - 90., 24.),
                heading,
                14.,
                0.3,
                false,
            );
            toggle(
                root,
                width - 58.,
                326.,
                heading,
                target,
                170,
                value(d, "activity.enabled"),
            );
            wrapping_label(
                root,
                rect(18., 284., width - 36., 37.),
                tr(
                    "Avisa de ventanas nuevas en otros escritorios. macOS puede mostrarlas o darles el foco. Sin un origen claro, pueden quedarse aquí.",
                ),
                12.,
            );
            preferences::divider(root, 18., 279., width - 36.);
            label(
                root,
                rect(18., 243., width - 196., 22.),
                tr("Aviso en la barra"),
                13.,
                0.,
                false,
            );
            let style = popup(
                root,
                rect(width - 180., 240., 164., 28.),
                &[tr("Sin aviso"), tr("Punto"), tr("Pulso y punto")],
                target,
                171,
            );
            let _: () = msg_send![style,setAccessibilityLabel:&*NSString::from_str(tr("Aviso en la barra"))];
            let _: () = msg_send![style,selectItemAtIndex:crate::tile_manager::pref_or(d,"activity.style",2).clamp(0,2)];
            let preview = tr("Destacar en la vista previa");
            label(
                root,
                rect(18., 207., width - 90., 22.),
                preview,
                13.,
                0.,
                false,
            );
            toggle(
                root,
                width - 58.,
                207.,
                preview,
                target,
                172,
                !value(d, "activity.previewOff"),
            );
            preferences::divider(root, 18., 195., width - 36.);
            let late = tr("Mover ventanas ya visibles");
            label(
                root,
                rect(18., 162., width - 92., 24.),
                late,
                13.,
                0.3,
                false,
            );
            let available = crate::window_move::space_moves_available();
            let late_switch = toggle(root, width - 58., 162., late, target, 175, late_enabled(d));
            let _: () = msg_send![late_switch,setEnabled:available];
            label(
                root,
                rect(18., 137., width - 36., 20.),
                tr(if available {
                    "Si el agente necesita el foco, elige «Nunca mover» para esa app."
                } else {
                    "macOS no permite mover ventanas en segundo plano."
                }),
                11.,
                0.,
                true,
            );
            preferences::divider(root, 18., 130., width - 36.);
            label(
                root,
                rect(18., 100., width - 36., 22.),
                tr("Reglas por aplicación"),
                13.,
                0.3,
                false,
            );
            let half = (width - 42.) / 2.;
            let apps = popup(root, rect(15., 69., half, 27.), &[], target, 173);
            let spaces = popup(root, rect(27. + half, 69., half, 27.), &[], target, 174);
            let _: () = msg_send![apps,setAccessibilityLabel:&*NSString::from_str(tr("Aplicación de destino"))];
            let _: () = msg_send![spaces,setAccessibilityLabel:&*NSString::from_str(tr("Escritorio de destino"))];
            wrapping_label(
                root,
                rect(18., 27., width - 36., 38.),
                tr(
                    "Solo se mueve entre escritorios de la misma pantalla. Un destino fijo también afecta a las ventanas que abras tú.",
                ),
                11.,
            );
            self.activity.controls = Some(Controls {
                apps,
                spaces,
                bundles: vec![],
                desktops: vec![],
            });
            self.refresh_activity_rules();
        }
    }
    pub(super) fn refresh_activity_rules(&mut self) {
        let Some(c) = self.activity.controls.as_mut() else {
            return;
        };
        let d = Retained::as_ptr(&self.defaults) as Obj;
        let saved = tile_rules::dictionary(d, ns_string!("activity.rules"));
        unsafe {
            let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let apps: Obj = msg_send![ws, runningApplications];
            let count: usize = msg_send![apps, count];
            let mut list: HashMap<_, _> = saved
                .iter()
                .map(|(id, _)| (id.clone(), id.clone()))
                .collect();
            for i in 0..count {
                let app: Obj = msg_send![apps,objectAtIndex:i];
                let policy: isize = msg_send![app, activationPolicy];
                let pid: i32 = msg_send![app, processIdentifier];
                if policy != 0 || pid == std::process::id() as i32 {
                    continue;
                }
                let id: Option<Retained<NSString>> = msg_send![app, bundleIdentifier];
                let name: Option<Retained<NSString>> = msg_send![app, localizedName];
                if let (Some(id), Some(name)) = (id, name) {
                    list.insert(id.to_string(), name.to_string());
                }
            }
            let mut names: Vec<_> = list.into_iter().collect();
            names.sort_by_key(|(id, name)| {
                (
                    !saved.iter().any(|(b, _)| b == id),
                    name.to_lowercase(),
                    id.clone(),
                )
            });
            let _: () = msg_send![c.apps, removeAllItems];
            let _: () =
                msg_send![c.apps,addItemWithTitle:&*NSString::from_str(tr("Elegir aplicación…"))];
            c.bundles.clear();
            for (id, name) in &names {
                let mut title = if names.iter().filter(|(_, n)| n == name).count() > 1 {
                    format!("{name} ({id})")
                } else {
                    name.clone()
                };
                if saved.iter().any(|(b, _)| b == id) {
                    title = format!("• {title}");
                }
                let _: () = msg_send![c.apps,addItemWithTitle:&*NSString::from_str(&title)];
                c.bundles.push(id.clone());
            }
            let _: () = msg_send![c.apps,selectItemAtIndex:0isize];
            c.fill_spaces(None);
            let _: () = msg_send![c.apps,setEnabled:late_enabled(d)];
        }
    }
    pub(super) fn activity_change(&mut self, sender: Obj, tag: isize) {
        let d = Retained::as_ptr(&self.defaults) as Obj;
        unsafe {
            if tag == 175 {
                let state: isize = msg_send![sender, state];
                let _: () = msg_send![d,setBool:state!=0,forKey:ns_string!("activity.allowLate")];
                self.activity.cancel();
                self.activity.allow_late = self.activity.enabled && state != 0;
                self.configure_hints();
                if let Some(c) = self.activity.controls.as_ref() {
                    let _: () = msg_send![c.apps,setEnabled:state!=0];
                    let index: isize = msg_send![c.apps, indexOfSelectedItem];
                    let _: () = msg_send![c.spaces,setEnabled:state!=0 && index>0];
                }
                return;
            }
            if tag >= 173 {
                let Some(c) = self.activity.controls.as_mut() else {
                    return;
                };
                let index: isize = msg_send![c.apps, indexOfSelectedItem];
                let id = c.bundles.get((index - 1) as usize);
                if tag == 173 && sender == c.apps {
                    c.fill_spaces(id.cloned().map(|id| {
                        tile_rules::dictionary(d, ns_string!("activity.rules"))
                            .into_iter()
                            .find(|(b, _)| b == &id)
                            .map(|(_, uuid)| uuid)
                    }));
                } else if tag == 174
                    && sender == c.spaces
                    && let Some(id) = id
                {
                    let selected: isize = msg_send![sender, indexOfSelectedItem];
                    let uuid = c.desktops.get((selected - 1) as usize);
                    if selected != 0
                        && !uuid.is_some_and(|u| {
                            u == NEVER
                                || spaces::settings_desktops()
                                    .iter()
                                    .any(|s| s.uuid.as_ref() == Some(u))
                        })
                    {
                        return;
                    }
                    tile_rules::store(
                        d,
                        ns_string!("activity.rules"),
                        id,
                        uuid.map(String::as_str),
                    );
                    self.activity.rules = tile_rules::dictionary(d, ns_string!("activity.rules"))
                        .into_iter()
                        .collect();
                    self.activity.cancel();
                    let item: Obj = msg_send![sender, selectedItem];
                    let title: Option<Retained<NSString>> = msg_send![item, title];
                    if let Some(t) = title {
                        self.feedback(&t.to_string());
                    }
                }
                return;
            }
            if tag == 171 {
                let i: isize = msg_send![sender, indexOfSelectedItem];
                if !(0..=2).contains(&i) {
                    return;
                }
                let _: () = msg_send![d,setInteger:i,forKey:ns_string!("activity.style")];
                self.activity.pulse = None;
                if i == 0 {
                    self.activity.marks.clear();
                }
            } else {
                let state: isize = msg_send![sender, state];
                if tag == 172 {
                    let _: () =
                        msg_send![d,setBool:state==0,forKey:ns_string!("activity.previewOff")];
                } else {
                    let _: () = msg_send![d,setBool:state!=0,forKey:ns_string!("activity.enabled")];
                    if state == 0 {
                        self.activity.marks.clear();
                        self.activity.pulse = None;
                    }
                    self.configure_tiling();
                }
            }
            self.status_appearance = None;
            self.refresh_space_display(false);
        }
    }
}
impl Controls {
    fn fill_spaces(&mut self, selection: Option<Option<String>>) {
        unsafe {
            let _: () = msg_send![self.spaces, removeAllItems];
            let _: () =
                msg_send![self.spaces,addItemWithTitle:&*NSString::from_str(tr("Automático"))];
            let _: () = msg_send![self.spaces,setEnabled:selection.is_some()];
            self.desktops.clear();
            for desk in spaces::settings_desktops() {
                let Some(uuid) = desk.uuid.as_ref().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let _: () =
                    msg_send![self.spaces,addItemWithTitle:&*NSString::from_str(&desk.title())];
                self.desktops.push(uuid.clone());
            }
            let _: () =
                msg_send![self.spaces,addItemWithTitle:&*NSString::from_str(tr("Nunca mover"))];
            self.desktops.push(NEVER.into());
            if let Some(Some(uuid)) = selection {
                let index = if let Some(i) = self.desktops.iter().position(|u| u == &uuid) {
                    i + 1
                } else {
                    let _: () = msg_send![self.spaces,addItemWithTitle:&*NSString::from_str(tr("No disponible"))];
                    self.desktops.len() + 1
                };
                let _: () = msg_send![self.spaces,selectItemAtIndex:index as isize];
            }
        }
    }
}

/// Receiver for --check-background-activity only, with no production App.
pub(crate) fn observe_fixture(
    pid: i32,
    create: impl FnOnce() -> Result<u32, String>,
) -> Result<u32, String> {
    if WATCH.get() || APP.with_borrow(Option::is_some) {
        return Err("Se necesita un proceso aislado.".into());
    }
    let _observer =
        ax::observe_creation_for_check(pid).ok_or("No se pudo observar el proceso de prueba.")?;
    WATCH.set(true);
    let result = create();
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut matched = false;
    while let Ok(id) = result {
        let batch = INBOX.replace([const { None }; CAP]);
        for item in batch.into_iter().flatten() {
            if item.pid == pid && item.element.is_some_and(|e| ax::window_id(e.0) == Some(id)) {
                matched = true;
            }
        }
        if matched || Instant::now() >= deadline {
            break;
        }
        unsafe {
            let run: Obj = msg_send![class!(NSRunLoop), currentRunLoop];
            let date: Obj = msg_send![class!(NSDate),dateWithTimeIntervalSinceNow:0.01f64];
            let _: () = msg_send![run,runUntilDate:date];
        }
    }
    WATCH.set(false);
    let id = result?;
    if matched {
        Ok(id)
    } else {
        Err("AX no entregó la identidad de la ventana nueva.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rule_tracks_native_desktop_after_reordering_and_fails_closed() {
        for desks in [[("a", 5), ("b", 7)], [("b", 7), ("a", 5)]] {
            assert_eq!(resolve_rule("b", desks.into_iter()), Some(7));
        }
        assert_eq!(resolve_rule("b", [("a", 5), ("new", 7)].into_iter()), None);
        assert_eq!(resolve_rule("b", [("b", 5), ("b", 7)].into_iter()), None);
        assert_eq!(resolve_rule("", [("", 5)].into_iter()), None);
    }
    #[test]
    fn never_move_overrides_both_automatic_sources() {
        let rule = resolve_rule(NEVER, [(NEVER, 7)].into_iter());
        assert_eq!(
            choose(Some(rule).or(Some(Some(5))), true, || panic!(), || panic!()),
            None
        );
    }
    #[test]
    fn ambiguous_membership_is_never_an_origin() {
        assert_eq!(unanimous([].into_iter()), None);
        assert_eq!(unanimous([Some(8), Some(8)].into_iter()), Some(8));
        for other in [None, Some(12), Some(0)] {
            assert_eq!(unanimous([Some(8), other].into_iter()), None);
        }
    }
    #[test]
    fn frontmost_app_is_left_alone_unless_assigned() {
        assert_eq!(choose(None, false, || Some(7), || None), None);
        assert_eq!(choose(Some(Some(11)), false, || None, || None), Some(11));
        assert_eq!(choose(Some(None), true, || Some(7), || Some(9)), None);
        assert_eq!(choose(None, true, || Some(7), || Some(9)), Some(7));
        assert_eq!(choose(None, true, || None, || Some(9)), Some(9));
        assert_eq!(choose(None, false, || Some(8), || Some(9)), Some(9));
    }
    #[test]
    fn coalesces_launch_and_creation_without_conflating_processes() {
        let mut a = Activity::default();
        assert!(a.remember((3, 4)));
        assert!(!a.remember((3, 4)));
        assert!(a.remember((5, 4)));
        for i in 0..1000 {
            a.remember((5, i));
            a.enqueue(Notice {
                pid: 5,
                element: None,
                since: Instant::now(),
                retry: 0,
            });
        }
        assert_eq!(a.recent.len(), CAP);
        assert_eq!(a.pending.len(), CAP);
        a.suspend();
        assert!(a.pending.is_empty());
        a.enqueue(Notice {
            pid: 5,
            element: None,
            since: Instant::now() - MAX_AGE,
            retry: 0,
        });
        assert!(a.pending.is_empty());
    }
    #[test]
    fn activity_follows_space_id_and_clears_on_visit() {
        let mut a = Activity::default();
        a.marks.insert(71, vec![(1, 12)]);
        a.marks.insert(23, vec![(5, 9)]);
        assert_eq!(a.dot(0, &[2, 3]), 0);
        assert_eq!(a.dot(0, &[2, 71]), 1);
        assert_eq!(a.dot(71, &[71, 2]), 1);
        assert!(a.clear_visible(&[(12, 71), (15, 19)]));
        assert_eq!(a.dot(71, &[71, 2]), 0);
        assert_eq!(a.dot(23, &[23]), 1);
    }
}
