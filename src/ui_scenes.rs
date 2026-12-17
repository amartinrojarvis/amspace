//! Quick scene restoration and optional manual window assignment.
use super::*;
use crate::{
    i18n::tr,
    scene_library,
    tile_manager::scenes::{SceneApply, SceneContext, SceneReview, SceneWindow},
};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const SKIP_SLOT: isize = 1;
const FIRST_WINDOW: isize = 2;

pub(super) struct Restore {
    entry: scene_library::Entry,
    phase: RestorePhase,
}

enum RestorePhase {
    Settling {
        deadline: Instant,
        context: SceneContext,
    },
    Ask(SceneReview),
    Waiting(SceneReview, SceneLaunch),
    Applying {
        apply: Box<SceneApply>,
        partial: bool,
    },
}

// Only fixed stage labels; no scene names, document titles or window IDs.
fn scene_log(stage: &str, event: &str) {
    unsafe {
        libc::syslog(
            libc::LOG_NOTICE,
            c"scene restore: %.*s %.*s".as_ptr(),
            stage.len() as libc::c_int,
            stage.as_ptr(),
            event.len() as libc::c_int,
            event.as_ptr(),
        );
    }
}

fn scene_extras_changed() -> String {
    crate::tr_format!(
        "Han cambiado las ventanas que se minimizarán. Vuelve a revisar la escena.",
        "The windows to minimize have changed. Review the scene again."
    )
}

struct SceneLaunch {
    deadline: Instant,
    pending: Vec<PendingApp>,
    reserved: Vec<Option<SceneWindow>>,
    approved: Vec<Option<u32>>,
}

struct PendingApp {
    id: String,
    url: Retained<AnyObject>,
    deficit: usize,
    attempted: usize,
    quiet_until: Instant,
    starting: bool,
    response: Receiver<bool>,
}

impl PendingApp {
    fn quiet(&self) -> Duration {
        Duration::from_millis(if self.starting { 1500 } else { 650 })
    }

    fn request(
        id: String,
        url: Retained<AnyObject>,
        titles: &[Option<&str>],
        context: &SceneContext,
    ) -> Self {
        let (response, starting) = prepare_app(&id, &url, titles, context);
        let mut app = Self {
            id,
            url,
            response,
            starting,
            deficit: titles.len(),
            attempted: titles.len(),
            quiet_until: Instant::now(),
        };
        app.quiet_until += app.quiet();
        app
    }

    fn request_more(&mut self, titles: &[Option<&str>], context: &SceneContext) {
        let progressed = titles.len() < self.attempted;
        let (response, starting) = prepare_app(&self.id, &self.url, titles, context);
        self.response = response;
        self.starting = progressed && starting;
        self.attempted = titles.len();
        self.quiet_until = Instant::now() + self.quiet();
    }
}

fn missing_scene_windows<'a>(
    review: &'a SceneReview,
    choices: &[Option<u32>],
) -> HashMap<&'a str, Vec<Option<&'a str>>> {
    let mut needed = HashMap::<_, Vec<_>>::new();
    for (row, choice) in review.rows.iter().zip(choices) {
        if choice.is_none() {
            needed
                .entry(row.bundle.as_str())
                .or_default()
                .push(row.title.as_deref());
        }
    }
    needed
}

fn installed_app(id: &str) -> Option<Retained<AnyObject>> {
    unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        msg_send![workspace, URLForApplicationWithBundleIdentifier:&*NSString::from_str(id)]
    }
}

// Opening or unhiding an app can publish a burst of windows; allow it to
// stabilize before asking the app for a single additional window.
fn prepare_app(
    id: &str,
    url: &AnyObject,
    titles: &[Option<&str>],
    context: &SceneContext,
) -> (Receiver<bool>, bool) {
    if !context.is_current() {
        return (preparation_result(false), false);
    }
    let mut prepared = false;
    unsafe {
        let apps: Obj = msg_send![class!(NSRunningApplication),
            runningApplicationsWithBundleIdentifier:&*NSString::from_str(id)];
        let count: usize = msg_send![apps, count];
        if count == 0 {
            return (launch_app(url), true);
        }
        if count == 1 {
            let app: Obj = msg_send![apps, firstObject];
            let pid: i32 = msg_send![app, processIdentifier];
            let Some(inventory) = ax::window_inventory(pid) else {
                return (preparation_result(false), false);
            };
            let mut windows: Vec<_> = inventory.windows.into_iter().collect();
            windows.sort_unstable_by_key(|(id, _)| *id);
            let all_local =
                inventory.complete && windows.iter().all(|(id, w)| context.owns_element(*id, w.0));
            let local_windows = || {
                all_local
                    && crate::window_server::transition_windows().is_some_and(|compositor| {
                        compositor
                            .iter()
                            .filter(|w| w.pid == pid && w.layer == 0)
                            .all(|w| w.frame.is_some_and(|frame| context.owns_frame(w.id, frame)))
                    })
            };
            let hidden: bool = msg_send![app, isHidden];
            if hidden && !windows.is_empty() && local_windows() {
                prepared = context.is_current() && msg_send![app, unhide];
                return (preparation_result(prepared), prepared);
            }
            let can_request = all_local
                && !hidden
                && !crate::focus::secure_input()
                && !ax::focus_is_protected(pid);
            // New Window and reopen are app-wide requests, not display-targeted.
            // Don't issue either if it could recall a secondary window.
            let mut minimized: Vec<_> = windows
                .into_iter()
                .filter_map(|(id, window)| {
                    (ax::flag(window.0, "AXMinimized") && context.owns_element(id, window.0)).then(
                        || {
                            (
                                crate::tile_manager::scenes::scene_title(window.0),
                                id,
                                window,
                            )
                        },
                    )
                })
                .collect();
            let mut remaining = titles.to_vec();
            for exact in [true, false] {
                minimized.retain(|(title, id, window)| {
                    let matching = remaining
                        .iter()
                        .position(|saved| !title.is_empty() && *saved == Some(title.as_str()));
                    let Some(slot) = (if exact {
                        matching
                    } else {
                        (!remaining.is_empty()).then_some(0)
                    }) else {
                        return true;
                    };
                    if context.is_current()
                        && context.owns_element(*id, window.0)
                        && ax::restore_minimized_window(window.0, matching.is_some())
                    {
                        prepared = true;
                        remaining.swap_remove(slot);
                        false
                    } else {
                        true
                    }
                });
            }
            // Wait for deminiaturized windows to appear before asking for a
            // new one. A complete layout can sometimes reuse every live window.
            if !prepared
                && !remaining.is_empty()
                && can_request
                && context.is_current()
                && local_windows()
            {
                if ax::request_new_window(pid, || {
                    !crate::focus::secure_input() && context.is_current()
                }) {
                    return (preparation_result(true), false);
                }
                let current: Option<Retained<AnyObject>> = msg_send![app, bundleURL];
                if let Some(url) = current.filter(|_| local_windows() && context.is_current()) {
                    return (launch_app(&url), false);
                }
            }
        }
    }
    (preparation_result(prepared), false)
}

fn preparation_result(prepared: bool) -> Receiver<bool> {
    let (sender, receiver) = mpsc::channel();
    let _ = sender.send(prepared);
    receiver
}

fn launch_app(url: &AnyObject) -> Receiver<bool> {
    unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let config: Retained<AnyObject> =
            msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
        let _: () = msg_send![&config, setActivates:false];
        let _: () = msg_send![&config, setCreatesNewApplicationInstance:false];
        let (sender, receiver) = mpsc::channel();
        let completion = block2::RcBlock::new(move |app: Obj, error: Obj| {
            let _ = sender.send(!app.is_null() && error.is_null());
        });
        let _: () = msg_send![workspace, openApplicationAtURL: url,
            configuration: &*config, completionHandler: &*completion];
        receiver
    }
}

pub(super) extern "C-unwind" fn launch_progress(target: Obj, _: Sel, _: Obj) {
    let mut prompt = None;
    with_app_deferred(target, sel!(sceneLaunchProgress:), |app| {
        let Some(restore) = app.scene_restore.take() else {
            return;
        };
        if app.sleeping {
            app.scene_restore = Some(restore);
            return;
        }
        match restore.phase {
            RestorePhase::Settling { deadline, context } => {
                let defaults = Retained::as_ptr(&app.defaults) as Obj;
                let result = app.scene_access(defaults).and_then(|()| {
                    if !context.is_current() {
                        return Err(tr(
                            "La pantalla o el escritorio han cambiado. Vuelve a cargar la escena.",
                        )
                        .into());
                    }
                    if Instant::now() >= deadline {
                        return Err(tr("Espera a que termine el cambio de escritorio.").into());
                    }
                    if app.tile_manager.scene_waiting_for_space() {
                        app.queue_scene(
                            restore.entry,
                            RestorePhase::Settling { deadline, context },
                            0.125,
                        );
                        return Ok(());
                    }
                    app.begin_scene(defaults, restore.entry)
                });
                if let Err(message) = result {
                    app.scene_failed(&message);
                }
            }
            RestorePhase::Ask(origin) => {
                if origin.context().is_current() {
                    app.scene_prompt_open = true;
                    let choices = app.scene_choices(&restore.entry.id, &origin);
                    let reuse = choices.iter().flatten().count();
                    let counts = (reuse, choices.len() - reuse, origin.extra_count(&choices));
                    prompt = Some((restore.entry, origin, counts));
                } else {
                    app.scene_failed(tr(
                        "La pantalla o el escritorio han cambiado. Vuelve a cargar la escena.",
                    ));
                }
            }
            RestorePhase::Waiting(origin, launch) => {
                app.update_scene_launch(restore.entry, origin, launch);
            }
            RestorePhase::Applying { mut apply, partial } => {
                let defaults = Retained::as_ptr(&app.defaults) as Obj;
                let stage = apply.stage();
                match app.tile_manager.step_scene(defaults, &mut apply) {
                    Ok(Some(after)) => {
                        if apply.stage() != stage {
                            scene_log(apply.stage(), "entered");
                        }
                        app.queue_scene(
                            restore.entry,
                            RestorePhase::Applying { apply, partial },
                            after.as_secs_f64(),
                        );
                    }
                    Ok(None) => {
                        scene_log("verify", "completed");
                        if apply.reverting {
                            app.kick_tiling();
                            app.refresh_tile_controls();
                            app.show_notice(
                                &crate::tr_format!(
                                    "Organización anterior recuperada.",
                                    "Previous layout restored."
                                ),
                                crate::discovery::NoticeKind::Success,
                            );
                        } else {
                            app.tile_manager.remember_scene(restore.entry, apply);
                            app.scene_applied(partial);
                        }
                    }
                    Err(message) => {
                        scene_log(stage, "failed");
                        app.scene_failed(&message);
                    }
                }
            }
        }
    });
    let Some((entry, origin, (reuse, open, minimize))) = prompt else {
        return;
    };
    // The native modal runs its own loop. Do not hold the App borrow while it is up.
    let confirmed = unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let title = crate::tr_format!(
            "¿Cargar «{}» tal como se guardó?",
            "Load “{}” as saved?",
            entry.name
        );
        let warning = crate::tr_format!(
            "Solo se cambiará la pantalla principal. No se cerrará ninguna ventana.\n\nReutilizar: {} · Abrir o recuperar: {} · Minimizar: {}",
            "Only the main display will change. No windows will be closed.\n\nReuse: {} · Open or recover: {} · Minimize: {}",
            reuse,
            open,
            minimize
        );
        let _: () = msg_send![&alert, setMessageText:&*NSString::from_str(&title)];
        let _: () = msg_send![&alert, setInformativeText:&*NSString::from_str(&warning)];
        let _: Obj = msg_send![&alert, addButtonWithTitle:&*NSString::from_str(tr("Cargar"))];
        let cancel: Obj =
            msg_send![&alert, addButtonWithTitle:&*NSString::from_str(tr("Cancelar"))];
        let _: () = msg_send![cancel, setKeyEquivalent:&*NSString::from_str("\u{1b}")];
        let panel: Obj = msg_send![&alert, window];
        let _: () = msg_send![panel, setCollectionBehavior:SETTINGS_COLLECTION_BEHAVIOR];
        let response: isize = msg_send![&alert, runModal];
        response == 1000
    };
    with_app(|app| {
        app.scene_prompt_open = false;
        if confirmed {
            app.confirm_scene(entry, &origin);
        }
    });
}

pub(super) struct Panel {
    pub(super) window: Retained<AnyObject>,
    name: Obj,
    library: Obj,
    delete: Obj,
    scroll: Obj,
    status: Obj,
    apply: Obj,
    load: Obj,
    variant: Obj,
    shortcut: Obj,
    entries: Vec<scene_library::Entry>,
    captured_windows: HashMap<String, (scene_library::Profile, Vec<SceneWindow>)>,
    review: Option<SceneReview>,
    controls: Vec<Obj>,
    confirming: bool,
}

fn remembered_slots(
    review: &SceneReview,
    remembered: Option<&[SceneWindow]>,
) -> Vec<Option<usize>> {
    let mut used = HashSet::new();
    review
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let window = remembered?.get(index)?;
            row.candidates
                .iter()
                .position(|c| window.matches(c) && used.insert(c.id))
        })
        .collect()
}

pub(crate) fn quick_choices(
    review: &SceneReview,
    remembered: Option<&[SceneWindow]>,
) -> Vec<Option<u32>> {
    assign_choices(review, remembered_slots(review, remembered))
}

fn assign_choices(review: &SceneReview, mut choices: Vec<Option<usize>>) -> Vec<Option<u32>> {
    let mut owners: HashMap<_, _> = review
        .rows
        .iter()
        .zip(&choices)
        .enumerate()
        .filter_map(|(i, (row, choice))| choice.map(|c| (row.candidates[c].id, i)))
        .collect();
    let fixed: Vec<_> = choices.iter().map(Option::is_some).collect();
    let ranked: Vec<Vec<usize>> = review
        .rows
        .iter()
        .map(|row| {
            let mut ranked: Vec<_> = (0..row.candidates.len()).collect();
            ranked.sort_unstable_by(|&a, &b| {
                let title = row.title.as_deref().filter(|t| !t.is_empty());
                let priority = |i: usize| {
                    (
                        title != Some(row.candidates[i].title.as_str()),
                        i >= row.local_candidates,
                    )
                };
                priority(a)
                    .cmp(&priority(b))
                    .then_with(|| {
                        row.frame.map_or(std::cmp::Ordering::Equal, |frame| {
                            frame_distance(frame, row.candidates[a].frame)
                                .total_cmp(&frame_distance(frame, row.candidates[b].frame))
                        })
                    })
                    .then_with(|| a.cmp(&b))
            });
            ranked
        })
        .collect();
    let mut order: Vec<_> = (0..review.rows.len()).filter(|&i| !fixed[i]).collect();
    order.sort_by_key(|&i| ranked[i].len());
    for exact in [true, false] {
        for &i in &order {
            if choices[i].is_some() {
                continue;
            }
            let row = &review.rows[i];
            let title = row.title.as_deref().filter(|t| !t.is_empty());
            if let Some(&index) = ranked[i].iter().find(|&&j| {
                let c = &row.candidates[j];
                (!exact || title == Some(c.title.as_str())) && !owners.contains_key(&c.id)
            }) {
                choices[i] = Some(index);
                owners.insert(row.candidates[index].id, i);
            }
        }
    }
    // An exact title may have taken the only window compatible with a different
    // slot. Reassign only when a complete allocation needs it, never by title
    // across bundles or by displacing a live identity that was already reserved.
    let mut assignment = SceneAssignment {
        review,
        ranked: &ranked,
        fixed: &fixed,
        choices: &mut choices,
        owners,
        visited: HashSet::new(),
    };
    for i in order {
        if assignment.choices[i].is_none() {
            assignment.visited.clear();
            assignment.claim(i);
        }
    }
    review
        .rows
        .iter()
        .zip(choices)
        .map(|(row, choice)| choice.map(|i| row.candidates[i].id))
        .collect()
}

struct SceneAssignment<'a> {
    review: &'a SceneReview,
    ranked: &'a [Vec<usize>],
    fixed: &'a [bool],
    choices: &'a mut [Option<usize>],
    owners: HashMap<u32, usize>,
    visited: HashSet<u32>,
}

impl SceneAssignment<'_> {
    fn claim(&mut self, row: usize) -> bool {
        for &index in &self.ranked[row] {
            let id = self.review.rows[row].candidates[index].id;
            if self.visited.insert(id)
                && self
                    .owners
                    .get(&id)
                    .copied()
                    .is_none_or(|other| !self.fixed[other] && self.claim(other))
            {
                self.owners.insert(id, row);
                self.choices[row] = Some(index);
                return true;
            }
        }
        false
    }
}

fn frame_distance(a: NSRect, b: NSRect) -> f64 {
    (a.origin.x - b.origin.x).abs()
        + (a.origin.y - b.origin.y).abs()
        + (a.size.width - b.size.width).abs()
        + (a.size.height - b.size.height).abs()
}

/// One normalized rectangle per ordinal slot, in the same order as the saved bundles.
fn slot_previews(review: &SceneReview) -> Vec<NSRect> {
    let mut slots = Vec::new();
    for display in &review.displays {
        let base = slots.len();
        slots.resize(base + display.bundles.len(), NSRect::ZERO);
        if let Some(g) = &display.geometry {
            for (slot, r) in slots[base..].iter_mut().zip(&g.frames) {
                *slot = rect(
                    (r.origin.x - g.area.origin.x) / g.area.size.width,
                    1. - (r.origin.y - g.area.origin.y + r.size.height) / g.area.size.height,
                    r.size.width / g.area.size.width,
                    r.size.height / g.area.size.height,
                );
            }
            continue;
        }
        if let Some(desktop) = scene_library::ordinal_desktop(display) {
            for (id, r) in desktop.frames(rect(0., 0., 1200., 800.), 0.) {
                slots[base + id as usize - 1] = rect(
                    r.origin.x / 1200.,
                    1. - (r.origin.y + r.size.height) / 800.,
                    r.size.width / 1200.,
                    r.size.height / 800.,
                );
            }
        }
    }
    slots
}

unsafe fn slot_preview(root: Obj, y: f64, slot: NSRect, available: bool) {
    unsafe {
        let view = alloc_view(class!(NSView), rect(9., y + 6., 52., 34.));
        let pane = alloc_view(
            class!(NSView),
            rect(
                2. + slot.origin.x * 48.,
                2. + slot.origin.y * 30.,
                (slot.size.width * 48.).max(1.),
                (slot.size.height * 30.).max(1.),
            ),
        );
        let surface: Obj = msg_send![class!(NSColor), quaternaryLabelColor];
        let ink: Obj = if available {
            msg_send![class!(NSColor), controlAccentColor]
        } else {
            msg_send![class!(NSColor), tertiaryLabelColor]
        };
        for (v, c, r) in [(&view, surface, 4.), (&pane, ink, 2.)] {
            let _: () = msg_send![&**v, setWantsLayer:true];
            let layer: Obj = msg_send![&**v, layer];
            let cg: *const CgColor = msg_send![c, CGColor];
            let _: () = msg_send![layer, setBackgroundColor:cg];
            let _: () = msg_send![layer, setCornerRadius:r];
            let _: () = msg_send![layer, setMasksToBounds:true];
        }
        let _: () = msg_send![&view, addSubview:&*pane];
        let _: () = msg_send![root, addSubview:&*view];
    }
}

pub(super) extern "C-unwind" fn will_close(_: Obj, _: Sel, notice: Obj) {
    let closed: Obj = unsafe { msg_send![notice, object] };
    unsafe { settings_colors::dismiss(closed) };
    with_app(|app| {
        if let Some(panel) = app
            .scenes
            .as_mut()
            .filter(|p| ptr::eq(Retained::as_ptr(&p.window), closed))
        {
            panel.review = None;
            panel.controls.clear();
            unsafe {
                let _: () = msg_send![panel.scroll, setDocumentView:ptr::null::<AnyObject>()];
            }
        }
    });
}

impl Panel {
    fn new(target: Obj) -> Self {
        unsafe {
            let window = window(rect(0., 0., 620., 478.), 3 | SETTINGS_NONACTIVATING);
            let _: () = msg_send![&window, setCollectionBehavior:SETTINGS_COLLECTION_BEHAVIOR];
            let _: () = msg_send![&window, setDelegate:target];
            let root: Obj = msg_send![&window, contentView];
            let title = tr("Escenas de trabajo");
            let _: () = msg_send![&window, setTitle:&*NSString::from_str(title)];
            label(root, rect(20., 428., 580., 30.), title, 23., 0.55, false);
            label(
                root,
                rect(21., 402., 578., 23.),
                &crate::tr_format!(
                    "Guarda la distribución de la pantalla principal. Las demás no cambian.",
                    "Save the layout of the main display. Other displays are not changed."
                ),
                13.,
                0.,
                true,
            );
            let name = alloc_view(class!(NSTextField), rect(20., 365., 395., 26.));
            let placeholder = NSString::from_str(tr("Nombre de la nueva escena"));
            let _: () = msg_send![&name, setPlaceholderString:&*placeholder];
            let _: () = msg_send![&name, setAccessibilityLabel:&*placeholder];
            let _: () = msg_send![&name, setTarget:target];
            let _: () = msg_send![&name, setAction:sel!(change:)];
            let _: () = msg_send![&name, setTag:131isize];
            let _: () = msg_send![root, addSubview:&*name];
            button(
                root,
                rect(421., 362., 179., 31.),
                tr("Guardar escena actual"),
                target,
                131,
            );
            let library = popup(root, rect(17., 315., 296., 28.), &[], target, 132);
            let _: () = msg_send![library, setAccessibilityLabel:&*NSString::from_str(tr("Escenas guardadas"))];
            let load = button(root, rect(311., 314., 92., 30.), tr("Cargar"), target, 138);
            button(
                root,
                rect(401., 314., 100., 30.),
                tr("Revisar"),
                target,
                134,
            );
            let delete = button(
                root,
                rect(497., 314., 105., 30.),
                tr("Eliminar"),
                target,
                133,
            );
            let variant = button(
                root,
                rect(18., 278., 210., 30.),
                &crate::tr_format!("Guardar variante actual", "Save current variant"),
                target,
                137,
            );
            let scroll = alloc_view(class!(NSScrollView), rect(20., 112., 580., 160.));
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setBorderType:1usize];
            let _: () = msg_send![root, addSubview:&*scroll];
            let status = wrapping_label(root, rect(20., 9., 385., 90.), "", 12.);
            let shortcut = button(
                root,
                rect(438., 65., 163., 30.),
                &crate::tr_format!("Atajo de escena…", "Scene shortcut…"),
                target,
                139,
            );
            let apply = button(
                root,
                rect(438., 27., 163., 32.),
                tr("Aplicar escena"),
                target,
                135,
            );
            let _: () = msg_send![&window, center];
            Self {
                window,
                name: Retained::as_ptr(&name) as Obj,
                library,
                delete,
                scroll: Retained::as_ptr(&scroll) as Obj,
                status,
                apply,
                load,
                variant,
                shortcut,
                entries: Vec::new(),
                captured_windows: HashMap::new(),
                review: None,
                controls: Vec::new(),
                confirming: false,
            }
        }
    }

    fn selected(&self) -> Option<&scene_library::Entry> {
        let index: isize = unsafe { msg_send![self.library, indexOfSelectedItem] };
        self.entries.get(usize::try_from(index).ok()?)
    }
    fn reload(&mut self, defaults: Obj, id: Option<&str>) {
        self.entries = scene_library::entries(defaults);
        unsafe {
            let _: () = msg_send![self.library, removeAllItems];
            for (i, entry) in self.entries.iter().enumerate() {
                let _: () =
                    msg_send![self.library, addItemWithTitle:&*NSString::from_str(&entry.name)];
                if Some(entry.id.as_str()) == id {
                    let _: () = msg_send![self.library, selectItemAtIndex:i as isize];
                }
            }
            let _: () = msg_send![self.delete, setEnabled:!self.entries.is_empty()];
            let _: () = msg_send![self.load, setEnabled:!self.entries.is_empty()];
            let _: () = msg_send![self.variant, setEnabled:!self.entries.is_empty()];
            let _: () = msg_send![self.shortcut, setEnabled:!self.entries.is_empty()];
        }
        self.refresh_scene_shortcut(defaults);
    }

    fn refresh_scene_shortcut(&self, defaults: Obj) {
        let title = self
            .selected()
            .and_then(|entry| crate::shortcuts::scene::binding(defaults, &entry.id))
            .map_or_else(
                || crate::tr_format!("Atajo de escena…", "Scene shortcut…"),
                |b| {
                    format!(
                        "{} {}…",
                        crate::tile_hotkey::MODIFIERS[b.mods].0,
                        crate::tile_hotkey::KEYS[b.key].0
                    )
                },
            );
        unsafe {
            let _: () = msg_send![self.shortcut, setTitle:&*NSString::from_str(&title)];
        }
    }

    fn save_scene(
        &mut self,
        defaults: Obj,
        manager: &mut crate::tile_manager::Manager,
    ) -> Result<(), String> {
        let value: Retained<NSString> = unsafe { msg_send![self.name, stringValue] };
        let scene = manager.capture_scene(defaults)?;
        let id = scene_library::save_profile(
            defaults,
            &value.to_string(),
            &scene.displays,
            scene.profile,
        )?;
        self.captured_windows
            .insert(id.clone(), (scene.profile, scene.windows));
        self.reload(defaults, Some(&id));
        unsafe {
            text(self.name, "");
            text(
                self.status,
                tr("Escena guardada. Está disponible en el selector de plantillas."),
            );
        }
        Ok(())
    }
    fn save_current_variant(
        &mut self,
        defaults: Obj,
        manager: &mut crate::tile_manager::Manager,
    ) -> Result<(), String> {
        let entry = self
            .selected()
            .ok_or(tr("Esta escena ya no está guardada. Elige otra."))?;
        let capture = manager.capture_scene(defaults)?;
        scene_library::save_variant(
            defaults,
            &entry.id,
            &entry.name,
            &capture.displays,
            capture.profile,
        )?;
        let id = entry.id.clone();
        self.captured_windows
            .insert(id.clone(), (capture.profile, capture.windows));
        self.reload(defaults, Some(&id));
        unsafe {
            text(
                self.status,
                &crate::tr_format!(
                    "Variante guardada: {}. Se conserva el atajo de la escena.",
                    "Variant saved: {}. The scene shortcut is unchanged.",
                    capture.profile.label()
                ),
            );
        }
        Ok(())
    }
    fn remembered(&self, id: &str, review: &SceneReview) -> Option<&[SceneWindow]> {
        let (profile, windows) = self.captured_windows.get(id)?;
        (Some(*profile) == scene_library::Profile::for_count(review.context().physical_screens()))
            .then_some(windows)
    }
    fn reset_delete(&mut self) {
        self.confirming = false;
        unsafe {
            let _: () = msg_send![self.delete, setTitle:&*NSString::from_str(tr("Eliminar"))];
        }
    }
    fn populate(&mut self, review: Option<SceneReview>, target: Obj) {
        self.review = review;
        self.controls.clear();
        self.reset_delete();
        unsafe {
            let count = self.review.as_ref().map_or(0, |r| r.rows.len());
            let height = (count as f64 * 53. + 12.).max(208.);
            let doc = alloc_view(class!(NSView), rect(0., 0., 556., height));
            let root = Retained::as_ptr(&doc) as Obj;
            if let Some(review) = &self.review {
                let slots = slot_previews(review);
                let remembered = self
                    .selected()
                    .and_then(|entry| self.remembered(&entry.id, review));
                let preferred = quick_choices(review, remembered);
                let remembered = remembered_slots(review, remembered);
                let selected: Vec<_> = review
                    .rows
                    .iter()
                    .zip(preferred)
                    .zip(remembered)
                    .map(|((row, id), live)| {
                        if row.title.is_none() {
                            live
                        } else {
                            row.candidates
                                .iter()
                                .position(|candidate| Some(candidate.id) == id)
                        }
                    })
                    .collect();
                let reserved: HashSet<_> = review
                    .rows
                    .iter()
                    .zip(&selected)
                    .filter_map(|(row, choice)| choice.map(|i| row.candidates[i].id))
                    .collect();
                let mut occurrences = HashMap::new();
                for (row, choice) in review.rows.iter().zip(&selected) {
                    if choice.is_none() {
                        for candidate in row.candidates.iter().filter(|c| !reserved.contains(&c.id))
                        {
                            *occurrences.entry(candidate.id).or_insert(0usize) += 1;
                        }
                    }
                }
                for (index, row) in review.rows.iter().enumerate() {
                    let y = height - 52. - index as f64 * 53.;
                    if let Some(slot) = slots.get(index) {
                        slot_preview(root, y, *slot, row.available);
                    }
                    let heading = format!("{} · {}", row.slot, row.display);
                    label(
                        root,
                        rect(70., y + 23., 164., 19.),
                        &heading,
                        13.,
                        0.45,
                        false,
                    );
                    let app = label(
                        root,
                        rect(70., y + 3., 164., 19.),
                        row.candidates
                            .first()
                            .and_then(|c| c.app_name.as_deref())
                            .unwrap_or(&row.bundle),
                        11.,
                        0.,
                        true,
                    );
                    let _: () = msg_send![app, setLineBreakMode:4isize];
                    let _: () = msg_send![app, setToolTip:&*NSString::from_str(&row.bundle)];
                    let first = if !row.available {
                        tr("Pantalla sin mosaico disponible")
                    } else if row.candidates.is_empty() {
                        tr("Sin ventana compatible")
                    } else {
                        tr("Elige una ventana…")
                    };
                    let items = [first, tr("Omitir puesto")];
                    let items = if row.candidates.is_empty() {
                        &items[..1]
                    } else {
                        &items[..]
                    };
                    let menu = popup(root, rect(236., y + 6., 315., 29.), items, target, 136);
                    let _: () = msg_send![menu, setAccessibilityLabel:&*NSString::from_str(&format!("{heading} · {}",row.bundle))];
                    let native_menu: Obj = msg_send![menu, menu];
                    for candidate in &row.candidates {
                        // NSMenuItem, not addItemWithTitle:, preserves equal window titles.
                        let item: Retained<AnyObject> = msg_send![class!(NSMenuItem), new];
                        let _: () =
                            msg_send![&item,setTitle:&*NSString::from_str(&candidate.label)];
                        let _: () = msg_send![native_menu,addItem:&*item];
                    }
                    let choice = selected[index].or_else(|| {
                        if row.title.is_some() {
                            return None;
                        }
                        let mut unmatched = row
                            .candidates
                            .iter()
                            .enumerate()
                            .filter(|(_, c)| !reserved.contains(&c.id));
                        let (choice, candidate) = unmatched.next()?;
                        (unmatched.next().is_none() && occurrences.get(&candidate.id) == Some(&1))
                            .then_some(choice)
                    });
                    if let Some(choice) = choice {
                        let _: () =
                            msg_send![menu, selectItemAtIndex:FIRST_WINDOW + choice as isize];
                    }
                    let _: () =
                        msg_send![menu, setEnabled:row.available && !row.candidates.is_empty()];
                    self.controls.push(menu);
                }
            } else {
                label(
                    root,
                    rect(14., height - 40., 525., 26.),
                    tr("La revisión de ventanas aparecerá aquí."),
                    14.,
                    0.,
                    true,
                );
            }
            let _: () = msg_send![self.scroll, setDocumentView:&*doc];
            let _: () = msg_send![&doc, scrollPoint:NSPoint::new(0.,height)];
        }
        self.update_status();
    }
    fn choices(&self) -> Option<Vec<Option<u32>>> {
        let review = self.review.as_ref()?;
        let mut seen = HashSet::new();
        let mut choices = Vec::with_capacity(review.rows.len());
        for (row, menu) in review.rows.iter().zip(&self.controls) {
            if !row.available || row.candidates.is_empty() {
                choices.push(None);
                continue;
            }
            let index: isize = unsafe { msg_send![*menu, indexOfSelectedItem] };
            if index == SKIP_SLOT {
                choices.push(None);
                continue;
            }
            let candidate = row
                .candidates
                .get(usize::try_from(index - FIRST_WINDOW).ok()?)?;
            if !seen.insert(candidate.id) {
                return None;
            }
            choices.push(Some(candidate.id));
        }
        (!seen.is_empty() || review.has_empty_destination()).then_some(choices)
    }
    fn update_status(&self) {
        let choices = self.choices();
        let ready = choices.is_some();
        let message: std::borrow::Cow<'_, str> = if self.entries.is_empty() {
            tr("Guarda una escena para empezar.").into()
        } else if self.review.is_none() {
            tr("Selecciona una escena para cargarla o pulsa Revisar para elegir ventanas.").into()
        } else if let Some(choices) = choices {
            let count = choices.iter().flatten().count();
            crate::tr_format!(
                "Se recolocarán {} de {} ventanas y se minimizarán {} sobrantes, sin cerrarlas. No se abrirán apps.",
                "{} of {} windows will move and {} extra windows will be minimized, not closed. No apps will open.",
                count,
                choices.len(),
                self.review.as_ref().unwrap().extra_count(&choices)
            ).into()
        } else if self
            .review
            .as_ref()
            .is_some_and(|review| review.rows.iter().all(|row| row.candidates.is_empty()))
        {
            tr("No hay ventanas compatibles en los mosaicos visibles.").into()
        } else {
            tr("Asigna ventanas distintas u omite los puestos que no puedas completar.").into()
        };
        unsafe {
            let _: () = msg_send![self.apply,setEnabled:ready];
            text(self.status, &message);
        }
    }
}

impl App {
    pub(super) fn undo_organization(&mut self) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let result = self.scene_access(defaults).and_then(|()| {
            if !ax::trusted()
                || self.scene_restore.is_some()
                || self.scene_prompt_open
                || self.layout_picker.is_some()
                || self.tile_manager.gesture_captured()
                || focus::secure_input()
                || geometry_barrier_pending()
                || input_boundary_pending()
            {
                return Err(crate::tr_format!(
                    "No se puede deshacer durante otra operación.",
                    "Finish the current operation before undoing."
                ));
            }
            if let Some((entry, apply)) = self.tile_manager.start_scene_undo()? {
                self.queue_scene(
                    entry,
                    RestorePhase::Applying {
                        apply,
                        partial: false,
                    },
                    0.,
                );
            } else {
                self.tile_manager.undo_model(defaults)?;
                self.kick_tiling();
                self.show_notice(
                    &crate::tr_format!(
                        "Aplicando la organización anterior…",
                        "Applying the previous layout…"
                    ),
                    crate::discovery::NoticeKind::Info,
                );
            }
            Ok(())
        });
        if let Err(message) = result {
            self.show_notice(&message, crate::discovery::NoticeKind::Info);
        }
    }
    fn scene_access(&self, defaults: Obj) -> Result<(), String> {
        if self.sleeping
            || self.tiling_paused
            || crate::desktop_mode::active()
            || self.transfer.is_some()
            || self.switching.is_some()
            || crate::tile_manager::pref(defaults, "tile.enabled") == 0
        {
            return Err(tr("Activa el mosaico y espera a que termine la transición.").into());
        }
        Ok(())
    }

    pub(super) fn scene_owns_geometry(&self) -> bool {
        self.scene_restore.as_ref().is_some_and(|restore| {
            matches!(
                restore.phase,
                RestorePhase::Waiting(..) | RestorePhase::Applying { .. }
            )
        })
    }

    pub(super) fn wake_scene(&self) {
        if !self.sleeping
            && self.scene_restore.as_ref().is_some_and(|r| {
                matches!(
                    r.phase,
                    RestorePhase::Waiting(..) | RestorePhase::Applying { .. }
                )
            })
        {
            schedule_app_callback(
                Retained::as_ptr(&self.target) as Obj,
                sel!(sceneLaunchProgress:),
                0.,
            );
        }
    }

    pub(super) fn cancel_scene(&mut self, reason: &str) {
        if let Some(Restore {
            phase: RestorePhase::Applying { apply, .. },
            ..
        }) = &mut self.scene_restore
        {
            apply.cancel(reason.to_owned());
            scene_log("rollback", "requested");
            self.wake_scene();
        } else if self.scene_restore.take().is_some() {
            scene_log("preparation", "cancelled");
            self.kick_tiling();
        }
    }

    pub(super) fn restore_scene(&mut self, id: &str) {
        if self.scene_prompt_open || self.scene_owns_geometry() {
            return;
        }
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let result = (|| {
            self.scene_access(defaults)?;
            let entry = scene_library::entry(defaults, id)
                .ok_or_else(|| tr("Esta escena ya no está guardada. Elige otra.").to_owned())?;
            if self.scene_restore.take().is_some() {
                self.kick_tiling();
            }
            if self.tile_manager.scene_waiting_for_space() {
                self.queue_scene(
                    entry,
                    RestorePhase::Settling {
                        deadline: Instant::now() + Duration::from_secs(3),
                        context: SceneContext::read()?,
                    },
                    0.125,
                );
                return Ok(());
            }
            self.begin_scene(defaults, entry)
        })();
        if let Err(message) = result {
            self.show_notice(&message, crate::discovery::NoticeKind::Error);
        }
    }

    fn begin_scene(&mut self, defaults: Obj, entry: scene_library::Entry) -> Result<(), String> {
        let review = self.tile_manager.review_entry(defaults, &entry)?;
        if review.has_unavailable_destinations() {
            return Err(tr("Hay pantallas de la escena que no están disponibles.").into());
        }
        self.queue_scene(entry, RestorePhase::Ask(review), 0.);
        Ok(())
    }

    fn confirm_scene(&mut self, entry: scene_library::Entry, origin: &SceneReview) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let result = (|| -> Result<(), String> {
            let fresh = self.scene_after_wait(defaults, &entry, origin)?;
            let choices = self.scene_choices(&entry.id, &fresh);
            if fresh.adds_extras(&choices, origin, &self.scene_choices(&entry.id, origin)) {
                return Err(scene_extras_changed());
            }
            self.resume_scene(entry, fresh);
            Ok(())
        })();
        if let Err(message) = result {
            self.scene_failed(&message);
        }
    }

    fn scene_failed(&mut self, message: &str) {
        self.kick_tiling();
        self.update_tile_timer();
        self.show_notice(message, crate::discovery::NoticeKind::Error);
        if let Some(panel) = &self.scenes {
            unsafe { text(panel.status, message) };
        }
    }

    fn queue_scene(&mut self, entry: scene_library::Entry, phase: RestorePhase, delay: f64) {
        self.scene_restore = Some(Restore { entry, phase });
        schedule_app_callback(
            Retained::as_ptr(&self.target) as Obj,
            sel!(sceneLaunchProgress:),
            delay,
        );
    }

    fn scene_after_wait(
        &mut self,
        defaults: Obj,
        entry: &scene_library::Entry,
        origin: &SceneReview,
    ) -> Result<SceneReview, String> {
        self.scene_access(defaults)?;
        let review = self.tile_manager.review_entry(defaults, entry)?;
        if !origin.same_destinations(&review) {
            return Err(
                tr("La pantalla o el escritorio han cambiado. Vuelve a cargar la escena.").into(),
            );
        }
        Ok(review)
    }

    fn resume_scene(&mut self, entry: scene_library::Entry, review: SceneReview) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let choices = self.scene_choices(&entry.id, &review);
        let needed = missing_scene_windows(&review, &choices);
        if !needed.is_empty() {
            let mut apps = Vec::with_capacity(needed.len());
            for (id, titles) in needed {
                let Some(url) = installed_app(id) else {
                    self.scene_failed(&crate::tr_format!(
                        "No se cargó la escena: falta la aplicación {}.",
                        "The scene wasn’t loaded: {} isn’t installed.",
                        id
                    ));
                    return;
                };
                apps.push((id.to_owned(), url, titles));
            }
            let reserved = review
                .rows
                .iter()
                .zip(&choices)
                .map(|(row, id)| {
                    row.candidates
                        .iter()
                        .find(|candidate| Some(candidate.id) == *id)
                        .map(|candidate| candidate.live_identity())
                })
                .collect();
            scene_log("launch", "entered");
            let pending = apps
                .into_iter()
                .map(|(id, url, titles)| PendingApp::request(id, url, &titles, review.context()))
                .collect();
            self.tile_manager.invalidate();
            self.show_notice(
                tr("Abriendo aplicaciones y esperando sus ventanas…"),
                crate::discovery::NoticeKind::Work,
            );
            self.queue_scene(
                entry,
                RestorePhase::Waiting(
                    review,
                    SceneLaunch {
                        deadline: Instant::now() + Duration::from_secs(15),
                        pending,
                        reserved,
                        approved: choices,
                    },
                ),
                0.25,
            );
            self.update_tile_timer();
            return;
        }
        if let Err(message) = self.start_scene_apply(defaults, entry, &review, choices) {
            self.scene_failed(&message);
        }
    }

    fn update_scene_launch(
        &mut self,
        entry: scene_library::Entry,
        origin: SceneReview,
        mut launch: SceneLaunch,
    ) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let review = match self.scene_after_wait(defaults, &entry, &origin) {
            Ok(review) => review,
            Err(message) => {
                self.kick_tiling();
                self.scene_failed(&message);
                return;
            }
        };
        let reserved = review
            .rows
            .iter()
            .zip(&launch.reserved)
            .map(|(row, window)| {
                row.candidates.iter().position(|candidate| {
                    window
                        .as_ref()
                        .is_some_and(|window| window.matches(candidate))
                })
            })
            .collect::<Vec<_>>();
        if launch
            .reserved
            .iter()
            .zip(&reserved)
            .any(|(before, now)| before.is_some() && now.is_none())
        {
            self.kick_tiling();
            self.scene_failed(&crate::tr_format!(
                "No se cargó la escena: cambió una de sus ventanas. Vuelve a intentarlo.",
                "The scene wasn’t loaded: one of its windows changed. Try again."
            ));
            return;
        }
        let choices = assign_choices(&review, reserved);
        let needed = missing_scene_windows(&review, &choices);
        let now = Instant::now();
        if now < launch.deadline {
            for pending in &mut launch.pending {
                let titles = needed
                    .get(pending.id.as_str())
                    .map_or(&[][..], Vec::as_slice);
                if pending.deficit != titles.len() {
                    pending.deficit = titles.len();
                    pending.quiet_until = now + pending.quiet();
                }
                // At most one command for an unchanged deficit. After a cold
                // start, a launch with no windows is allowed one targeted try.
                if !titles.is_empty()
                    && now >= pending.quiet_until
                    && (pending.deficit < pending.attempted
                        || (pending.starting && pending.response.try_recv() == Ok(true)))
                {
                    pending.request_more(titles, review.context());
                }
            }
            if !needed.is_empty() || launch.pending.iter().any(|app| now < app.quiet_until) {
                self.queue_scene(entry, RestorePhase::Waiting(origin, launch), 0.25);
                return;
            }
        }
        self.kick_tiling();
        if !needed.is_empty() {
            let mut missing: Vec<_> = needed
                .into_iter()
                .map(|(bundle, titles)| format!("{bundle} (×{})", titles.len()))
                .collect();
            missing.sort_unstable();
            let missing = missing.join(", ");
            self.scene_failed(&crate::tr_format!(
                "No se completó la escena. Faltan ventanas: {missing}. No se han minimizado las sobrantes.",
                "Scene incomplete. Missing windows: {missing}. Extra windows were not minimized."
            ));
            return;
        }
        if review.adds_extras(&choices, &origin, &launch.approved) {
            self.scene_failed(&scene_extras_changed());
            return;
        }
        if let Err(message) = self.start_scene_apply(defaults, entry, &review, choices) {
            self.scene_failed(&message);
        }
    }

    fn scene_choices(&self, id: &str, review: &SceneReview) -> Vec<Option<u32>> {
        let remembered = self
            .scenes
            .as_ref()
            .and_then(|panel| panel.remembered(id, review));
        quick_choices(review, remembered)
    }

    fn start_scene_apply(
        &mut self,
        defaults: Obj,
        entry: scene_library::Entry,
        review: &SceneReview,
        choices: Vec<Option<u32>>,
    ) -> Result<(), String> {
        let partial = choices.iter().any(Option::is_none);
        let apply = self
            .tile_manager
            .prepare_scene(defaults, review, &choices)
            .inspect_err(|_| scene_log("preflight", "failed"))?;
        scene_log(apply.stage(), "entered");
        self.queue_scene(
            entry,
            RestorePhase::Applying {
                apply: Box::new(apply),
                partial,
            },
            0.,
        );
        self.update_tile_timer();
        Ok(())
    }

    fn scene_applied(&mut self, partial: bool) {
        self.kick_tiling();
        self.refresh_tile_controls();
        let message = if partial {
            tr("Escena aplicada con puestos omitidos.")
        } else {
            tr("Escena aplicada.")
        };
        if !self
            .scenes
            .as_ref()
            .is_some_and(|panel| unsafe { msg_send![&*panel.window, isVisible] })
        {
            self.show_notice(
                message,
                if partial {
                    crate::discovery::NoticeKind::Info
                } else {
                    crate::discovery::NoticeKind::Success
                },
            );
        }
        if let Some(panel) = &mut self.scenes {
            let target = Retained::as_ptr(&self.target) as Obj;
            panel.populate(None, target);
            unsafe { text(panel.status, message) };
        }
    }

    fn remove_scene_shortcut(&mut self, id: &str) {
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        if crate::shortcuts::scene::remove(defaults, id) {
            self.configure_shortcuts();
        }
    }

    fn edit_scene_shortcut(&self, id: &str) {
        use crate::tile_hotkey::{KEYS, MODIFIERS};
        let (Some(panel), Some(entry)) = (
            self.scenes.as_ref(),
            scene_library::entry(Retained::as_ptr(&self.defaults) as Obj, id),
        ) else {
            return;
        };
        unsafe {
            let attached: Obj = msg_send![&panel.window, attachedSheet];
            if !attached.is_null() {
                return;
            }
            let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
            let _: () = msg_send![&alert, setMessageText:&*NSString::from_str(
                &crate::tr_format!("Atajo para «{}»", "Shortcut for “{}”", entry.name)
            )];
            let _: () = msg_send![&alert, setInformativeText:&*NSString::from_str(
                &crate::tr_format!("El atajo abre la confirmación antes de cambiar el escritorio.",
                    "The shortcut asks for confirmation before changing the desktop.")
            )];
            let accessory = alloc_view(class!(NSView), rect(0., 0., 340., 58.));
            let root = Retained::as_ptr(&accessory) as Obj;
            let mods_caption = crate::tr_format!("Modificadores", "Modifiers");
            let key_caption = crate::tr_format!("Tecla", "Key");
            label(
                root,
                rect(2., 33., 197., 20.),
                &mods_caption,
                12.,
                0.,
                false,
            );
            label(
                root,
                rect(207., 33., 124., 20.),
                &key_caption,
                12.,
                0.,
                false,
            );
            let mods = popup(
                root,
                rect(0., 1., 198., 28.),
                &MODIFIERS.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
                ptr::null_mut(),
                0,
            );
            let key = popup(
                root,
                rect(204., 1., 129., 28.),
                &KEYS.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
                ptr::null_mut(),
                0,
            );
            let _: () = msg_send![mods, setAccessibilityLabel:&*NSString::from_str(&mods_caption)];
            let _: () = msg_send![key, setAccessibilityLabel:&*NSString::from_str(&key_caption)];
            let defaults = Retained::as_ptr(&self.defaults) as Obj;
            let current = crate::shortcuts::scene::binding(defaults, id);
            if let Some(b) = current {
                let _: () = msg_send![mods, selectItemAtIndex:b.mods as isize];
                let _: () = msg_send![key, selectItemAtIndex:b.key as isize];
            }
            let _: () = msg_send![&alert, setAccessoryView:&*accessory];
            let _: Obj = msg_send![&alert, addButtonWithTitle:&*NSString::from_str(tr("Guardar"))];
            let remove: Obj = msg_send![&alert, addButtonWithTitle:&*NSString::from_str(
                &crate::tr_format!("Quitar atajo", "Remove shortcut")
            )];
            let _: () = msg_send![remove, setEnabled:current.is_some()];
            let cancel: Obj =
                msg_send![&alert, addButtonWithTitle:&*NSString::from_str(tr("Cancelar"))];
            let _: () = msg_send![cancel, setKeyEquivalent:&*NSString::from_str("\u{1b}")];
            let id = id.to_owned();
            let completion = block2::RcBlock::new(move |response: isize| {
                let _ = &accessory;
                if !matches!(response, 1000 | 1001) {
                    return;
                }
                with_app(|app| {
                    use crate::shortcuts::scene::{self, EditError};
                    let defaults = Retained::as_ptr(&app.defaults) as Obj;
                    let status = if response == 1001 {
                        app.remove_scene_shortcut(&id);
                        crate::tr_format!("Atajo de escena eliminado.", "Scene shortcut removed.")
                    } else {
                        let key: isize = msg_send![key, indexOfSelectedItem];
                        let mods: isize = msg_send![mods, indexOfSelectedItem];
                        match scene::set(defaults, &id, key as usize, mods as usize) {
                            Ok(action) => {
                                app.configure_shortcuts();
                                if app.shortcuts.unavailable.contains(&action) {
                                    scene::restore(defaults, &id, current, action);
                                    app.configure_shortcuts();
                                    crate::tr_format!(
                                        "macOS no pudo reservar esa combinación. Se conserva el atajo anterior.",
                                        "macOS could not reserve that combination. The previous shortcut was kept."
                                    )
                                } else {
                                    crate::tr_format!(
                                        "Atajo de escena guardado.",
                                        "Scene shortcut saved."
                                    )
                                }
                            }
                            Err(EditError::Conflict) => crate::tr_format!(
                                "Esa combinación ya pertenece a otro atajo de AMSpace.",
                                "That combination is already assigned to another AMSpace shortcut."
                            ),
                            Err(EditError::Unavailable) => crate::tr_format!(
                                "La combinación no está disponible. Elige otra.",
                                "This combination is unavailable. Choose a different one."
                            ),
                            Err(EditError::Missing) => crate::tr_format!(
                                "La escena ya no existe.",
                                "The scene no longer exists."
                            ),
                        }
                    };
                    if let Some(panel) = &app.scenes {
                        panel.refresh_scene_shortcut(defaults);
                        text(panel.status, &status);
                    }
                });
            });
            let _: () = msg_send![&alert, beginSheetModalForWindow:&*panel.window, completionHandler:&*completion];
        }
    }

    pub(super) fn scene_action(&mut self, tag: isize) {
        if self.scene_owns_geometry() && matches!(tag, 131..=135 | 137..=138) {
            return;
        }
        let target = Retained::as_ptr(&self.target) as Obj;
        let defaults = Retained::as_ptr(&self.defaults) as Obj;
        let mut panel = self.scenes.take().unwrap_or_else(|| Panel::new(target));
        if matches!(tag, 132 | 138 | 139) {
            let id = panel.selected().map(|entry| entry.id.clone());
            panel.refresh_scene_shortcut(defaults);
            panel.populate(None, target);
            self.scenes = Some(panel);
            if let Some(id) = id {
                match tag {
                    138 => self.restore_scene(&id),
                    139 => self.edit_scene_shortcut(&id),
                    _ => {
                        self.scene_restore = None;
                        self.kick_tiling();
                    }
                }
            }
            return;
        }
        if matches!(tag, 131 | 133..=135 | 137) {
            self.scene_restore = None;
            self.kick_tiling();
        }
        let result = (|| -> Result<(), String> {
            if tag == 130 {
                let selected = panel.selected().map(|e| e.id.clone());
                panel.reload(defaults, selected.as_deref());
                unsafe {
                    let _: () =
                        msg_send![&panel.window,makeKeyAndOrderFront:ptr::null::<AnyObject>()];
                }
                panel.populate(None, target);
                return Ok(());
            }
            if tag == 133 {
                if !panel.confirming {
                    panel.confirming = true;
                    unsafe {
                        let _: () =
                            msg_send![panel.delete,setTitle:&*NSString::from_str(tr("Confirmar"))];
                        text(
                            panel.status,
                            tr("Pulsa Confirmar para eliminar esta escena."),
                        );
                    }
                    return Ok(());
                }
                if let Some(id) = panel.selected().map(|entry| entry.id.clone()) {
                    if self
                        .scene_restore
                        .as_ref()
                        .is_some_and(|restore| restore.entry.id == id)
                    {
                        self.scene_restore = None;
                        self.kick_tiling();
                    }
                    scene_library::remove(defaults, &id);
                    panel.captured_windows.remove(&id);
                    self.remove_scene_shortcut(&id);
                }
                panel.reload(defaults, None);
                panel.populate(None, target);
                return Ok(());
            }
            panel.reset_delete();
            if tag == 136 {
                panel.update_status();
                return Ok(());
            }
            if tag != 135 {
                panel.populate(None, target);
            }
            self.scene_access(defaults)?;
            if tag == 131 {
                return panel.save_scene(defaults, &mut self.tile_manager);
            }
            if tag == 137 {
                return panel.save_current_variant(defaults, &mut self.tile_manager);
            }
            if tag == 135 {
                if let (Some(entry), Some(review), Some(choices)) =
                    (panel.selected(), &panel.review, panel.choices())
                {
                    self.start_scene_apply(defaults, entry.clone(), review, choices)?;
                }
                return Ok(());
            }
            if let Some(entry) = panel.selected() {
                let review = self.tile_manager.review_entry(defaults, entry)?;
                panel.populate(Some(review), target);
            }
            Ok(())
        })();
        if let Err(message) = result {
            unsafe {
                text(panel.status, &message);
            }
        }
        self.scenes = Some(panel);
    }
}

fn approve_fixture_scene(app: &mut App) -> Result<(), String> {
    let Some(Restore {
        entry,
        phase: RestorePhase::Ask(origin),
    }) = app.scene_restore.take()
    else {
        return Err("No se presentó el plan previo de la escena.".into());
    };
    app.confirm_scene(entry, &origin);
    // Most fixture flows keep their App off the global slot. Drive only the
    // native placement phase here; launch/button tests use the real callback.
    if matches!(
        app.scene_restore.as_ref().map(|r| &r.phase),
        Some(RestorePhase::Applying { .. })
    ) {
        let Some(Restore {
            phase: RestorePhase::Applying { mut apply, partial },
            entry,
        }) = app.scene_restore.take()
        else {
            unreachable!("fixture placement phase changed");
        };
        let defaults = Retained::as_ptr(&app.defaults) as Obj;
        crate::tile_manager::close_diagnostics::finish_scene_fixture(
            &mut app.tile_manager,
            defaults,
            &mut apply,
        )?;
        app.tile_manager.remember_scene(entry, apply);
        app.scene_applied(partial);
    }
    Ok(())
}

fn restore_fixture_scene(app: &mut App, id: &str) -> Result<(), String> {
    app.restore_scene(id);
    approve_fixture_scene(app)
}

fn recover_fixture_window(
    pid: i32,
    id: u32,
    restore: &mut impl FnMut(u32) -> Result<(), String>,
) -> Result<(), String> {
    let w = ax::window_for_id(pid, id).ok_or("Se cerró una ventana del fixture")?;
    if ax::flag(w.0, "AXMinimized") {
        restore(id)?;
    }
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        if ax::geometry(w.0).is_some() && ws::owned_visible_frame(pid, id).is_some() {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err(format!("El fixture {id} no reapareció tras restaurarlo."));
        }
        super::diagnostics::pump(0.04);
    }
}

fn scene_alert_reply(
    response: isize,
    capture: Option<&'static str>,
) -> std::rc::Rc<std::cell::Cell<bool>> {
    unsafe {
        let answered = std::rc::Rc::new(std::cell::Cell::new(false));
        let flag = answered.clone();
        let complete = block2::RcBlock::new(move |_: Obj| {
            let app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let modal: Option<Retained<AnyObject>> = msg_send![app, modalWindow];
            if let Some(modal) = modal {
                flag.set(capture.is_none_or(|file| {
                    let content: Obj = msg_send![&modal, contentView];
                    super::diagnostics::capture_view(content, &NSString::from_str(file)).is_ok()
                }));
                let _: () = msg_send![app, stopModalWithCode:response];
            }
        });
        let timer: Retained<AnyObject> = msg_send![class!(NSTimer),
            timerWithTimeInterval:0.1f64, repeats:false, block:&*complete];
        let run_loop: Obj = msg_send![class!(NSRunLoop), mainRunLoop];
        let _: () =
            msg_send![run_loop, addTimer:&*timer, forMode:ns_string!("NSModalPanelRunLoopMode")];
        answered
    }
}

/// Uses the manager populated exclusively with the three disposable AX windows.
pub(crate) fn check_scene_fixture(
    mut manager: crate::tile_manager::Manager,
    ids: &[u32],
    fixture_pid: i32,
    area: NSRect,
    mut restore: impl FnMut(u32) -> Result<(), String>,
) -> Result<(), String> {
    unsafe {
        let suite = NSString::from_str(&format!("amspace.scene-ui.{}", std::process::id()));
        let alloc: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let prefs: Retained<AnyObject> = msg_send![alloc, initWithSuiteName:&*suite];
        let defaults = Retained::as_ptr(&prefs) as Obj;
        let _: () = msg_send![&prefs, removePersistentDomainForName:&*suite];
        let _: () = msg_send![&prefs, setInteger:1isize, forKey:ns_string!("tile.enabled")];
        let controller = controller();
        let target = Retained::as_ptr(&controller) as Obj;
        let mut panel = Panel::new(target);
        let result = (|| {
            let geometry = |id| {
                let window =
                    ax::window_for_id(fixture_pid, id).ok_or("Ha desaparecido el fixture.")?;
                let (p, s) = ax::geometry(window.0).ok_or("Sin geometría del fixture.")?;
                Ok::<_, String>(NSRect::new(p, s))
            };
            // Move only a disposable window. Keep the user's active desktop
            // unchanged, even while testing an actual second Space.
            let workspace = crate::spaces::window_space(ids[0]).ok_or("Fixture sin escritorio.")?;
            let active = SceneContext::read()?;
            let desktops = crate::spaces::settings_desktops();
            let alternate = desktops.iter().find(|desktop| {
                !active.contains_space(desktop.id)
                    && desktop.uuid.is_some()
                    && crate::spaces::destination(desktop.id)
                        .is_some_and(|target| target.current == workspace)
            });
            if crate::window_move::interactive_moves() {
                if active.contains_space(workspace)
                    && alternate.is_some_and(|dest| {
                        crate::window_move::park_diagnostic_fixture(fixture_pid, ids[2], dest.id)
                    })
                {
                    return Err("Una operación de fondo inició un traslado interactivo.".into());
                }
                println!(
                    "SKIP: el sistema no permite preparar un Space oculto en segundo plano. Se mantiene la comprobación de aislamiento entre pantallas."
                );
            } else if let Some(alternate) = alternate {
                let park = |destination| -> Result<(), String> {
                    if !crate::window_move::park_diagnostic_fixture(
                        fixture_pid,
                        ids[2],
                        destination,
                    ) {
                        return Err("No se pudo mover la ventana desechable de la escena.".into());
                    }
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while crate::spaces::window_space(ids[2]) != Some(destination) {
                        if Instant::now() >= deadline {
                            return Err("El compositor no confirmó el Space del fixture.".into());
                        }
                        super::diagnostics::pump(0.015);
                    }
                    Ok(())
                };
                park(alternate.id)?;
                let visible = manager.capture_scene(defaults)?;
                let expected = desktops
                    .iter()
                    .find(|desktop| desktop.id == workspace)
                    .and_then(|desktop| desktop.uuid.as_ref());
                if visible.displays.len() != 1
                    || visible.displays[0].desktop_uuid.as_ref() != expected
                    || visible.windows.len() != ids.len() - 1
                    || visible.windows.iter().any(|window| window.id == ids[2])
                    || !active.is_current()
                {
                    return Err(
                        "Guardar una escena incluyó ventanas o metadatos de otro Space.".into(),
                    );
                }
                park(workspace)?;
                recover_fixture_window(fixture_pid, ids[2], &mut restore)?;
                println!("PASS: el guardado excluye una ventana en otro Space real del monitor.");
            } else {
                println!("SKIP: el monitor del fixture no tiene un segundo escritorio normal.");
            }
            let capture = manager
                .capture_scene(defaults)
                .map_err(|e| format!("Captura inicial: {e}"))?;
            let mut displays = capture.displays;
            if displays.len() != 1 || displays[0].bundles.len() != ids.len() {
                return Err("La captura no coincide con las ventanas desechables.".into());
            }
            // Exercise legacy review/partial loading first. The round trip
            // below saves fresh native geometry and uses no legacy fallback.
            displays[0].geometry = None;
            let initial = manager
                .review_scene(defaults, &displays)
                .map_err(|e| format!("Revisión inicial: {e}"))?;
            let choices: Vec<_> = ids.iter().copied().map(Some).collect();
            crate::tile_manager::close_diagnostics::apply_scene_fixture(
                &mut manager,
                defaults,
                &initial,
                &choices,
            )
            .map_err(|e| format!("Colocación inicial: {e}"))?;
            let before = ids
                .iter()
                .copied()
                .map(geometry)
                .collect::<Result<Vec<_>, _>>()?;
            let offline = crate::tile_manager::scenes::SceneDisplay {
                name: "Monitor desconectado".into(),
                uuid: "00000000-0000-0000-0000-000000000000".into(),
                desktop_uuid: None,
                distribution: displays[0].distribution.clone(),
                bundles: displays[0].bundles.clone(),
                geometry: displays[0].geometry.clone(),
            };
            scene_library::save(defaults, "Antes", &displays)?;
            // A real UUID from another Space used to trigger navigation or
            // prevent loading. It is now only provenance for the scene.
            let mut round_trip = manager.capture_scene(defaults)?;
            round_trip.displays[0].desktop_uuid =
                alternate.and_then(|desktop| desktop.uuid.clone());
            let saved = scene_library::save(defaults, "Estudio", &round_trip.displays)?;
            let mut desktop = crate::scene_library::ordinal_desktop(&displays[0])
                .ok_or("No se pudo preparar la galería del fixture.")?;
            desktop.order = ids.to_vec();
            let context = crate::tile_manager::PickerContext {
                workspace: (0, 0),
                area,
                desktop,
            };
            let mut app = App::build(controller.clone(), prefs.clone());
            app.layout_picker = Some(
                crate::tile_picker::Picker::new(context, target, defaults)
                    .ok_or("No se pudo mostrar el selector de plantillas.")?,
            );
            app.layout_picker.as_ref().unwrap().show();
            super::diagnostics::pump(0.06);
            let native_app: Obj = msg_send![class!(NSApplication), sharedApplication];
            let gallery: Option<Retained<AnyObject>> = msg_send![native_app, keyWindow];
            let gallery = gallery.ok_or("El selector no recibió su ventana nativa.")?;
            let number: isize = msg_send![&gallery, windowNumber];
            let shown = crate::window_server::transition_windows().and_then(|windows| {
                windows
                    .into_iter()
                    .find(|w| w.id == number as u32 && w.onscreen)
                    .and_then(|w| w.frame)
            });
            let shown_space = crate::spaces::window_space(number as u32);
            let expected_space = crate::spaces::window_space(ids[0]);
            // A visible nonactivating panel need not have a unique managed
            // Space. Require its actual onscreen bounds, not just isVisible.
            if shown != Some(area) || shown_space.is_some_and(|s| Some(s) != expected_space) {
                return Err(format!(
                    "Selector fuera del destino: {shown_space:?} {shown:?}; esperado {expected_space:?} {area:?}."
                ));
            }
            let root: Obj = msg_send![&gallery, contentView];
            let tag = (crate::tiling::Layout::ALL.len() + 1) as isize;
            let card: Option<Retained<AnyObject>> = msg_send![root, viewWithTag:tag];
            let card = card.ok_or("Falta la tarjeta gráfica «Estudio».")?;
            let caption: Retained<NSString> = msg_send![&card, accessibilityLabel];
            if !caption.to_string().starts_with("S · Estudio") {
                return Err("La tarjeta de la escena no tiene su nombre accesible.".into());
            }
            let initial = manager
                .review_scene(defaults, &displays)
                .map_err(|e| format!("Preparación de la tarjeta: {e}"))?;
            let reordered: Vec<_> = ids.iter().rev().copied().map(Some).collect();
            crate::tile_manager::close_diagnostics::apply_scene_fixture(
                &mut manager,
                defaults,
                &initial,
                &reordered,
            )
            .map_err(|e| format!("Permutación del fixture: {e}"))?;
            if geometry(ids[0])? == before[0] {
                return Err("La preparación no permutó las ventanas del fixture.".into());
            }
            panel
                .captured_windows
                .insert(saved.clone(), (round_trip.profile, round_trip.windows));
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            super::diagnostics::capture_window(&gallery, ".cache/work-scenes-picker.png")?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            let answered = scene_alert_reply(1000, Some(".cache/work-scenes-plan.png"));
            super::diagnostics::send_picker_key(
                Retained::as_ptr(&gallery) as Obj,
                1,
                false,
                false,
            )?;
            // The native card queues the command in common run-loop modes.
            // Keep the real App alive until that turn, just as in production.
            let deadline = Instant::now() + Duration::from_millis(350);
            while APP.with_borrow(|app| app.as_ref().is_some_and(|a| a.layout_picker.is_some()))
                && Instant::now() < deadline
            {
                super::diagnostics::pump(0.005);
            }
            // The picker must dismiss promptly. The subsequent AX transaction
            // has its own native confirmation deadlines, not a 350 ms UI budget.
            let deadline = Instant::now() + Duration::from_secs(30);
            while APP.with_borrow(|app| {
                app.as_ref()
                    .is_some_and(|a| a.layout_picker.is_none() && a.scene_restore.is_some())
            }) && Instant::now() < deadline
            {
                super::diagnostics::pump(0.005);
            }
            let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
            std::mem::swap(&mut app.tile_manager, &mut manager);
            let visible: bool = msg_send![&gallery, isVisible];
            if visible || app.layout_picker.is_some() {
                return Err("Elegir una escena no cerró el selector de plantillas.".into());
            }
            panel = app.scenes.take().unwrap();
            let visible: bool = msg_send![&panel.window, isVisible];
            if visible || panel.review.is_some() || app.scene_restore.is_some() || !answered.get() {
                return Err(
                    "La tarjeta no terminó la carga tras confirmar el aviso previo.".into(),
                );
            }
            for (&id, &frame) in ids.iter().zip(&before) {
                if geometry(id)? != frame {
                    return Err("La tarjeta no recuperó la geometría tras la confirmación.".into());
                }
            }
            if !active.is_current() {
                return Err(
                    "La escena navegó al escritorio guardado en lugar de usar el visible.".into(),
                );
            }
            if alternate.is_some() {
                println!(
                    "PASS: cargar una escena de otro Space real restaura sus marcos en el visible."
                );
            }
            println!("PASS: S abre el plan nativo sin Intro y aplica la escena tras confirmar.");
            {
                use crate::shortcuts::scene;
                let chord = crate::tile_hotkey::suggestions(&[])
                    .unwrap_or_default()
                    .into_iter()
                    .find(|&(key, mods)| scene::set(defaults, &saved, key, mods).is_ok())
                    .ok_or("No hay una combinación disponible para la escena de prueba.")?;
                let duplicate = scene_library::save(defaults, "Escena sin atajo", &displays)?;
                if !matches!(
                    scene::set(defaults, &duplicate, chord.0, chord.1),
                    Err(scene::EditError::Conflict)
                ) {
                    return Err("Dos escenas aceptaron la misma combinación.".into());
                }
                scene_library::remove(defaults, &duplicate);
                let binding = scene::binding(defaults, &saved).ok_or("No se conservó el atajo.")?;
                panel.reload(defaults, Some(&saved));
                let _: () = msg_send![&panel.window, orderFrontRegardless];
                let editor = panel.shortcut;
                app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
                std::mem::swap(&mut app.tile_manager, &mut manager);
                app.shortcuts = crate::shortcuts::Service::new(vec![binding], false);
                APP.with(|cell| *cell.borrow_mut() = Some(app));
                let _: () = msg_send![editor, performClick:ptr::null::<AnyObject>()];
                super::diagnostics::pump(0.12);
                let mut editor_shown = false;
                with_app(|app| {
                    let window = &app.scenes.as_ref().unwrap().window;
                    let sheet: Option<Retained<AnyObject>> = msg_send![window, attachedSheet];
                    if let Some(sheet) = sheet {
                        editor_shown = true;
                        let _: () = msg_send![window, endSheet:&*sheet, returnCode:1002isize];
                    }
                });
                super::diagnostics::pump(0.25);
                let answered = scene_alert_reply(1001, None);
                let delivery =
                    APP.with_borrow(|app| app.as_ref().unwrap().shortcuts.post_local_scene_press());
                super::diagnostics::pump(0.6);
                let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
                std::mem::swap(&mut app.tile_manager, &mut manager);
                panel = app.scenes.take().unwrap();
                delivery?;
                if !editor_shown
                    || !answered.get()
                    || !scene::remove(defaults, &saved)
                    || scene::binding(defaults, &saved).is_some()
                {
                    return Err("El atajo no pidió confirmación o no pudo eliminarse.".into());
                }
                println!(
                    "PASS: editor AppKit y atajo Carbon de una escena, conflicto rechazado y cancelación."
                );
            }
            panel.captured_windows.remove(&saved);
            displays.push(offline);
            let offline_id =
                scene_library::save_legacy_fixture(defaults, "Pantalla ausente", &displays)?;
            panel.reload(defaults, Some(&offline_id));
            panel.populate(Some(manager.review_scene(defaults, &displays)?), target);
            if panel.choices().is_some() {
                return Err("Se eligieron automáticamente ventanas ambiguas.".into());
            }
            let review = panel.review.as_ref().unwrap();
            let mut occupied = 0;
            let mut skipped = 0;
            for (row, control) in review.rows.iter().zip(&panel.controls) {
                if !row.available {
                    skipped += 1;
                    continue;
                }
                let wanted = ids[(occupied + 1) % ids.len()];
                let index = row
                    .candidates
                    .iter()
                    .position(|c| c.id == wanted)
                    .ok_or("Falta la ventana elegida en el selector nativo.")?;
                let _: () = msg_send![*control, selectItemAtIndex:FIRST_WINDOW + index as isize];
                if occupied == 0 && panel.choices().is_some() {
                    return Err("Un puesto pendiente se omitió sin confirmación.".into());
                }
                occupied += 1;
            }
            panel.update_status();
            if occupied != ids.len() || skipped != 0 || review.rows.len() != ids.len() {
                return Err(
                    "La revisión histórica ofreció una pantalla distinta de la principal.".into(),
                );
            }
            let choices = panel
                .choices()
                .ok_or("No se habilitó la asignación completa.")?;
            let mut duplicate = choices.clone();
            let mut active = duplicate.iter_mut().filter(|choice| choice.is_some());
            let first = *active.next().unwrap();
            *active.next().unwrap() = first;
            if manager.prepare_scene(defaults, review, &duplicate).is_ok() {
                return Err("El motor aceptó una ventana repetida.".into());
            }
            for (&id, frame) in ids.iter().zip(before) {
                if geometry(id)? != frame {
                    return Err("Revisar o rechazar una asignación movió una ventana.".into());
                }
            }
            let _: () = msg_send![&panel.window, setHidesOnDeactivate:false];
            let _: () = msg_send![&panel.window, setLevel:3isize];
            let _: () = msg_send![&panel.window, orderFrontRegardless];
            super::diagnostics::pump(0.08);
            let _: () = msg_send![&panel.window, displayIfNeeded];
            super::diagnostics::capture_window(&panel.window, ".cache/work-scenes-review.png")?;
            crate::tile_manager::close_diagnostics::apply_scene_fixture(
                &mut manager,
                defaults,
                review,
                &choices,
            )?;
            let mut expected = crate::tiling::Desktop::configured(Default::default(), None);
            expected.order = choices.iter().flatten().copied().collect();
            if !expected.restore_distribution(&displays[0].distribution) {
                return Err("Sin distribución ordinal para verificar.".into());
            }
            for (id, target) in expected.window_frames(area, 10.) {
                let actual = geometry(id)?;
                if [
                    (actual.origin.x, target.origin.x),
                    (actual.origin.y, target.origin.y),
                    (actual.size.width, target.size.width),
                    (actual.size.height, target.size.height),
                ]
                .iter()
                .any(|(a, b)| (a - b).abs() >= 3.)
                {
                    return Err(format!(
                        "La ventana {id} no ocupa el puesto elegido: {actual:?} ≠ {target:?}"
                    ));
                }
            }
            println!(
                "PASS: escena guardada, revisión con tres ventanas AX de la misma app, rechazo de duplicado y aplicación omitiendo la pantalla ausente."
            );
            let mut partial = displays[0].clone();
            partial
                .bundles
                .insert(1, "no.amspace.fixture.missing".into());
            // Keep an asymmetric root and let the missing leaf share a split
            // with the third slot. Removing it must not reset the root ratio.
            partial.distribution = "2 1 4 0 0 v0.37 w0 h0.41 v0.47 w1 w2 w3".into();
            let partial_id = scene_library::save(defaults, "Parcial", &[partial])?;
            panel.reload(defaults, Some(&partial_id));
            let entry = panel.selected().ok_or("Falta la escena parcial.")?;
            let review = manager.review_scene(defaults, &entry.displays)?;
            panel.populate(Some(review), target);
            let review = panel.review.as_ref().unwrap();
            if !review.rows[1].available || !review.rows[1].candidates.is_empty() {
                return Err(
                    "El puesto sin ventana no se distinguió de la pantalla ausente.".into(),
                );
            }
            for (&id, index) in ids.iter().zip([0, 2, 3]) {
                let item = review.rows[index]
                    .candidates
                    .iter()
                    .position(|c| c.id == id)
                    .ok_or("Falta una ventana abierta en la revisión parcial.")?;
                let _: () = msg_send![panel.controls[index], selectItemAtIndex:FIRST_WINDOW + item as isize];
            }
            panel.update_status();
            let enabled: bool = msg_send![panel.apply, isEnabled];
            panel
                .choices()
                .filter(|choices| enabled && choices[1].is_none())
                .ok_or("La ventana ausente bloqueó la revisión parcial.")?;
            let unchanged = ids
                .iter()
                .copied()
                .map(geometry)
                .collect::<Result<Vec<_>, _>>()?;
            let mut app = App::build(controller.clone(), prefs.clone());
            let load = panel.load;
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            let accepted = scene_alert_reply(1000, None);
            let _: () = msg_send![load, performClick:ptr::null::<AnyObject>()];
            super::diagnostics::pump(0.25);
            let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
            if !accepted.get() || app.scene_restore.is_some() {
                return Err("La escena incompleta no terminó tras confirmar.".into());
            }
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            for (&id, frame) in ids.iter().zip(unchanged) {
                if geometry(id)? != frame {
                    return Err("La carga incompleta alteró la geometría.".into());
                }
            }
            println!("PASS: una app no instalada impide la carga sin tocar el reparto.");
            // A registered disposable app exercises the native prompt and Launch Services.
            if let Ok(bundle) = std::env::var("AMSPACE_SCENE_LAUNCH_FIXTURE") {
                if !bundle.starts_with("io.github.amartinrojarvis.amspace.fixture.") {
                    return Err("El bundle de lanzamiento debe ser un fixture desechable.".into());
                }
                let mut launch_scene = displays[0].clone();
                launch_scene.bundles.truncate(1);
                launch_scene
                    .bundles
                    .extend([bundle.clone(), bundle.clone(), bundle.clone()]);
                launch_scene.distribution = "2 1 4 0 0 h0.49 v0.53 w0 w1 v0.51 w2 w3".into();
                let mut frames = scene_library::ordinal_desktop(&launch_scene)
                    .ok_or("Distribución de apertura inválida.")?
                    .window_frames(area, 10.);
                frames.sort_unstable_by_key(|(ordinal, _)| *ordinal);
                let fixture_window_id = ids[0];
                let window =
                    ax::window_for_id(fixture_pid, ids[0]).ok_or("Falta la ventana abierta")?;
                let original = geometry(ids[0])?;
                launch_scene.geometry = Some(crate::tile_manager::scenes::SceneGeometry {
                    area,
                    frames: frames.iter().map(|&(_, r)| ax::integral_frame(r)).collect(),
                    titles: std::iter::once(crate::tile_manager::scenes::scene_title(window.0))
                        .chain(
                            [
                                "AMSpace fixture pair",
                                "AMSpace fixture pair",
                                "AMSpace fixture 3",
                            ]
                            .map(str::to_owned),
                        )
                        .collect(),
                    tiled: 4,
                    groups: Vec::new(),
                });
                let id = scene_library::save(defaults, "Apertura", &[launch_scene])?;
                let mut app = App::build(controller.clone(), prefs.clone());
                app.tile_manager.restrict_scene_fixture();
                crate::tile_manager::close_diagnostics::admit_launched_fixture(
                    &mut app.tile_manager,
                    fixture_pid,
                    area,
                );
                let entry = scene_library::entry(defaults, &id).unwrap();
                let review = app.tile_manager.review_scene(defaults, &entry.displays)?;
                let unfilled = quick_choices(&review, None);
                let running = || {
                    let apps: Obj = msg_send![class!(NSRunningApplication),
                        runningApplicationsWithBundleIdentifier:&*NSString::from_str(&bundle)];
                    let count: usize = msg_send![apps, count];
                    count
                };
                if unfilled.iter().filter(|choice| choice.is_none()).count() != 3
                    || running() != 0
                    || installed_app(&bundle).is_none()
                {
                    return Err("El fixture de lanzamiento debe estar instalado y cerrado.".into());
                }
                APP.with(|cell| *cell.borrow_mut() = Some(app));
                let answer = |response: isize| {
                    let answered = scene_alert_reply(response, None);
                    with_app(|app| app.restore_scene(&id));
                    super::diagnostics::pump(0.15);
                    answered.get()
                };
                let declined = answer(1001) && running() == 0 && geometry(ids[0])? == original;
                let accepted = answer(1000);
                let end = Instant::now() + Duration::from_secs(12);
                let (pid, launched) = loop {
                    let apps: Obj = msg_send![class!(NSRunningApplication),
                        runningApplicationsWithBundleIdentifier:&*NSString::from_str(&bundle)];
                    let count: usize = msg_send![apps, count];
                    if count == 1 {
                        let running: Obj = msg_send![apps, objectAtIndex:0usize];
                        let pid: i32 = msg_send![running, processIdentifier];
                        let (ids, done) = APP.with(|cell| {
                            let mut borrowed = cell.borrow_mut();
                            let app = borrowed.as_mut().unwrap();
                            // Admit only the test PID; the original fixture is already present.
                            let ids =
                                crate::tile_manager::close_diagnostics::admit_launched_fixture(
                                    &mut app.tile_manager,
                                    pid,
                                    area,
                                );
                            (ids, app.scene_restore.is_none())
                        });
                        if done {
                            break (pid, ids);
                        }
                        if ids.len() < 3 && geometry(fixture_window_id)? != original {
                            return Err(
                                "La apertura aplicó un reparto provisional antes de tiempo.".into(),
                            );
                        }
                    }
                    if Instant::now() >= end {
                        return Err("La carga de las ventanas escalonadas no terminó.".into());
                    }
                    super::diagnostics::pump(0.08);
                };
                let _app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
                let expected = scene_library::ordinal_desktop(&entry.displays[0])
                    .ok_or("Distribución de apertura inválida.")?;
                let frames = expected.window_frames(area, 10.);
                if launched.len() != 3 || frames.len() != 4 {
                    return Err(format!(
                        "La carga terminó con {} ventanas de tres.",
                        launched.len()
                    ));
                }
                let expected_pair = &entry.displays[0].geometry.as_ref().unwrap().frames[1..3];
                let mut pair = Vec::new();
                for (ordinal, wanted) in frames {
                    let wanted = ax::integral_frame(wanted);
                    let (pid, id) = if ordinal == 1 {
                        (fixture_pid, ids[0])
                    } else {
                        (pid, launched[ordinal as usize - 2])
                    };
                    let window = ax::window_for_id(pid, id)
                        .ok_or("Desapareció la ventana recién abierta.")?;
                    let (p, s) = ax::geometry(window.0).ok_or("Sin marco AX tras la apertura.")?;
                    let actual = NSRect::new(p, s);
                    if matches!(ordinal, 2 | 3) {
                        pair.push(actual);
                    } else if actual != wanted {
                        return Err(format!("Puesto {ordinal}: {actual:?} ≠ {wanted:?}"));
                    }
                }
                if pair.len() != 2
                    || pair[0] == pair[1]
                    || !pair.iter().all(|frame| expected_pair.contains(frame))
                {
                    return Err(format!(
                        "Las dos ventanas de título idéntico no ocuparon puestos distintos: {pair:?}."
                    ));
                }
                for &id in &ids[1..] {
                    let w = ax::window_for_id(fixture_pid, id)
                        .ok_or("Se cerró una ventana sobrante")?;
                    if !ax::flag(w.0, "AXMinimized") {
                        return Err("El lanzamiento dejó una ventana sobrante visible.".into());
                    }
                }
                if !declined || !accepted {
                    return Err(
                        "El aviso nativo no respetó el rechazo o la apertura confirmada.".into(),
                    );
                }
                println!(
                    "PASS: confirmar una vez espera tres ventanas escalonadas, incluidas dos de igual título en puestos distintos."
                );

                let apps: Obj = msg_send![class!(NSRunningApplication),
                    runningApplicationsWithBundleIdentifier:&*NSString::from_str(&bundle)];
                let running_app: Retained<AnyObject> = msg_send![apps, firstObject];
                let fixture_url =
                    installed_app(&bundle).ok_or("No se encontró la app de prueba.")?;
                let parent: Obj = msg_send![&fixture_url, URLByDeletingLastPathComponent];
                let path: Retained<NSString> = msg_send![parent, path];
                let signal = std::path::Path::new(&path.to_string()).join("hide");
                std::fs::File::create_new(signal).map_err(|err| err.to_string())?;
                let end = Instant::now() + Duration::from_secs(2);
                loop {
                    let is_hidden: bool = msg_send![&running_app, isHidden];
                    if is_hidden {
                        break;
                    }
                    if Instant::now() >= end {
                        return Err("macOS no ocultó la app desechable.".into());
                    }
                    super::diagnostics::pump(0.08);
                }
                APP.with(|cell| *cell.borrow_mut() = Some(_app));
                if !answer(1000) {
                    return Err("No se ofreció recuperar una app abierta y oculta.".into());
                }
                let end = Instant::now() + Duration::from_secs(4);
                loop {
                    let done =
                        APP.with(|cell| cell.borrow().as_ref().unwrap().scene_restore.is_none());
                    let is_hidden: bool = msg_send![&running_app, isHidden];
                    if done && !is_hidden {
                        break;
                    }
                    if Instant::now() >= end {
                        return Err(
                            "La recuperación no mostró la app que ya estaba abierta.".into()
                        );
                    }
                    super::diagnostics::pump(0.08);
                }
                let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
                let still_pid: i32 = msg_send![&running_app, processIdentifier];
                if still_pid != pid || running() != 1 {
                    return Err("La recuperación reemplazó la instancia ya abierta.".into());
                }
                println!("PASS: recuperar una app oculta conserva su instancia y sus ventanas.");
                let last = launched[2];
                let element =
                    ax::window_for_id(pid, last).ok_or("Falta la ventana que se minimizará")?;
                let signal = std::path::Path::new(&path.to_string()).join("minimize");
                std::fs::File::create_new(signal).map_err(|err| err.to_string())?;
                let end = Instant::now() + Duration::from_secs(3);
                while !ax::flag(element.0, "AXMinimized")
                    || ws::owned_visible_frame(pid, last).is_some()
                {
                    if Instant::now() >= end {
                        return Err("El fixture no minimizó la ventana original.".into());
                    }
                    super::diagnostics::pump(0.08);
                }
                let mut recovery = entry.displays[0].clone();
                let g = recovery.geometry.as_mut().unwrap();
                recovery.bundles = vec![bundle.clone()];
                recovery.distribution.clear();
                g.frames = vec![g.frames[3]];
                g.titles = vec![g.titles[3].clone()];
                g.tiled = 0;
                let review = app.tile_manager.review_scene(defaults, &[recovery])?;
                let choices = quick_choices(&review, None);
                if choices[0].is_none()
                    || choices[0] == Some(last)
                    || review.rows[0].candidates.len() != 2
                {
                    return Err(
                        "Un título anterior impidió reutilizar una ventana compatible ya visible."
                            .into(),
                    );
                }
                let title = review.rows[0].title.as_deref();
                let (opened, _) = prepare_app(&bundle, &fixture_url, &[title], review.context());
                if opened.try_recv() != Ok(true) {
                    return Err(format!(
                        "AX no aceptó recuperar el fixture {last}: id AX {:?}, Space {:?}, geometría AX {:?}, marco Quartz {:?}, principal {:?}.",
                        ax::window_id(element.0),
                        crate::spaces::window_space(last),
                        ax::geometry(element.0),
                        ws::bounds(last),
                        review.context().main_uuid()
                    ));
                }
                let end = Instant::now() + Duration::from_secs(2);
                while ws::owned_visible_frame(pid, last).is_none()
                    || ax::geometry(element.0).is_none()
                {
                    if Instant::now() >= end {
                        return Err("La solicitud no recuperó la ventana minimizada.".into());
                    }
                    super::diagnostics::pump(0.08);
                }
                println!(
                    "PASS: la preparación recupera la ventana original y conserva la instancia."
                );
                let mut reopened = entry.displays[0].clone();
                let wanted_frames = [
                    ax::integral_frame(rect(
                        area.origin.x + 115.,
                        area.origin.y + 120.,
                        420.,
                        300.,
                    )),
                    ax::integral_frame(rect(
                        area.origin.x + 560.,
                        area.origin.y + 160.,
                        380.,
                        280.,
                    )),
                ];
                let saved = reopened.geometry.as_mut().unwrap();
                for (i, frame) in wanted_frames.into_iter().enumerate() {
                    reopened.bundles.push(bundle.clone());
                    saved.frames.push(frame);
                    saved.titles.push(format!("Documento ya no abierto {i}"));
                }
                let reopen_id = scene_library::save(defaults, "Reabrir dos ventanas", &[reopened])?;
                APP.with(|cell| *cell.borrow_mut() = Some(app));
                let agreed = scene_alert_reply(1000, None);
                with_app(|app| app.restore_scene(&reopen_id));
                let end = Instant::now() + Duration::from_secs(12);
                let opened = loop {
                    let (windows, done) = APP.with_borrow_mut(|app| {
                        let app = app.as_mut().unwrap();
                        let windows =
                            crate::tile_manager::close_diagnostics::admit_launched_fixture(
                                &mut app.tile_manager,
                                pid,
                                area,
                            );
                        (windows, app.scene_restore.is_none())
                    });
                    if agreed.get() && done {
                        break windows;
                    }
                    if Instant::now() >= end {
                        return Err("La reapertura no terminó.".into());
                    }
                    super::diagnostics::pump(0.08);
                };
                let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
                let mut new_frames = Vec::new();
                for id in opened.iter().copied().filter(|id| !launched.contains(id)) {
                    let w = ax::window_for_id(pid, id)
                        .ok_or("La nueva ventana no tiene identidad AX.")?;
                    let (p, s) = ax::geometry(w.0).ok_or("La nueva ventana no tiene marco.")?;
                    new_frames.push(NSRect::new(p, s));
                }
                if opened.len() != 5
                    || running() != 1
                    || !wanted_frames.iter().all(|frame| new_frames.contains(frame))
                {
                    return Err(format!(
                        "Dos solicitudes consecutivas no completaron la escena: {opened:?}, {new_frames:?}."
                    ));
                }
                println!(
                    "PASS: una app abierta entrega dos ventanas nuevas en la misma instancia, sin depender de sus títulos."
                );

                let captured = app.tile_manager.capture_scene(defaults)?;
                let id = scene_library::save(defaults, "Contenido mutable", &captured.displays)?;
                let changed = std::path::Path::new(&path.to_string()).join("rename");
                std::fs::File::create_new(changed).map_err(|err| err.to_string())?;
                let end = Instant::now() + Duration::from_secs(3);
                loop {
                    if opened.iter().all(|&id| {
                        ax::window_for_id(pid, id).is_some_and(|w| {
                            crate::tile_manager::scenes::scene_title(w.0).starts_with("Renamed ")
                        })
                    }) {
                        break;
                    }
                    if Instant::now() >= end {
                        return Err("No se publicaron los nuevos títulos del fixture.".into());
                    }
                    super::diagnostics::pump(0.08);
                }
                let candidate =
                    ax::window_for_id(pid, opened[4]).ok_or("Ventana sin identidad.")?;
                let (p, s) = ax::geometry(candidate.0).ok_or("Ventana sin marco.")?;
                let old = NSRect::new(p, s);
                let moved = rect(p.x + 15., p.y + 15., s.width, s.height);
                if !ax::set_frame(candidate.0, moved) {
                    return Err("No se pudo desplazar la ventana renombrada.".into());
                }
                restore_fixture_scene(&mut app, &id)?;
                let review = app
                    .tile_manager
                    .review_scene(defaults, &captured.displays)?;
                if ax::application_windows(pid).is_none_or(|windows| windows.len() != 5)
                    || review.rows.iter().zip(quick_choices(&review, None)).any(
                        |(row, selected)| {
                            !row.candidates
                                .iter()
                                .any(|w| Some(w.id) == selected && Some(w.frame) == row.frame)
                        },
                    )
                    || !review.rows.iter().any(|row| row.frame == Some(old))
                {
                    return Err("Al recargar no se recuperaron los puestos de la app con contenido distinto.".into());
                }
                println!(
                    "PASS: guardado real y restauración tras cambiar todos los títulos y mover una ventana."
                );
                let partners = [ids[0], launched[2]];
                let stack = app
                    .tile_manager
                    .capture_scene_group_fixture(defaults, &partners)?;
                let stack_id =
                    scene_library::save(defaults, "Pestañas de dos apps", &stack.displays)?;
                restore_fixture_scene(&mut app, &id)?;
                restore_fixture_scene(&mut app, &stack_id)?;
                let after = app.tile_manager.capture_scene(defaults)?;
                if after.displays[0].geometry != stack.displays[0].geometry
                    || after.displays[0].bundles != stack.displays[0].bundles
                    || ws::window_above(partners[1], partners[0]) != Some(true)
                {
                    return Err("No se recuperaron el orden y la ventana activa del grupo de dos aplicaciones.".into());
                }
                println!(
                    "PASS: un apilamiento de dos aplicaciones recupera sus pestañas y ventana frontal sin afectar a sus flotantes."
                );
                for &id in &ids[1..] {
                    recover_fixture_window(fixture_pid, id, &mut restore)?;
                }
                if !ax::set_frame(window.0, original) || geometry(ids[0])? != original {
                    return Err("No se recuperó la posición del fixture abierto.".into());
                }
            }

            let saved_frames = ids
                .iter()
                .copied()
                .map(geometry)
                .collect::<Result<Vec<_>, _>>()?;
            text(panel.name, "Ida y vuelta");
            // Migrate explicitly from an unmatched historic display. A real
            // button press must preserve the library id and capture the primary.
            let historic =
                scene_library::save_legacy_fixture(defaults, "Variante de prueba", &displays[1..])?;
            panel.reload(defaults, Some(&historic));
            let variant = panel.variant;
            let name = panel.name;
            let mut app = App::build(controller.clone(), prefs.clone());
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            let _: () = msg_send![variant,performClick:ptr::null::<AnyObject>()];
            let migrated = scene_library::entry(defaults, &historic)
                .ok_or("Desapareció la escena al guardar su variante.")?;
            if migrated.profile != scene_library::Profile::current()
                || migrated.displays.len() != 1
                || migrated.displays[0].uuid != displays[0].uuid
                || migrated.displays[0]
                    .geometry
                    .as_ref()
                    .is_none_or(|g| g.frames.len() != ids.len())
            {
                return Err(
                    "La acción nativa no guardó la principal bajo el mismo UUID histórico.".into(),
                );
            }
            let sent: bool = msg_send![name, sendAction:sel!(change:), to:target];
            let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            let saved = panel
                .selected()
                .filter(|entry| sent && entry.name == "Ida y vuelta")
                .ok_or("La acción nativa no guardó ni seleccionó la escena de ida y vuelta.")?;
            let original = manager.review_scene(defaults, &saved.displays)?;
            let mut reordered = quick_choices(&original, panel.remembered(&saved.id, &original));
            let extra = reordered[2].ok_or("Falta el tercer miembro del mosaico inicial.")?;
            reordered.rotate_left(1);
            crate::tile_manager::close_diagnostics::apply_scene_fixture(
                &mut manager,
                defaults,
                &original,
                &reordered,
            )?;
            if geometry(ids[0])? == saved_frames[0] {
                return Err("La distribución intermedia no cambió la posición de prueba.".into());
            }
            let saved_id = saved.id.clone();
            let mut subset = saved.displays[0].clone();
            panel.captured_windows.remove(&saved_id);
            let mut app = App::build(controller.clone(), prefs.clone());
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            app.restore_scene(&saved_id);
            if geometry(ids[0])? == saved_frames[0] {
                return Err("La escena movió ventanas antes de confirmar el plan.".into());
            }
            approve_fixture_scene(&mut app)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            for (&id, &frame) in ids.iter().zip(&saved_frames) {
                if geometry(id)? != frame {
                    return Err("La escena no recuperó la distribución guardada.".into());
                }
            }
            // Offsets inside the general layout tolerance must still be fixed.
            let window = ax::window_for_id(fixture_pid, ids[0]).ok_or("Sin ventana AX")?;
            let frame = saved_frames[0];
            let drifted = rect(
                frame.origin.x + 1.,
                frame.origin.y + 1.,
                frame.size.width - 2.,
                frame.size.height - 2.,
            );
            if !ax::set_frame(window.0, drifted) || geometry(ids[0])? != drifted {
                return Err("No se pudo preparar la deriva de posición y tamaño.".into());
            }
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &saved_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            for (&id, frame) in ids.iter().zip(saved_frames) {
                let actual = geometry(id)?;
                if actual != frame {
                    return Err(format!(
                        "La escena no recuperó el marco guardado de {id}: {actual:?} ≠ {frame:?}"
                    ));
                }
            }
            println!(
                "PASS: la escena recupera posición y tamaño exactos, incluso con uno o dos puntos de deriva."
            );
            subset.bundles.pop();
            let mut saved = subset.geometry.take().unwrap();
            subset.distribution = "2 1 2 0 0 v0.37 w0 w1".into();
            let desktop = scene_library::ordinal_desktop(&subset)
                .ok_or("Distribución de dos puestos inválida.")?;
            let mut frames = desktop.window_frames(area, 10.);
            frames.sort_unstable_by_key(|(ordinal, _)| *ordinal);
            saved.frames = frames
                .into_iter()
                .map(|(_, r)| ax::integral_frame(r))
                .collect();
            saved.titles.truncate(2);
            saved.tiled = 2;
            subset.geometry = Some(saved);
            let subset_id = scene_library::save(defaults, "Dos puestos", &[subset])?;
            let extra_frame = geometry(extra)?;
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            app.restore_scene(&subset_id);
            let Some(RestorePhase::Ask(proposed)) = app.scene_restore.as_ref().map(|r| &r.phase)
            else {
                return Err("La carga no mostró el plan de retirada.".into());
            };
            let choices = app.scene_choices(&subset_id, proposed);
            if proposed.extra_count(&choices) != 1 || geometry(extra)? != extra_frame {
                return Err("El plan no comunicó la única retirada o actuó sin permiso.".into());
            }
            approve_fixture_scene(&mut app)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            let extra_window =
                ax::window_for_id(fixture_pid, extra).ok_or("Sin ventana sobrante")?;
            let subset_capture = manager.capture_scene(defaults)?;
            let subset_geometry = subset_capture.displays[0].geometry.as_ref().unwrap();
            if !ax::flag(extra_window.0, "AXMinimized")
                || subset_geometry.tiled != 2
                || subset_geometry.frames.len() != 2
                || !subset_geometry.groups.is_empty()
            {
                return Err("La escena no minimizó la ventana sobrante sin cerrarla.".into());
            }
            recover_fixture_window(fixture_pid, extra, &mut restore)?;
            if geometry(extra)? != extra_frame {
                return Err("Minimizar modificó el marco de la ventana sobrante.".into());
            }
            println!("PASS: la ventana sobrante se minimiza sin cerrarse ni cambiar su marco.");
            let floating = manager.capture_scene(defaults)?;
            let floating_id = scene_library::save(defaults, "Con flotante", &floating.displays)?;
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &saved_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            if manager.capture_scene(defaults)?.displays[0]
                .geometry
                .as_ref()
                .unwrap()
                .tiled
                != ids.len()
            {
                return Err("La escena completa no recuperó la ventana flotante.".into());
            }
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &floating_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            let mut roundtrip = manager.capture_scene(defaults)?;
            let recovered = roundtrip.displays.remove(0).geometry.unwrap();
            if recovered.tiled != 2
                || recovered.frames != floating.displays[0].geometry.as_ref().unwrap().frames
                || geometry(extra)? != extra_frame
            {
                return Err(
                    "La escena persistida no recuperó el marco ni el estado flotante.".into(),
                );
            }
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &saved_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            println!(
                "PASS: restauración persistida de marcos exactos, incluidas ventanas flotantes."
            );
            let group = manager.capture_scene_group_fixture(defaults, ids)?;
            let group_id = scene_library::save(defaults, "Con pestañas", &group.displays)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &saved_id)?;
            restore_fixture_scene(&mut app, &group_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            let recovered = manager.capture_scene(defaults)?;
            let expected = group.displays[0].geometry.as_ref().unwrap();
            if expected.tiled != 1
                || expected.groups != [vec![1, 0, 2]]
                || recovered.displays[0].geometry.as_ref() != Some(expected)
                || recovered.displays[0].distribution != group.displays[0].distribution
                || ids[1..]
                    .iter()
                    .any(|&id| ws::window_above(ids[0], id) != Some(true))
            {
                return Err("La escena no recuperó las tres posiciones de pestaña y el frente compositor de la activa central.".into());
            }
            let active = ax::window_for_id(fixture_pid, ids[0]).ok_or("Sin pestaña activa AX.")?;
            if !ax::request_minimize(active.0) {
                return Err("No se pudo minimizar la pestaña activa del fixture.".into());
            }
            let end = Instant::now() + Duration::from_secs(2);
            while ws::owned_visible_frame(fixture_pid, ids[0]).is_some()
                || !ax::flag(active.0, "AXMinimized")
            {
                if Instant::now() >= end {
                    return Err("No se confirmó la minimización de la pestaña activa.".into());
                }
                super::diagnostics::pump(0.04);
            }
            let during = manager.capture_scene(defaults)?;
            let remaining = during.displays[0].geometry.as_ref().unwrap();
            let active_title = &expected.titles[0];
            if remaining.tiled != 1
                || remaining.frames.len() != 2
                || remaining.groups.len() != 1
                || remaining.groups[0].len() != 2
                || remaining.titles.contains(active_title)
            {
                return Err("Guardar antes de reconciliar no conservó el grupo de dos pestañas aún visibles.".into());
            }
            recover_fixture_window(fixture_pid, ids[0], &mut restore)?;
            println!(
                "PASS: guardar con la pestaña activa recién minimizada conserva el hueco y las dos restantes."
            );
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &saved_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            println!(
                "PASS: tres pestañas reordenadas, activa central, mismo apilamiento compositor y marcos AX."
            );
            let mut empty = floating.displays[0].clone();
            empty.bundles.clear();
            empty.distribution.clear();
            let g = empty.geometry.as_mut().unwrap();
            g.frames.clear();
            g.titles.clear();
            g.tiled = 0;
            let empty_id = scene_library::save(defaults, "Pantalla vacía", &[empty])?;
            if ws::unconfirmed_offscreen(ids.iter().map(|&id| (fixture_pid, id))).is_none() {
                return Err(
                    "Quartz confundió las ventanas visibles con ventanas minimizadas.".into(),
                );
            }
            std::mem::swap(&mut app.tile_manager, &mut manager);
            restore_fixture_scene(&mut app, &empty_id)?;
            for &id in ids {
                let w = ax::window_for_id(fixture_pid, id)
                    .ok_or("Cerrar no equivale a vaciar la pantalla")?;
                if !ax::flag(w.0, "AXMinimized") {
                    return Err(format!("La escena vacía dejó el fixture {id} visible."));
                }
            }
            let (_, mut inverse) = app
                .tile_manager
                .start_scene_undo()?
                .ok_or("La escena vacía no dejó una organización que deshacer.")?;
            crate::tile_manager::close_diagnostics::finish_scene_fixture(
                &mut app.tile_manager,
                defaults,
                &mut inverse,
            )?;
            for &id in ids {
                if ws::owned_visible_frame(fixture_pid, id) != Some(geometry(id)?) {
                    return Err("Deshacer una escena vacía no devolvió la ventana original.".into());
                }
            }
            restore_fixture_scene(&mut app, &saved_id)?;
            std::mem::swap(&mut app.tile_manager, &mut manager);
            println!(
                "PASS: la escena vacía retira todas las ventanas compatibles de su pantalla sin cerrarlas."
            );
            let settled = ids
                .iter()
                .copied()
                .map(geometry)
                .collect::<Result<Vec<_>, _>>()?;
            // Topology notification arms the placement barrier without changing
            // the live displays of this fixture.
            manager.screens_changed();
            panel.populate(None, target);
            text(panel.name, "Durante la reentrada");
            panel.save_scene(defaults, &mut manager)?;
            let status: Retained<NSString> = msg_send![panel.status, stringValue];
            if status.to_string()
                != tr("Escena guardada. Está disponible en el selector de plantillas.")
                || panel.selected().map(|entry| entry.name.as_str()) != Some("Durante la reentrada")
            {
                return Err("El panel no confirmó ni seleccionó la escena recién guardada.".into());
            }
            let pending = manager.review_scene(
                defaults,
                &panel
                    .selected()
                    .ok_or("Escena no guardada durante la reentrada.")?
                    .displays,
            )?;
            let selection: Vec<_> = ids.iter().rev().copied().map(Some).collect();
            if manager
                .prepare_scene(defaults, &pending, &selection)
                .err()
                .as_deref()
                != Some(tr("Espera a que termine el cambio de escritorio."))
            {
                return Err("Aplicar no respetó la barrera de colocación.".into());
            }
            app.scenes = Some(std::mem::replace(&mut panel, Panel::new(target)));
            std::mem::swap(&mut app.tile_manager, &mut manager);
            app.restore_scene(&subset_id);
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            super::diagnostics::pump(0.2);
            let pending = APP.with(|cell| {
                let app = cell.borrow();
                matches!(
                    app.as_ref()
                        .and_then(|a| a.scene_restore.as_ref())
                        .map(|r| &r.phase),
                    Some(RestorePhase::Settling { .. })
                )
            });
            if !pending {
                return Err("La carga rápida se perdió durante la reentrada.".into());
            }
            crate::tile_manager::save(defaults, "tile.enabled", 0);
            super::diagnostics::pump(0.2);
            let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
            if app.scene_restore.is_some() {
                return Err("Desactivar el mosaico no canceló la escena pendiente.".into());
            }
            for (&id, frame) in ids.iter().zip(settled) {
                if geometry(id)? != frame {
                    return Err("Guardar o revisar durante la reentrada movió una ventana.".into());
                }
            }
            crate::tile_manager::save(defaults, "tile.enabled", 1);
            app.restore_scene(&subset_id);
            APP.with(|cell| *cell.borrow_mut() = Some(app));
            let answered = scene_alert_reply(1000, None);
            let end = Instant::now() + Duration::from_secs(4);
            while Instant::now() < end {
                with_app(|a| {
                    crate::tile_manager::close_diagnostics::observe_scene_reentry(
                        &mut a.tile_manager,
                        defaults,
                    );
                });
                super::diagnostics::pump(0.09);
                if APP.with(|cell| cell.borrow().as_ref().unwrap().scene_restore.is_none()) {
                    break;
                }
            }
            let mut app = APP.with(|cell| cell.borrow_mut().take()).unwrap();
            std::mem::swap(&mut app.tile_manager, &mut manager);
            panel = app.scenes.take().unwrap();
            if !answered.get()
                || app.scene_restore.is_some()
                || manager.capture_scene(defaults)?.displays[0]
                    .geometry
                    .as_ref()
                    .unwrap()
                    .tiled
                    != 2
            {
                return Err(
                    "La carga pendiente no se aplicó al estabilizarse el escritorio.".into(),
                );
            }
            println!(
                "PASS: carga aplazada durante la reentrada, cancelación sin escrituras y aplicación al estabilizarse el escritorio."
            );
            Ok(())
        })();
        let _: () = msg_send![&panel.window, orderOut:ptr::null::<AnyObject>()];
        let _: () = msg_send![&prefs, removePersistentDomainForName:&*suite];
        result
    }
}
