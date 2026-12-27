//! Isolated tab workflows: elevated disposable windows, never user tiles.
use super::diagnostics::{Fixture, pump};
use super::*;
use objc2::runtime::Bool;
use objc2_foundation::ns_string;
use std::{
    cell::{Cell, RefCell},
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

const UPDATED_TITLE: &str = "AMSpace · nuevo título del fixture";

thread_local! {
    static WINDOWS: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
    static ALLOW_CLOSE: Cell<bool> = const { Cell::new(false) };
    static DELAY_CLOSE: Cell<bool> = const { Cell::new(false) };
}

extern "C-unwind" fn should_close(_: Obj, _: Sel, _: Obj) -> Bool {
    if DELAY_CLOSE.replace(false) {
        // AX can give up on the reply while the target finishes the action.
        std::thread::sleep(Duration::from_millis(420));
    }
    if ALLOW_CLOSE.get() {
        Bool::YES
    } else {
        Bool::NO
    }
}

extern "C-unwind" fn command(_: Obj, _: Sel, value: Obj) {
    let command = unsafe { (&*(value as *const NSString)).to_string() };
    WINDOWS.with(|windows| unsafe {
        let mut windows = windows.borrow_mut();
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        match command.as_str() {
            "slow-once" => {
                println!("OK");
                let _ = std::io::stdout().flush();
                std::thread::sleep(Duration::from_millis(700));
                return;
            }
            "allow" => ALLOW_CLOSE.set(true),
            "delay-close-once" => DELAY_CLOSE.set(true),
            "disable-close" | "enable-close" => {
                let button: Obj = msg_send![&*windows[0], standardWindowButton:0usize];
                let _: () = msg_send![button, setEnabled:command == "enable-close"];
            }
            "show-empty-sheet" => {
                let parent = &**windows.last().unwrap();
                let sheet = crate::ui::window(rect(0., 0., 180., 72.), 1);
                let _: () = msg_send![&sheet, setTitle:ns_string!("AMSpace")];
                let _: () = msg_send![parent, beginSheet:&*sheet, completionHandler:ptr::null::<AnyObject>()];
            }
            "end-empty-sheet" => {
                let parent = &**windows.last().unwrap();
                let sheet: Obj = msg_send![parent, attachedSheet];
                if !sheet.is_null() {
                    let _: () = msg_send![parent, endSheet:sheet, returnCode:0isize];
                }
            }
            "focus-last" => {
                let _: () = msg_send![app, activateIgnoringOtherApps:true];
                let _: () = msg_send![&**windows.last().unwrap(), makeKeyAndOrderFront:ptr::null::<AnyObject>()];
            }
            "rename" => {
                let _: () = msg_send![&*windows[0], setTitle:&*NSString::from_str(UPDATED_TITLE)];
            }
            "geometry" => {
                let mut frame:NSRect=msg_send![&*windows[0],frame];
                frame.origin.x+=9.;frame.size.width+=17.;
                let _:()=msg_send![&*windows[0],setFrame:frame,display:true];
            }
            "new" => {
                let frame=rect(240.,240.,360.,250.);
                let new:Allocated<AnyObject>=msg_send![class!(NSWindow),alloc];
                let new:Retained<AnyObject>=msg_send![new,initWithContentRect:frame,styleMask:15usize,backing:2usize,defer:false];
                let _:()=msg_send![&new,setReleasedWhenClosed:false];
                let _:()=msg_send![&new,setTabbingMode:2isize];
                let _:()=msg_send![&new,setLevel:3isize];
                let _:()=msg_send![&new,orderFrontRegardless];
                let id:isize=msg_send![&new,windowNumber];
                windows.push(new);
                println!("OK\n{id}");
                let _ = std::io::stdout().flush();
                return;
            }
            "minimize" => {
                let _: () = msg_send![&*windows[0], miniaturize:ptr::null::<AnyObject>()];
            }
            "restore" => {
                let _: () = msg_send![&*windows[0], deminiaturize:ptr::null::<AnyObject>()];
            }
            "hide" => {
                let _: () = msg_send![app, hide:ptr::null::<AnyObject>()];
            }
            "show" => {
                let _: () = msg_send![app, unhideWithoutActivation];
                for window in windows.iter() {
                    let _: () = msg_send![&**window, orderFrontRegardless];
                }
            }
            _ => {
                let Some(id) = command.strip_prefix("restore-scene:").and_then(|s| s.parse::<isize>().ok()) else {
                    return;
                };
                let Some(window) = windows.iter().find(|w| {
                    let number: isize = msg_send![&***w, windowNumber];
                    number == id
                }) else {
                    println!("No existe la ventana {id}");
                    let _ = std::io::stdout().flush();
                    return;
                };
                let _: () = msg_send![&**window, deminiaturize:ptr::null::<AnyObject>()];
            }
        }
        println!("OK");
        let _ = std::io::stdout().flush();
    });
}

extern "C-unwind" fn fixture_ready(_: Obj, _: Sel, _: Obj) {
    WINDOWS.with_borrow(|windows| unsafe {
        let mut output = std::io::stdout().lock();
        for window in windows {
            let id: isize = msg_send![window, windowNumber];
            let _ = write!(output, "{id} ");
        }
        let _ = writeln!(output);
        let _ = output.flush();
    });
}

pub(crate) fn scene_fixture_desktops() -> Vec<Workspace> {
    let mut desktops = spaces::visible_desktops();
    let screens: Obj = unsafe { msg_send![class!(NSScreen), screens] };
    let primary: Obj = unsafe { msg_send![screens, firstObject] };
    if primary.is_null() {
        return Vec::new();
    }
    let desc: Obj = unsafe { msg_send![primary, deviceDescription] };
    let number: Obj = unsafe { msg_send![desc,objectForKey:ns_string!("NSScreenNumber")] };
    let id: u32 = unsafe { msg_send![number, unsignedIntValue] };
    if !desktops.iter().any(|key| key.0 == id) {
        return Vec::new();
    }
    desktops.sort_by_key(|key| key.0 != id);
    desktops
}

pub fn run_fixture() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(180));
        unsafe { libc::_exit(0) }
    });
    unsafe {
        let four_windows = std::env::args().any(|arg| arg == "--shared-app-tabs");
        let mixed = std::env::args().any(|arg| arg == "--mixed-app-tabs");
        let fixed = std::env::args().any(|arg| arg == "--float-overlap-fixture");
        let manual = std::env::args().any(|arg| arg == "--resizable-float");
        let scene = std::env::args().any(|arg| arg == "--scene-fixture");
        let cold = std::env::args().any(|arg| arg == "--cold-drag-fixture");
        let isolated = std::env::args().any(|arg| arg == "--isolated-first-drag");
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, setActivationPolicy:if cold || four_windows || mixed || fixed || scene { 0isize } else { 1isize }];
        let _: () = msg_send![app, finishLaunching];
        let mut builder = ClassBuilder::new(c"AMSpaceCloseFixture", class!(NSObject)).unwrap();
        builder.add_method(
            sel!(windowShouldClose:),
            should_close as extern "C-unwind" fn(Obj, Sel, Obj) -> Bool,
        );
        builder.add_method(
            sel!(fixtureCommand:),
            command as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        builder.add_method(
            sel!(fixtureReady:),
            fixture_ready as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        let delegate: Retained<AnyObject> = msg_send![builder.register(), new];
        // The primary monitor may be occupied by a fullscreen app. Put the
        // disposable windows on a monitor with an actual visible desktop.
        let desktops = if scene {
            scene_fixture_desktops()
        } else {
            spaces::visible_desktops()
        };
        let areas: Vec<_> = desktops
            .into_iter()
            .filter_map(|(display, _)| area(display))
            .collect();
        let two_displays = std::env::args().any(|arg| arg == "--second-scene-display");
        let count = if two_displays {
            5
        } else if four_windows {
            4
        } else if mixed {
            2
        } else {
            3
        };
        WINDOWS.with(|windows| {
            let mut windows = windows.borrow_mut();
            for index in 0..count {
                let fixture_origin = areas.get(usize::from(two_displays && index >= 3)).map_or((200., 220.), |r| {
                    (
                        r.origin.x + 100.,
                        primary_height() - r.origin.y - r.size.height + 100.,
                    )
                });
                let window: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
                let frame = rect(
                    fixture_origin.0 + 40. * index as f64,
                    fixture_origin.1,
                    420.,
                    280.,
                );
                let window: Retained<AnyObject> = msg_send![window, initWithContentRect:frame, styleMask:if fixed && !manual { 3usize } else { 15usize }, backing:2usize, defer:false];
                let _: () = msg_send![&window, setReleasedWhenClosed:false];
                // Floating in AMSpace is independent of the AppKit window level.
                // Both kinds of document use the normal level for Dock transfers.
                let _: () = msg_send![&window, setLevel:if (cold && !isolated) || fixed { 0isize } else { 3isize }];
                let _: () = msg_send![&window, setTabbingMode:2isize];
                let _: () = msg_send![&window, setDelegate:&*delegate];
                let _: () = msg_send![&window, setTitle:&*NSString::from_str(&format!("AMSpace · cierre temporal {index}"))];
                let _: () = msg_send![&window, orderFrontRegardless];
                if two_displays {
                    let global: NSRect = msg_send![&window, frameRectForContentRect:frame];
                    let _: () = msg_send![&window, setFrame:global, display:false];
                }
                windows.push(window);
            }
        });
        let target = Retained::as_ptr(&delegate) as usize;
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                objc2::rc::autoreleasepool(|_| {
                    let value = NSString::from_str(&line);
                    let _: () = msg_send![target as Obj, performSelectorOnMainThread:sel!(fixtureCommand:), withObject:&*value, waitUntilDone:true];
                });
            }
        });
        // Signal after AppKit has entered its event loop, not as soon as the
        // windows have numbers: AX requests need a serviceable owner.
        let _: () = msg_send![&delegate, performSelector:sel!(fixtureReady:), withObject:ptr::null::<AnyObject>(), afterDelay:0f64];
        let _: () = msg_send![app, run];
    }
}

struct RestoreFocus(Option<Retained<AnyObject>>);
impl Drop for RestoreFocus {
    fn drop(&mut self) {
        if let Some(app) = &self.0 {
            unsafe {
                let _: bool = msg_send![&**app, activateWithOptions:0usize];
            }
        }
    }
}

/// Admit only AX windows of the disposable launch fixture to the isolated manager.
pub(crate) fn admit_launched_fixture(manager: &mut Manager, pid: i32, area: NSRect) -> Vec<u32> {
    let mut ids = Vec::new();
    for (id, element) in ax::application_windows(pid).unwrap_or_default() {
        let Some((position, size)) = ax::geometry(element.0) else {
            continue;
        };
        let frame = NSRect::new(position, size);
        let Some(space) = spaces::visible_desktops().into_iter().find(|key| {
            spaces::window_space(id) == Some(key.1)
                && self::area(key.0) == Some(area)
                && overlap(frame, area) > 0.
        }) else {
            continue;
        };
        if let std::collections::hash_map::Entry::Vacant(slot) = manager.windows.entry(id) {
            slot.insert(Managed {
                pid,
                space,
                original: frame,
                original_area: area,
                element,
            });
            manager.floating.insert(id);
        }
        ids.push(id);
    }
    ids.sort_unstable();
    ids
}

pub(crate) fn observe_scene_reentry(manager: &mut Manager, defaults: Obj) {
    if manager.space_reentry.is_some() {
        let active = manager.active_areas.clone();
        let sample = manager.reentry_sample(defaults, &active);
        manager.observe_reentry(sample, Instant::now());
    }
}

pub(crate) fn apply_scene_fixture(
    manager: &mut Manager,
    defaults: Obj,
    review: &scenes::SceneReview,
    choices: &[Option<u32>],
) -> Result<(), String> {
    let mut apply = manager.prepare_scene(defaults, review, choices)?;
    finish_scene_fixture(manager, defaults, &mut apply)
}

pub(crate) fn finish_scene_fixture(
    manager: &mut Manager,
    defaults: Obj,
    apply: &mut scenes::SceneApply,
) -> Result<(), String> {
    while let Some(after) = manager.step_scene(defaults, apply)? {
        pump(after.as_secs_f64().max(0.001));
    }
    Ok(())
}

fn check_scene_interruption(
    manager: &mut Manager,
    defaults: Obj,
    review: &scenes::SceneReview,
    choices: &[Option<u32>],
) -> Result<(), String> {
    let original = choices
        .iter()
        .flatten()
        .map(|id| {
            let w = &manager.windows[id];
            let frame =
                ws::owned_visible_frame(w.pid, *id).ok_or("Sin marco inicial del fixture")?;
            let space = spaces::window_space(*id).ok_or("Sin Space inicial del fixture")?;
            Ok((*id, w.pid, frame, space))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut apply = manager.prepare_scene(defaults, review, choices)?;
    // The transaction may need more than one run-loop turn to issue its
    // first write. Interrupt after that write, not merely after preparation.
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if original.iter().any(|&(id, pid, frame, _)| {
            ws::owned_visible_frame(pid, id).is_some_and(|current| current != frame)
        }) {
            break;
        }
        if Instant::now() >= deadline {
            return Err("La interrupción no llegó después de un cambio físico".into());
        }
        if manager.step_scene(defaults, &mut apply)?.is_none() {
            return Err("La escena terminó antes de la interrupción de prueba".into());
        }
        pump(0.01);
    }
    apply.cancel("Interrupción deliberada del fixture.".into());
    let failure = finish_scene_fixture(manager, defaults, &mut apply)
        .err()
        .ok_or("La escena interrumpida informó éxito")?;
    for (id, pid, frame, space) in original {
        let w = &manager.windows[&id];
        if ax::geometry(w.element.0).map(|(p, s)| NSRect::new(p, s)) != Some(frame)
            || ws::owned_visible_frame(pid, id) != Some(frame)
            || spaces::window_space(id) != Some(space)
        {
            return Err(format!(
                "La recuperación no devolvió el fixture {id} a {frame:?}/{space}: AX {:?}, WS {:?}, Space {:?}; {failure}",
                ax::geometry(w.element.0),
                ws::owned_visible_frame(pid, id),
                spaces::window_space(id)
            ));
        }
    }
    println!(
        "PASS: interrumpir la colocación recupera los marcos y Spaces iniciales de la principal."
    );
    Ok(())
}

fn check_scene_displays(
    manager: &mut Manager,
    pid: i32,
    ids: &[u32],
    first: Workspace,
) -> Result<(), String> {
    let areas: Vec<_> = spaces::visible_desktops()
        .into_iter()
        .filter_map(|key| Some((key, area(key.0)?)))
        .collect();
    let mut second = None;
    for &id in &ids[3..] {
        let element = ax::window_for_id(pid, id).ok_or("Falta la ventana AX del otro monitor")?;
        let (p, s) = ax::geometry(element.0).ok_or("Sin geometría del otro monitor")?;
        let frame = NSRect::new(p, s);
        let native = spaces::window_space(id).ok_or("Sin Space de la segunda ventana")?;
        let key = workspace_at_frame(native, frame, &areas)
            .filter(|key| key.0 != first.0 && second.is_none_or(|other| *key == other))
            .ok_or("El fixture no apareció en la segunda pantalla física")?;
        second = Some(key);
        let original_area = area(key.0).ok_or("Sin área útil del otro monitor")?;
        manager.windows.insert(
            id,
            Managed {
                pid,
                space: key,
                original: frame,
                original_area,
                element,
            },
        );
    }
    let second = second.ok_or("Se necesitan dos pantallas para este escenario")?;
    let mut desktop = Desktop::configured(Layout::Spiral, None);
    let area = area(second.0).ok_or("Sin área útil del otro monitor")?;
    desktop.reconcile_at(&ids[3..], area, 10., None);
    manager.desktops.insert(second, desktop);
    let mut expected = Vec::with_capacity(ids.len());
    for (key, distribution) in [
        (first, "2 4 3 0 0 h0.3335 w0 h0.5 w1 w2"),
        (second, "2 3 2 0 0 v0.725 w0 w1"),
    ] {
        let desktop = manager.desktops.get_mut(&key).unwrap();
        if !desktop.restore_distribution(distribution) {
            return Err("No se pudo preparar el reparto asimétrico del fixture".into());
        }
        let area = areas.iter().find(|(k, _)| *k == key).unwrap().1;
        for (id, target) in desktop.window_frames(area, 10.) {
            let window = manager.windows[&id].element.0;
            if !ax::set_frame(window, target) {
                return Err("No se pudo preparar el marco inicial del fixture".into());
            }
            let (p, s) = ax::geometry(window).ok_or("Sin marco antes de guardar")?;
            let frame = NSRect::new(p, s);
            if frame != ax::integral_frame(target) {
                return Err("El fixture no alcanzó el marco inicial".into());
            }
            expected.push((id, key, frame));
        }
    }
    unsafe {
        let suite = NSString::from_str(&format!("amspace.scene-displays.{}", std::process::id()));
        let alloc: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        let prefs: Retained<AnyObject> = msg_send![alloc, initWithSuiteName:&*suite];
        let defaults = Retained::as_ptr(&prefs) as Obj;
        save(defaults, "tile.enabled", 1);
        let result: Result<(), String> = (|| {
            let capture = manager.capture_scene(defaults)?;
            let uuid = spaces::display_uuid(first.0).ok_or("Sin UUID principal")?;
            if capture.displays.len() != 1
                || capture.displays[0].uuid != uuid
                || capture.windows.len() != 3
                || capture.windows.iter().any(|w| !ids[..3].contains(&w.id))
            {
                return Err("La escena no aisló los tres puestos de la pantalla principal.".into());
            }
            let id = crate::scene_library::save(defaults, "Solo principal", &capture.displays)?;
            let scene =
                crate::scene_library::entry(defaults, &id).ok_or("Falta la escena persistida")?;
            let metadata = spaces::settings_desktops();
            let saved_space = metadata
                .iter()
                .find(|d| d.display_id == Some(first.0) && d.id == first.1)
                .and_then(|d| d.uuid.as_deref())
                .ok_or("Sin identidad de escritorio principal")?;
            if scene.displays[0].desktop_uuid.as_deref() != Some(saved_space) {
                return Err("Se perdió la identidad del escritorio principal.".into());
            }
            // Same persisted format on a replacement main display: portable
            // captures follow the current main, legacy captures cannot guess.
            let mut foreign = scene.clone();
            foreign.displays[0].uuid = "absent-fixture-monitor".into();
            let portable = manager.review_entry(defaults, &foreign)?;
            if manager.review_scene(defaults, &foreign.displays).is_ok()
                || crate::ui::diagnostics::quick_choices(&portable, None)
                    .iter()
                    .flatten()
                    .count()
                    != 3
            {
                return Err("La compatibilidad confundió una variante portátil con una pantalla antigua ausente.".into());
            }
            let review = manager.review_entry(defaults, &scene)?;
            let choices = crate::ui::diagnostics::quick_choices(&review, None);
            if choices.len() != 3
                || choices
                    .iter()
                    .any(|id| id.is_none_or(|id| !ids[..3].contains(&id)))
                || review.extra_count(&choices) != 0
            {
                return Err(
                    "El plan incluyó o trató como sobrantes ventanas de la secundaria.".into(),
                );
            }
            let absent = choices[0].ok_or("Falta la primera ventana del fixture")?;
            let held = manager.windows.remove(&absent).unwrap();
            let partial = manager.review_scene(defaults, &scene.displays)?;
            let partial = crate::ui::diagnostics::quick_choices(&partial, None);
            if partial.iter().filter(|slot| slot.is_none()).count() != 1
                || partial.iter().flatten().any(|id| ids[3..].contains(id))
            {
                return Err("Un puesto vacío tomó la ventana del otro monitor".into());
            }
            manager.windows.insert(absent, held);
            let mut before_scene = Vec::new();
            for &(id, key, frame) in &expected {
                if key != first {
                    continue;
                }
                let w = &manager.windows[&id];
                let p = frame.origin;
                let s = frame.size;
                let drifted = rect(p.x + 12., p.y + 14., s.width - 28., s.height - 44.);
                if !ax::set_frame(w.element.0, drifted) {
                    return Err("No se pudo desplazar la ventana de prueba".into());
                }
                before_scene.push((id, drifted));
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while !before_scene.iter().all(|&(id, want)| {
                ws::owned_visible_frame(pid, id) == Some(want)
                    && ax::geometry(manager.windows[&id].element.0).map(|(p, s)| NSRect::new(p, s))
                        == Some(want)
            }) {
                if Instant::now() >= deadline {
                    return Err(
                        "El compositor no confirmó el desplazamiento previo a la prueba.".into(),
                    );
                }
                pump(0.01);
            }
            let review = manager.review_scene(defaults, &scene.displays)?;
            check_scene_interruption(manager, defaults, &review, &choices)?;
            let review = manager
                .review_scene(defaults, &scene.displays)
                .map_err(|e| format!("Revisión después de cancelar: {e}"))?;
            let mut placement = Box::new(
                manager
                    .prepare_scene(defaults, &review, &choices)
                    .map_err(|e| format!("Preparación después de cancelar: {e}"))?,
            );
            finish_scene_fixture(manager, defaults, &mut placement)
                .map_err(|e| format!("Aplicación después de cancelar: {e}"))?;
            manager.remember_scene(scene.clone(), placement);
            // An independent AX edit between apply and undo must survive.
            let (changed, original) = before_scene[0];
            let target = expected.iter().find(|(id, _, _)| *id == changed).unwrap().2;
            let element = manager.windows[&changed].element.0;
            let confirmed_edit = |frame| {
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    if ws::owned_visible_frame(pid, changed) == Some(frame)
                        && ax::geometry(element).map(|(p, s)| NSRect::new(p, s)) == Some(frame)
                    {
                        return true;
                    }
                    if Instant::now() >= deadline {
                        return false;
                    }
                    pump(0.01);
                }
            };
            if !ax::set_frame(element, original)
                || !confirmed_edit(original)
                || manager.start_scene_undo().is_ok()
                || ax::geometry(element).map(|(p, s)| NSRect::new(p, s)) != Some(original)
            {
                return Err(
                    "Deshacer no respetó un desplazamiento posterior de la ventana.".into(),
                );
            }
            if !ax::set_frame(element, target) || !confirmed_edit(target) {
                return Err("No se pudo reponer la ventana fixture.".into());
            }
            let (_, mut inverse) = manager
                .start_scene_undo()
                .map_err(|e| format!("Preparación de deshacer: {e}"))?
                .ok_or("No se conservó la organización previa.")?;
            finish_scene_fixture(manager, defaults, &mut inverse)
                .map_err(|e| format!("Confirmación de deshacer: {e}"))?;
            for (id, frame) in before_scene {
                if ws::owned_visible_frame(pid, id) != Some(frame)
                    || ax::geometry(manager.windows[&id].element.0).map(|(p, s)| NSRect::new(p, s))
                        != Some(frame)
                {
                    return Err("Deshacer no recuperó el marco de la ventana.".into());
                }
            }
            let review = manager
                .review_scene(defaults, &scene.displays)
                .map_err(|e| format!("Revisión después de deshacer: {e}"))?;
            apply_scene_fixture(manager, defaults, &review, &choices)
                .map_err(|e| format!("Aplicación después de deshacer: {e}"))?;
            println!(
                "PASS: Deshacer rechazó una edición posterior y restituyó tres marcos confirmados sin abrir ni cerrar apps."
            );
            for (id, key, frame) in expected {
                let w = &manager.windows[&id];
                let (p, s) = ax::geometry(w.element.0).ok_or("Sin marco final")?;
                let space = spaces::window_space(id).ok_or("Sin Space final")?;
                let actual = NSRect::new(p, s);
                let initial = if ids[..3].contains(&id) {
                    first
                } else {
                    second
                };
                if workspace_at_frame(space, actual, &areas) != Some(key)
                    || actual != frame
                    || key != initial
                    || ws::owned_visible_frame(pid, id) != Some(frame)
                    || ax::flag(w.element.0, "AXMinimized")
                {
                    return Err(format!(
                        "La escena no recuperó monitor, Space y marco de {id}"
                    ));
                }
            }
            println!(
                "PASS: tres ventanas guardadas y restauradas en la principal {first:?}; dos ventanas de la misma app mantuvieron marco, visibilidad y escritorio en la secundaria {second:?}."
            );
            let disabled = format!("tile.off.{}", first.1);
            save(defaults, &disabled, 1);
            let captured = manager.capture_scene(defaults)?;
            let floating = captured
                .displays
                .iter()
                .find(|d| d.uuid == uuid)
                .ok_or("Se perdió la principal sin mosaico.")?;
            let g = floating
                .geometry
                .as_ref()
                .ok_or("Sin geometría del monitor sin mosaico.")?;
            if g.tiled != 0 || g.frames.len() != 3 || !g.groups.is_empty() {
                return Err(
                    "La principal sin mosaico no se guardó como tres ventanas flotantes.".into(),
                );
            }
            let id = crate::scene_library::save(
                defaults,
                "Monitor flotante",
                std::slice::from_ref(floating),
            )?;
            let entry = crate::scene_library::entry(defaults, &id)
                .ok_or("No se leyó el monitor flotante.")?;
            for &id in &ids[..3] {
                let w = &manager.windows[&id];
                let (p, s) = ax::geometry(w.element.0).ok_or("Sin marco flotante")?;
                if !ax::set_frame(w.element.0, rect(p.x + 12., p.y + 13., s.width, s.height)) {
                    return Err("No se pudo desplazar el fixture flotante.".into());
                }
            }
            let review = manager.review_scene(defaults, &entry.displays)?;
            let choices = crate::ui::diagnostics::quick_choices(&review, None);
            apply_scene_fixture(manager, defaults, &review, &choices)?;
            let recovered = manager.capture_scene(defaults)?;
            if recovered
                .displays
                .iter()
                .find(|d| d.uuid == uuid)
                .and_then(|d| d.geometry.as_ref())
                != Some(g)
                || pref(defaults, &disabled) != 1
            {
                return Err(
                    "La escena no recuperó las flotantes o reactivó el mosaico del monitor.".into(),
                );
            }
            println!(
                "PASS: captura y restauración de flotantes en un monitor con el mosaico desactivado."
            );
            Ok(())
        })();
        let _: () = msg_send![&prefs, removePersistentDomainForName:&*suite];
        result?;
    }
    manager.desktops.remove(&second);
    for id in &ids[3..] {
        manager.forget_window(*id);
    }
    Ok(())
}

fn front_pid() -> i32 {
    unsafe {
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let front: Obj = msg_send![workspace, frontmostApplication];
        msg_send![front, processIdentifier]
    }
}

fn check_mixed_app_tabs() -> Result<(), String> {
    fn spawn() -> Result<(Fixture, [u32; 2]), String> {
        let mut fixture = Fixture(
            Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
                .args(["--tab-close-fixture", "--mixed-app-tabs"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?,
        );
        let mut line = String::new();
        BufReader::new(fixture.0.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        let ids = line
            .split_whitespace()
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
            .try_into()
            .map_err(|_| "El fixture no creó dos ventanas")?;
        Ok((fixture, ids))
    }

    let (shared, [hidden, chosen]) = spawn()?;
    let (mut other, [cover, previous]) = spawn()?;
    let shared_pid = shared.0.id() as i32;
    let other_pid = other.0.id() as i32;
    let ids = [hidden, cover, chosen, previous];
    let space_id = spaces::window_space(hidden).ok_or("Sin Space para el fixture")?;
    let (space, frame) = spaces::visible_desktops()
        .into_iter()
        .filter(|key| key.1 == space_id)
        .find_map(|key| Some((key, area(key.0)?)))
        .ok_or("Sin área útil para el fixture")?;
    let mut manager = Manager::default();
    manager.active_areas.push((space, frame));
    let mut desktop = Desktop::configured(Layout::Spiral, None);
    desktop.reconcile_at(&ids, frame, 10., None);
    for (member, active) in [(hidden, cover), (chosen, previous)] {
        desktop = desktop
            .proposed_drop(active, DropIntent::Group(member), frame, 10.)
            .ok_or("No se pudieron crear los grupos mixtos")?;
    }
    let frames = desktop.window_frames(frame, 10.);
    for (id, target) in frames
        .iter()
        .copied()
        .chain(hidden_tab_frames(&desktop, &frames))
    {
        let pid = if id == hidden || id == chosen {
            shared_pid
        } else {
            other_pid
        };
        // The fixture prints its WindowServer IDs before AX necessarily
        // publishes both windows. Wait only for this exact PID/ID at startup.
        let deadline = Instant::now() + Duration::from_secs(2);
        let element = loop {
            if let Some(element) = ax::window_for_id(pid, id) {
                break element;
            }
            if Instant::now() >= deadline {
                return Err(format!("AX no publicó la ventana {id} del fixture {pid}."));
            }
            pump(0.05);
        };
        if !ax::set_frame(element.0, target) {
            return Err("No se pudo superponer el fixture".into());
        }
        let (position, size) = ax::geometry(element.0).ok_or("Sin geometría de la pestaña")?;
        if !near(NSRect::new(position, size), target) {
            return Err("La ventana desechable no alcanzó el marco de su grupo".into());
        }
        manager.windows.insert(
            id,
            Managed {
                pid,
                space,
                original: target,
                original_area: frame,
                element,
            },
        );
    }
    manager.desktops.insert(space, desktop);
    if !ax::raise(manager.windows[&cover].element.0) {
        return Err("No se pudo cubrir la pestaña inactiva".into());
    }
    writeln!(other.0.stdin.as_mut().unwrap(), "focus-last").map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(other.0.stdout.as_mut().unwrap())
        .read_line(&mut reply)
        .map_err(|e| e.to_string())?;
    pump(0.15);
    if reply.trim() != "OK"
        || front_pid() == shared_pid
        || ax::focused_id(other_pid) != Some(previous)
        || ws::window_above(cover, hidden) != Some(true)
        || ws::window_above(previous, chosen) != Some(true)
    {
        return Err("El fixture no empezó con las dos pestañas compartidas detrás".into());
    }
    crate::ui::diagnostics::check_tab_focus_click(&mut manager, shared_pid, hidden, chosen)?;
    pump(0.3);
    if ws::window_above(chosen, previous) != Some(true) {
        return Err("La pestaña elegida no quedó encima en el segundo bloque".into());
    }
    if manager.desktops[&space].tab_role(chosen) != Some(true) {
        return Err("El modelo del segundo bloque no seleccionó la pestaña elegida".into());
    }
    if manager.desktops[&space].tab_role(cover) != Some(true)
        || ws::window_above(cover, hidden) != Some(true)
    {
        return Err(
            "La otra ventana de la aplicación tapó la pestaña activa del primer bloque".into(),
        );
    }
    println!("PASS: la pestaña elegida subió en su bloque y la otra del mismo PID siguió detrás.");
    // All writes below are restricted to the two disposable owners.
    let mut plain = Desktop::configured(Layout::Spiral, None);
    plain.reconcile_at(&[chosen, cover, previous], frame, 10., None);
    manager.desktops.insert(space, plain);
    let menu = manager
        .stack_menu(shared_pid, chosen)
        .ok_or("Falta menú de apilado entre apps")?;
    let index = menu
        .targets
        .iter()
        .position(|(pid, t)| *pid == other_pid && t.id == cover)
        .ok_or("Falta la otra aplicación")?;
    crate::ui::check_stack_popup(&menu, index)?;
    manager.stack_selected(&menu, index, crate::ui::focused_tile)?;
    let result = &manager.desktops[&space];
    if !result
        .tab_strip(chosen)
        .is_some_and(|(members, _)| members.contains(&cover))
        || !result.order.contains(&previous)
    {
        return Err("Apilado entre aplicaciones incorrecto".into());
    }
    let frames = result.window_frames(frame, 10.);
    let targets = frames
        .iter()
        .copied()
        .chain(hidden_tab_frames(result, &frames))
        .collect::<Vec<_>>();
    if targets.len() != 3
        || targets
            .iter()
            .any(|(id, _)| ![chosen, cover, previous].contains(id))
    {
        return Err("Destino fuera de la prueba de apilado".into());
    }
    while manager.drain_direct() {}
    let deadline = Instant::now() + Duration::from_secs(2);
    while !targets.iter().all(|(id, r)| {
        ws::bounds(*id).is_some_and(|actual| near(actual, *r))
            && ax::geometry(manager.windows[id].element.0)
                .is_some_and(|(p, s)| near(NSRect::new(p, s), *r))
    }) {
        if Instant::now() >= deadline {
            return Err("No se confirmó la geometría del apilado entre apps".into());
        }
        pump(0.01);
    }
    println!(
        "PASS: apilar sin movimiento entre dos procesos con tres ventanas conservó el otro hueco."
    );
    Ok(())
}

fn check_shared_app_tabs(
    manager: &mut Manager,
    ids: &[u32],
    pid: i32,
    space: Workspace,
    area: NSRect,
) -> Result<(), String> {
    let mut desktop = Desktop::configured(Layout::Spiral, None);
    desktop.reconcile_at(ids, area, 10., None);
    for pair in ids.chunks_exact(2) {
        desktop = desktop
            .proposed_drop(pair[1], DropIntent::Group(pair[0]), area, 10.)
            .ok_or("No se pudieron preparar los dos grupos de la misma app")?;
    }
    manager.desktops.insert(space, desktop);
    let current_focus = || (front_pid(), ax::focused_id(pid));
    if ax::focused_id(pid) != Some(ids[3]) {
        return Err("El fixture no obtuvo el foco inicial en el segundo grupo".into());
    }
    crate::ui::diagnostics::check_tab_focus_click(manager, pid, ids[3], ids[0])?;
    for (chosen, other) in [(ids[0], ids[3]), (ids[2], ids[0]), (ids[1], ids[2])] {
        if chosen != ids[0] {
            if !manager.activate_tab(chosen) {
                return Err(format!("Pestaña rechazada: {chosen}"));
            }
            let deadline = Instant::now() + Duration::from_millis(150);
            while current_focus() != (pid, Some(chosen)) {
                if Instant::now() >= deadline {
                    return Err(format!("La pestaña {chosen} no recibió foco de teclado"));
                }
                pump(0.01);
            }
        }
        let desktop = &manager.desktops[&space];
        if desktop.tab_role(chosen) != Some(true) || desktop.tab_role(other) != Some(true) {
            return Err("La selección cambió la pestaña activa del otro grupo".into());
        }
    }
    println!("PASS: foco AX por ventana y selección independiente en dos grupos del mismo PID.");
    Ok(())
}

fn check_template_undo(
    manager: &mut Manager,
    key: Workspace,
    area: NSRect,
    ids: &[u32],
) -> Result<(), String> {
    let key_name = NSString::from_str(&format!("amspace.undo-fixture.{}", std::process::id()));
    let prefs: Retained<AnyObject> = unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        msg_send![alloc,initWithSuiteName:&*key_name]
    };
    let defaults = Retained::as_ptr(&prefs) as Obj;
    let result: Result<(), String> = (|| {
        save(defaults, "tile.enabled", 1);
        let context = PickerContext {
            workspace: key,
            area,
            desktop: manager.desktops[&key].clone(),
        };
        for group in [false, true] {
            if group {
                let proposed = context
                    .desktop
                    .proposed_drop(ids[1], DropIntent::Group(ids[0]), area, 10.)
                    .ok_or("Sin agrupación para el fixture")?;
                manager.commit_tab_model(key, ids[1], proposed);
            } else if !manager.apply_template(defaults, &context, Layout::ThreeBands) {
                return Err("No se aplicó la plantilla del fixture.".into());
            }
            manager.queue_direct(key, ids[0]);
            let deadline = Instant::now() + Duration::from_secs(3);
            while manager.drain_direct() {
                pump(0.005);
            }
            loop {
                let visible = ids
                    .iter()
                    .filter_map(|id| Some(((manager.windows[id].pid, *id), ws::bounds(*id)?)))
                    .collect();
                let visible = PlacementFrames::Index(visible);
                manager.verify_placements(&[(key, area)], &visible, false, &mut HashMap::new());
                if manager.verifications.is_empty() {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err("Colocación del fixture sin confirmar.".into());
                }
                pump(0.02);
            }
            manager.undo_model(defaults)?;
            if manager.desktops.get(&key) != Some(&context.desktop)
                || pref_or(defaults, &layout_key(key), -1) != -1
                || manager.undo_model(defaults).is_ok()
            {
                return Err("Deshacer perdió la distribución anterior, retuvo la preferencia explícita o se repitió.".into());
            }
        }
        Ok(())
    })();
    unsafe {
        let _: () = msg_send![&prefs,removePersistentDomainForName:&*key_name];
    }
    result?;
    println!(
        "PASS: deshacer plantilla y agrupación tras confirmar tres ventanas externas; preferencia heredada preservada y sin segundo deshacer."
    );
    Ok(())
}

/// Exercise a real leave/return with a minimized sibling. The scanner can
/// propose geometry but cannot write it. Even a single transient proposal
/// fails the test, independently of the final size of the two visible tiles.
fn check_space_reentry(
    manager: &mut Manager,
    ids: &[u32],
    key: Workspace,
    area: NSRect,
    mut command: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), String> {
    use crate::space_switch::{Progress, Switch};
    fn visit(target: u64) -> Result<(), String> {
        let mut switch = Switch::start(target)?;
        while matches!(switch.step()?, Progress::Waiting) {
            pump(0.02);
        }
        Ok(())
    }
    let desktops = spaces::desktop_ids_for_display(key.0);
    let other = [true, false]
        .into_iter()
        .filter_map(|right| spaces::neighbor(key.1, right))
        .find(|id| desktops.contains(id))
        .ok_or("Se necesitan dos escritorios normales contiguos.")?;
    if crate::focus::secure_input() {
        return Err("Sal del campo protegido antes de la prueba.".into());
    }
    let pid = manager.windows[&ids[0]].pid;
    let suite = NSString::from_str(&format!("amspace.fixture.reentry.{}", std::process::id()));
    let defaults: Retained<AnyObject> = unsafe {
        let d: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        msg_send![d, initWithSuiteName:&*suite]
    };
    let prefs = Retained::as_ptr(&defaults) as Obj;
    manager.drag_fixture_pid = Some(pid);
    let scan = |m: &mut Manager| {
        m.invalidate();
        m.tick_mode(prefs, false);
    };
    scan(manager);
    if manager
        .desktops
        .get(&key)
        .is_none_or(|d| d.order.len() != 3)
    {
        return Err("No se admitieron las tres ventanas temporales.".into());
    }
    command("minimize")?;
    let until = Instant::now() + Duration::from_secs(3);
    while manager.desktops[&key].order.contains(&ids[0]) {
        if Instant::now() >= until {
            return Err("La ventana minimizada no dejó el mosaico.".into());
        }
        pump(0.05);
        scan(manager);
    }
    if !manager
        .windows
        .get(&ids[0])
        .is_some_and(|w| ax::scan_minimized(w.element.0, ax::ReadBudget::Normal) == Some(true))
    {
        return Err("Falta la identidad AX minimizada.".into());
    }
    let baseline = manager.desktops[&key].clone();
    let frames = baseline.frames(area, 10.);
    if frames.len() != 2 {
        return Err("Se esperaban dos huecos visibles.".into());
    }
    for &(id, target) in &frames {
        let w = &manager.windows[&id];
        if w.pid != pid
            || !ids[1..].contains(&id)
            || ax::window_id(w.element.0) != Some(id)
            || spaces::window_space(id) != Some(key.1)
            || !ax::set_frame(w.element.0, target)
        {
            return Err("No se pudo preparar el reparto inicial.".into());
        }
    }
    pump(0.15);
    scan(manager);
    if manager.dirty || manager.desktops[&key] != baseline {
        return Err("El reparto de partida no está estable.".into());
    }
    let away = visit(other);
    if spaces::visible_desktops().contains(&(key.0, other)) {
        manager.space_changed();
        pump(0.55);
        manager.tick_mode(prefs, false);
        visit(key.1)?;
    }
    away?;
    if !spaces::visible_desktops().contains(&key) {
        return Err("No se ha vuelto al escritorio de origen.".into());
    }
    manager.space_changed();
    let start = Instant::now();
    let mut scans = 0;
    let mut samples = 0;
    while start.elapsed() < Duration::from_secs(4) {
        pump(0.015);
        let previous = manager.last_scan;
        manager.tick_mode(prefs, false);
        if manager.last_scan.is_none() {
            continue;
        }
        if manager.last_scan != previous {
            scans += 1;
        }
        if manager.dirty
            || manager.desktops[&key] != baseline
            || !manager.transitions.is_empty()
            || !manager.verifications.is_empty()
        {
            return Err(format!(
                "Cambio de geometría al volver tras {:?}.",
                start.elapsed()
            ));
        }
        for &(id, target) in &frames {
            if !ws::bounds(id).is_some_and(|r| near(r, target)) {
                return Err(format!("Cambio visible de la ventana temporal {id}."));
            }
            samples += 1;
        }
        if manager.next_wake(Instant::now(), true).is_none() {
            break;
        }
    }
    if scans < 2
        || manager.space_settle.is_some()
        || manager.next_wake(Instant::now(), true).is_some()
    {
        return Err("El motor no completó la última comprobación o no volvió al reposo.".into());
    }
    for &(id, target) in &frames {
        let (p, s) = ax::geometry(manager.windows[&id].element.0).ok_or("Sin marco AX")?;
        if !near(NSRect::new(p, s), target) || spaces::window_space(id) != Some(key.1) {
            return Err("El destino no coincide con AX y el Space nativo.".into());
        }
    }
    // A real frame can arrive after planning. Inject only the old start
    // rectangle, never the current AX or WindowServer observations.
    let (id, target) = frames[0];
    let mut stale = target;
    stale.size.width *= 0.6;
    manager.transition_from(id, stale, target);
    let bounds = ws::bounds(id).ok_or("Falta el marco del destino.")?;
    let rows = [(pid, id, bounds)];
    let visible = PlacementFrames::Rows(&rows);
    let active = [(key, area)];
    manager.animate(&active, &visible, &mut HashMap::new(), None);
    if !manager.transitions.is_empty() || !manager.verifications.contains_key(&id) {
        return Err("Se inició un recorrido desde un tamaño obsoleto.".into());
    }
    manager.verify_placements(&active, &visible, false, &mut HashMap::new());
    if !manager.verifications.is_empty() {
        return Err("No se confirmó el destino ya alcanzado.".into());
    }
    command("restore")?;
    pump(0.45);
    scan(manager);
    if manager.desktops[&key].order.len() != 3 || !manager.dirty {
        return Err("La restauración real no recuperó su hueco.".into());
    }
    println!(
        "PASS: regreso al escritorio con una minimizada, {scans} lecturas de mosaico, {samples} marcos estables, cero recolocaciones propuestas y restauración confirmada."
    );
    Ok(())
}

fn check_window_motion(manager: &mut Manager, ids: &[u32], area: NSRect) -> Result<(), String> {
    let bounce = std::env::args().any(|a| a == "--bounce-fixture");
    manager.set_resize_bounce(bounce);
    let mut reached = false;
    let mut peak = 0.0_f64;
    // Three different workloads in one batch: translate, resize, and both.
    let active = manager.active_areas.clone();
    let mut paths = Vec::new();
    for (index, &id) in ids.iter().enumerate() {
        let from = manager.windows[&id].original;
        let mut to = from;
        if index != 1 {
            to.origin.x = area.origin.x + 20.;
            to.origin.y = area.origin.y + 40.;
        }
        if index != 0 {
            to.size.width -= 80.;
            to.size.height -= 60.;
        }
        manager.transition_from(id, from, to);
        paths.push((id, from, to, false));
    }
    let started = Instant::now();
    let mut costs = Vec::new();
    while started.elapsed() < Duration::from_secs(3) {
        let tick = Instant::now();
        let mut visible = HashMap::new();
        for (id, from, to, intermediate) in &mut paths {
            let frame = ws::bounds(*id).ok_or("WindowServer perdió el fixture")?;
            if bounce && *id == ids[1] {
                let delta = frame.size.width - to.size.width;
                if reached {
                    peak = peak.max(delta);
                }
                reached |= delta.abs() < 0.6;
            }
            *intermediate |= !near(frame, *from) && !near(frame, *to);
            visible.insert((manager.windows[id].pid, *id), frame);
        }
        let mut spaces = HashMap::new();
        let visible = PlacementFrames::Index(visible);
        manager.verify_placements(&active, &visible, false, &mut spaces);
        if !manager.transitions.is_empty() {
            manager.animate(&active, &visible, &mut spaces, None);
            costs.push(tick.elapsed());
        }
        if manager.transitions.is_empty() && manager.verifications.is_empty() {
            let mut skipped = Vec::new();
            for (id, _, to, intermediate) in paths {
                let (p, s) = ax::geometry(manager.windows[&id].element.0).ok_or("Sin marco AX")?;
                let ax = NSRect::new(p, s);
                let ws = ws::bounds(id);
                if !near(ax, to) || !ws.is_some_and(|f| near(f, to)) {
                    return Err(format!(
                        "Destino incorrecto para {id}, esperado {to:?}, AX {ax:?}, WindowServer {ws:?}."
                    ));
                }
                if !intermediate {
                    skipped.push(id);
                }
            }
            if !skipped.is_empty() {
                return Err(format!(
                    "Destino confirmado en las tres ventanas. Sin paso intermedio en {skipped:?}, tiempos de trabajo {costs:?}."
                ));
            }
            if bounce {
                println!("Rebote observado por WindowServer: {peak:.1} pt");
                if !(2.0..=5.0).contains(&peak) {
                    return Err(format!(
                        "Rebote fuera de rango, tiempos de trabajo {costs:?}."
                    ));
                }
            }
            costs.sort_unstable();
            println!(
                "Tres ventanas: {} pasos; trabajo mediano {:?}, máximo {:?}; destino AX y WindowServer confirmado en {:?}.",
                costs.len(),
                costs[costs.len() / 2],
                costs[costs.len() - 1],
                started.elapsed()
            );
            return Ok(());
        }
        if let Some(delay) = manager.next_wake(tick, true) {
            pump(delay.saturating_sub(tick.elapsed()).as_secs_f64());
        }
    }
    Err("Las transiciones del fixture no se asentaron.".into())
}

fn place_fixture_tiles(pid: i32, space: Workspace, frames: &[(u32, NSRect)]) -> Result<(), String> {
    for &(id, target) in frames {
        let element = ax::window_for_id(pid, id).ok_or("Falta la ventana de prueba.")?;
        if crate::focus::secure_input()
            || crate::tile_mouse::primary_button_down()
            || ws::owner_pid(id) != Some(pid)
            || ax::window_id(element.0) != Some(id)
            || !ax::set_frame(element.0, target)
        {
            return Err(format!("No se pudo preparar la ventana {id}."));
        }
    }
    let start = Instant::now();
    while !frames.iter().all(|&(id, target)| {
        spaces::window_space(id) == Some(space.1)
            && ws::owned_visible_frame(pid, id).is_some_and(|r| near(r, target))
            && ax::window_for_id(pid, id)
                .and_then(|w| ax::geometry(w.0))
                .is_some_and(|(p, s)| near(NSRect::new(p, s), target))
    }) {
        if start.elapsed() > Duration::from_secs(2) {
            for &(id, target) in frames {
                eprintln!(
                    "Fixture {id}, destino {target:?}, Space {:?}, Quartz {:?}, AX {:?}",
                    spaces::window_space(id),
                    ws::owned_visible_frame(pid, id),
                    ax::window_for_id(pid, id).and_then(|w| ax::geometry(w.0))
                );
            }
            return Err(format!(
                "No se confirmó la distribución de partida en {space:?}."
            ));
        }
        pump(0.03);
    }
    Ok(())
}

/// Run the keyboard coordinator against a cold destination whose existing
/// windows are in reverse ID order. Keep the receiver scan PID-scoped.
fn check_tiled_monitor(
    pid: i32,
    ids: &[u32],
    visible: &[(Workspace, NSRect)],
    prefs: Obj,
    mut focus: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    use crate::window_move::{Destination, Pending, Progress, neighbor};
    let screens: Vec<_> = visible.iter().map(|(key, r)| (key.0, *r)).collect();
    let &(source, from) = visible
        .iter()
        .find(|row| row.0.0 == spaces::primary_display())
        .ok_or("Se necesita un escritorio normal en la principal.")?;
    let (right, (dest, to)) = [true, false]
        .into_iter()
        .find_map(|right| {
            let next = neighbor(source.0, right, &screens)?;
            let other = *visible.iter().find(|row| row.0.0 == next)?;
            Some((right, other))
        })
        .ok_or("Se necesita otra pantalla adyacente.")?;
    save(prefs, "tile.enabled", 1);
    for key in [source, dest] {
        save(prefs, &layout_key(key), Layout::ThreeBands as isize);
    }
    let (&sender, others) = ids.split_last().ok_or("Sin emisor.")?;
    let mut order = others.to_vec();
    order.sort_unstable_by(|a, b| b.cmp(a));
    let mut receiver = Desktop::configured(Layout::ThreeBands, None);
    receiver.reconcile_at(&order, to, 10., None);
    // Let AppKit associate both receivers with the secondary display before
    // forming the starting layout. Only the sender crosses during the test.
    let staging: Vec<_> = order
        .iter()
        .map(|&id| (id, rect(to.origin.x + 30., to.origin.y + 30., 420., 320.)))
        .collect();
    place_fixture_tiles(pid, dest, &staging)?;
    pump(0.15);
    place_fixture_tiles(pid, dest, &receiver.frames(to, 10.))?;
    // An expanding window near the lower edge can be clamped to the old
    // screen by AppKit while its display association is still changing.
    let original = rect(
        from.origin.x + 100.,
        from.origin.y + from.size.height - 412.,
        420.,
        312.,
    );
    place_fixture_tiles(pid, source, &[(sender, original)])?;
    focus()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while front_pid() != pid || ax::focused_id(pid) != Some(sender) || ax::focus_is_protected(pid) {
        if Instant::now() >= deadline {
            return Err(format!(
                "Foco de prueba no confirmado, PID {pid}/{}, ventana {sender}/{:?}.",
                front_pid(),
                ax::focused_id(pid)
            ));
        }
        pump(0.03);
    }
    let mut manager = Manager {
        drag_fixture_pid: Some(pid),
        ..Default::default()
    };
    let mut pending = Pending::start_expected(
        &mut manager,
        prefs,
        Destination::Monitor(right),
        Some((pid, sender)),
    )?;
    order.push(sender);
    if pending.plan.source != source
        || pending.plan.destination != dest
        || pending
            .plan
            .desktop
            .as_ref()
            .is_none_or(|d| d.order != order)
    {
        return Err(format!(
            "Plan de mosaico incorrecto: {:?}, esperado {order:?}.",
            pending.plan.desktop.as_ref().map(|d| &d.order)
        ));
    }
    loop {
        pump(pending.tick_interval());
        match pending.poll() {
            Progress::Waiting => continue,
            Progress::Arrived if pending.arrived() => break,
            result => return Err(format!("Traslado entre mosaicos: {result:?}")),
        }
    }
    if !ws::owned_visible_frame(pid, sender).is_some_and(|r| near(r, pending.plan.target))
        || !ids
            .iter()
            .all(|&id| spaces::window_space(id) == Some(dest.1))
    {
        return Err(format!(
            "Ventana {sender}, objetivo {:?}, lectura {:?}, Space {:?}.",
            pending.plan.target,
            ws::owned_visible_frame(pid, sender),
            spaces::window_space(sender)
        ));
    }
    manager.commit_keyboard_transfer(pending);
    let placed = manager
        .desktops
        .get(&dest)
        .ok_or("Falta el mosaico de destino.")?;
    if placed.order != order {
        return Err("Se alteró el orden al confirmar.".into());
    }
    place_fixture_tiles(pid, dest, &placed.frames(to, 10.))?;
    manager.tick_mode(prefs, false);
    if manager.dirty || manager.desktops.get(&dest).is_none_or(|d| d.order != order) {
        return Err("La lectura posterior alteró el mosaico confirmado.".into());
    }
    println!(
        "PASS: traslado {source:?} a {dest:?}, {} huecos y orden del receptor conservados.",
        order.len()
    );
    Ok(())
}

/// Start with an already tiled desktop, but a fresh manager and no stored IDs.
/// Only the three elevated windows of the disposable process may be moved.
fn check_layout_restart(
    pid: i32,
    ids: &[u32],
    visible: &[(Workspace, NSRect)],
    mut focus: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let suite = NSString::from_str(&format!("amspace.fixture.restart.{}", std::process::id()));
    let defaults: Retained<AnyObject> = unsafe {
        let d: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        msg_send![d, initWithSuiteName:&*suite]
    };
    let prefs = Retained::as_ptr(&defaults) as Obj;
    let result = (|| {
        if visible.is_empty() || ids.len() != 3 {
            return Err("Faltan ventanas de prueba o escritorios visibles.".to_string());
        }
        if std::env::args().any(|arg| arg == "--tiled-monitor-fixture") {
            let &(source, from) = visible
                .iter()
                .find(|row| row.0.0 == spaces::primary_display())
                .ok_or("Sin escritorio principal.")?;
            place_fixture_tiles(pid, source, &[(ids[0], from)])?;
            check_tiled_monitor(pid, &ids[1..], visible, prefs, &mut focus)?;
            return check_tiled_monitor(pid, ids, visible, prefs, focus);
        }
        let mut order = ids.to_vec();
        order.sort_unstable();
        order.rotate_left(1);
        for (&(space, area), edited) in visible.iter().flat_map(|row| [(row, false), (row, true)]) {
            let layout = Layout::ThreeBands;
            save(prefs, &layout_key(space), layout as isize);
            let mut reference = Desktop::configured(layout, None);
            reference.reconcile_at(&order, area, 10., None);
            if edited {
                let (id, from) = reference.frames(area, 10.)[0];
                let mut to = from;
                if area.size.width >= area.size.height {
                    to.size.width += 53.;
                } else {
                    to.size.height += 53.;
                }
                reference.resize(id, from, to, area, 10.);
                if near(reference.frames(area, 10.)[0].1, from) {
                    return Err("No se pudo ajustar el primer divisor de prueba.".into());
                }
            }
            let frames = reference.frames(area, 10.);
            place_fixture_tiles(pid, space, &frames)?;
            let mut manager = Manager {
                drag_fixture_pid: Some(pid),
                ..Default::default()
            };
            manager.tick_mode(prefs, false);
            let actual = manager
                .desktops
                .get(&space)
                .ok_or("Falta el mosaico inicial.")?;
            let recovered = actual.frames(area, 10.);
            if actual.order != order
                || recovered.len() != frames.len()
                || manager.dirty
                || !recovered
                    .iter()
                    .zip(&frames)
                    .all(|((id, a), (expected, b))| {
                        id == expected && ax::integral_frame(*a) == ax::integral_frame(*b)
                    })
            {
                return Err(format!(
                    "Reinicio en {space:?}, ajuste {edited}, orden {:?}, esperado {order:?}, pendiente {}, marcos {recovered:?}.",
                    actual.order, manager.dirty
                ));
            }
            println!(
                "PASS: pantalla {} {space:?}, ajuste {edited}, orden y tres marcos conservados.",
                space.0
            );
        }
        Ok(())
    })();
    unsafe {
        let _: () = msg_send![&*defaults,removePersistentDomainForName:&*suite];
    }
    result
}

pub fn check(mode: &str) -> Result<(), String> {
    let scenes_only = mode == "--check-work-scenes";
    let focus_only = mode == "--check-tab-focus";
    let four_windows = focus_only
        || matches!(
            mode,
            "--check-tiling-interaction" | "--check-background-activity"
        );
    if !ax::trusted() {
        return Err(
            "El diagnóstico de cierre necesita Accesibilidad; no modifica permisos.".into(),
        );
    }
    let _focus = unsafe {
        let app: Obj = msg_send![class!(NSApplication), sharedApplication];
        let _: bool = msg_send![app, setActivationPolicy:1isize];
        let _: () = msg_send![app, finishLaunching];
        let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        RestoreFocus(msg_send![workspace, frontmostApplication])
    };
    if mode == "--check-tab-stacking" {
        return check_mixed_app_tabs();
    }
    let check_reentry =
        mode == "--check-window-motion" && std::env::args().any(|arg| arg == "--reentry-fixture");
    let two_displays = scenes_only && spaces::visible_desktops().len() >= 2;
    let isolated =
        mode == "--check-first-drag" && std::env::args().any(|arg| arg == "--isolated-first-drag");
    let mut fixture = Fixture(
        Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--tab-close-fixture")
            // Both diagnostics need regular, minimizable windows on the primary display.
            .args(
                (scenes_only || check_reentry || mode == "--check-layout-restart")
                    .then_some("--scene-fixture"),
            )
            .args((mode == "--check-first-drag").then_some("--cold-drag-fixture"))
            .args(isolated.then_some("--isolated-first-drag"))
            .args(two_displays.then_some("--second-scene-display"))
            .args(four_windows.then_some("--shared-app-tabs"))
            .args(
                matches!(mode, "--check-floating-tabs" | "--check-floating-transfer")
                    .then_some("--float-overlap-fixture"),
            )
            .args(
                (mode == "--check-floating-transfer"
                    && std::env::args().any(|arg| arg == "--resizable-float"))
                .then_some("--resizable-float"),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    let mut input = fixture.0.stdin.take().ok_or("Sin entrada de fixture")?;
    let mut output = BufReader::new(fixture.0.stdout.take().ok_or("Sin salida de fixture")?);
    let mut line = String::new();
    output.read_line(&mut line).map_err(|e| e.to_string())?;
    let ids = line
        .split_whitespace()
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let expected = if two_displays {
        5
    } else if four_windows {
        4
    } else {
        3
    };
    if ids.len() != expected {
        return Err("El fixture no creó todas las ventanas previstas".into());
    }
    let pid = fixture.0.id() as i32;
    let start = Instant::now();
    let first = loop {
        if let Some(first) = ax::window_for_id(pid, ids[0]) {
            break first;
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Err("AX no encontró el fixture".into());
        }
        pump(0.05);
    };
    let (position, size) = ax::geometry(first.0).ok_or("Sin geometría AX")?;
    let visible_areas: Vec<_> = spaces::visible_desktops()
        .into_iter()
        .filter_map(|key| area(key.0).map(|area| (key, area)))
        .collect();
    if mode == "--check-layout-restart" {
        return check_layout_restart(pid, &ids, &visible_areas, || {
            writeln!(input, "focus-last").map_err(|e| e.to_string())?;
            let mut line = String::new();
            output.read_line(&mut line).map_err(|e| e.to_string())?;
            (line.trim() == "OK")
                .then_some(())
                .ok_or("Falta el foco del fixture.".into())
        });
    }
    if matches!(
        mode,
        "--check-tiling-interaction" | "--check-background-activity"
    ) && !visible_areas
        .iter()
        .any(|(key, _)| spaces::window_space(ids[0]) == Some(key.1))
    {
        // A fullscreen primary can leave new fixture windows assigned to a
        // hidden Space even when AppKit receives a frame on the other display.
        // Relocate only our child windows; never switch the user's desktop.
        let destination = visible_areas
            .iter()
            .max_by(|(_, a), (_, b)| {
                overlap(NSRect::new(position, size), *a)
                    .total_cmp(&overlap(NSRect::new(position, size), *b))
            })
            .map(|(key, _)| key.1)
            .ok_or("El diagnóstico necesita un escritorio normal visible.")?;
        for &id in &ids {
            if spaces::window_space(id) != Some(destination)
                && !crate::window_move::park_diagnostic_fixture(pid, id, destination)
            {
                return Err("No se pudo preparar el Space de las ventanas de prueba.".into());
            }
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while !ids
            .iter()
            .all(|&id| spaces::window_space(id) == Some(destination))
        {
            if Instant::now() >= deadline {
                return Err("WindowServer no confirmó el Space de las ventanas de prueba.".into());
            }
            pump(0.01);
        }
    }
    let native_space = spaces::window_space(ids[0]).ok_or("Sin Space del fixture")?;
    let (space, area) = visible_areas
        .iter()
        .copied()
        .filter(|(key, _)| key.1 == native_space)
        .max_by(|(_, a), (_, b)| {
            overlap(NSRect::new(position, size), *a)
                .total_cmp(&overlap(NSRect::new(position, size), *b))
        })
        .ok_or("Sin área visible del fixture")?;
    let mut manager = Manager::default();
    if mode == "--check-first-drag" {
        if isolated {
            manager.drag_fixture_pid = Some(pid);
        }
        let suite = NSString::from_str(&format!(
            "amspace.fixture.first-drag.{}",
            std::process::id()
        ));
        let defaults: Retained<AnyObject> = unsafe {
            let d: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
            msg_send![d, initWithSuiteName:&*suite]
        };
        let prefs = Retained::as_ptr(&defaults) as Obj;
        let frame = NSRect::new(position, size);
        let point = NSPoint::new(position.x + 45., position.y + 32.);
        let grab = crate::tile_mouse::Grab {
            pid,
            id: ids[0],
            frame,
        };
        manager.mouse_event(prefs, true, point, Some(grab));
        if manager.drag.as_ref().map(|d| (d.pid, d.id, d.start)) != Some((pid, ids[0], frame)) {
            return Err(format!(
                "Primer down con inventario vacío perdido. timeouts={} deferred={} registered={}",
                manager.events.timeouts,
                manager.events.deferred(pid),
                manager.windows.contains_key(&grab.id)
            ));
        }
        if isolated
            && (manager.windows.len() != ids.len()
                || ids
                    .iter()
                    .any(|id| manager.windows.get(id).is_none_or(|w| w.pid != pid)))
        {
            return Err(
                "El inventario aislado debe contener solo las tres ventanas de prueba.".into(),
            );
        }
        // A new sibling can win the race with AXWindowCreated on a warm desktop.
        for already_visible in [false, true] {
            manager.cancel_drag();
            manager.forget_window(grab.id);
            manager.last_scan = Some(Instant::now());
            manager.events.full = false;
            if !already_visible {
                manager
                    .last_visible_windows
                    .as_mut()
                    .unwrap()
                    .remove(&(pid, grab.id));
            }
            manager.events.inventory = false;
            manager.events.owners.clear();
            manager.dirty = false;
            if already_visible {
                let mut to = frame;
                to.origin.x += 50.;
                manager.animated = Some(true);
                manager.transition_from(ids[1], frame, to);
            } else if isolated {
                manager.queue_direct(space, ids[1]);
                if manager.direct.is_empty() {
                    return Err("Falta el lote de colocación pendiente".into());
                }
            }
            manager.mouse_event(prefs, true, point, Some(grab));
            if manager.drag.as_ref().map(|d| (d.pid, d.id, d.start)) != Some((pid, grab.id, frame))
            {
                return Err(format!(
                    "Primer down perdido. visible={already_visible} timeouts={} deferred={} transitions={} registered={} pressed={} quiet={}",
                    manager.events.timeouts,
                    manager.events.deferred(pid),
                    manager.transitions.len(),
                    manager.windows.contains_key(&grab.id),
                    manager.pressed,
                    manager.space_quiet_until.is_some()
                ));
            }
        }
        let target = manager.desktops[&space]
            .frames(area, 10.)
            .into_iter()
            .find(|(id, _)| *id == ids[1])
            .ok_or("El segundo fixture no entró en el modelo.")?
            .1;
        let mut moved = frame;
        moved.origin.x += 32.;
        if !ax::set_frame(first.0, moved) {
            return Err("No se pudo mover el fixture agarrado.".into());
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while !ws::bounds(ids[0]).is_some_and(|r| near(r, moved)) {
            if Instant::now() >= deadline {
                return Err(format!(
                    "WindowServer no confirmó el movimiento del fixture. Esperado {moved:?}, observado {:?}.",
                    ws::bounds(ids[0])
                ));
            }
            pump(0.005);
        }
        for (fraction, intent) in [
            (0.15, DropIntent::Group(ids[1])),
            (0.72, DropIntent::Window(ids[1], Zone::Center)),
        ] {
            let p = NSPoint::new(
                target.origin.x + target.size.width * 0.5,
                target.origin.y + target.size.height * fraction,
            );
            crate::ui::check_geometry_drag(&mut manager, &defaults, pid, grab.id, p)?;
            if manager.drag.as_ref().and_then(|d| d.drop) != Some((space, intent))
                || !manager
                    .preview
                    .iter()
                    .any(|p| unsafe { msg_send![&**p, isVisible] })
            {
                return Err(format!(
                    "La guía no mostró {intent:?} antes de soltar: {:?}",
                    manager.drag.as_ref().map(|d| (d.moved, d.drop))
                ));
            }
        }
        let card = float_drop::frame(area).ok_or("Sin zona flotante")?;
        let hover = NSPoint::new(
            card.origin.x + card.size.width / 2.,
            card.origin.y + card.size.height / 2.,
        );
        crate::ui::check_geometry_drag(&mut manager, &defaults, pid, grab.id, hover)?;
        if !manager
            .drag
            .as_ref()
            .is_some_and(|d| d.float_hover && d.drop.is_none())
            || manager.float_overlay.is_none()
        {
            return Err("Sin zona flotante durante el primer arrastre".into());
        }
        // No release: a commit must never arrange unrelated windows in this diagnostic.
        manager.cancel_drag();
        println!(
            "PASS: captura inicial y antes del aviso AX con inventario previo. Apilar, intercambiar y hacer flotante en un arrastre."
        );
        if isolated {
            let menu = manager
                .stack_menu(pid, grab.id)
                .ok_or("Falta Apilar con…")?;
            let index = menu
                .targets
                .iter()
                .position(|(_, t)| t.id == ids[1])
                .ok_or("Falta el destino")?;
            crate::ui::check_stack_popup(&menu, index)?;
            let baseline = manager.desktops[&space].clone();
            let focus = || Some((pid, grab.id));
            if manager.stack_selected(&menu, index, || None).is_ok()
                || manager.desktops[&space] != baseline
            {
                return Err("Apilado con foco perdido".into());
            }
            manager.floating.insert(ids[1]);
            if manager.stack_selected(&menu, index, focus).is_ok() {
                return Err("Apilado sobre flotante".into());
            }
            manager.floating.remove(&ids[1]);
            manager.stack_selected(&menu, index, focus)?;
            if !manager.desktops[&space]
                .tab_strip(grab.id)
                .is_some_and(|(members, _)| members.contains(&ids[1]))
                || manager.stack_selected(&menu, index, focus).is_ok()
            {
                return Err("Grupo incorrecto o menú obsoleto".into());
            }
            // Only inspect the proposed layout. Never drain the fixture's queued placement.
            println!(
                "PASS: menú nativo Apilar con…, foco perdido, flotante, apilado y rechazo de menú obsoleto."
            );
        }
        return Ok(());
    }
    if check_reentry
        || matches!(
            mode,
            "--check-tab-close" | "--check-tab-transfer" | "--check-background-activity"
        )
    {
        // The production mouse-up compares the whole current topology.
        // The manager still owns only the fixture's windows.
        manager.active_areas = visible_areas;
    } else {
        manager.active_areas.push((space, area));
    }
    for id in &ids[..if scenes_only { 3 } else { expected }] {
        let element = ax::window_for_id(pid, *id).ok_or("Falta miembro AX")?;
        let (p, s) = ax::geometry(element.0).ok_or("Falta geometría AX")?;
        manager.windows.insert(
            *id,
            Managed {
                pid,
                space,
                original: NSRect::new(p, s),
                original_area: area,
                element,
            },
        );
    }
    if mode == "--check-tiling-interaction" {
        return super::interaction_fixture::check(&mut manager, &ids, space, area);
    }
    let send = |command: &str,
                input: &mut std::process::ChildStdin,
                output: &mut BufReader<std::process::ChildStdout>|
     -> Result<(), String> {
        writeln!(input, "{command}").map_err(|e| e.to_string())?;
        let mut reply = String::new();
        output.read_line(&mut reply).map_err(|e| e.to_string())?;
        if reply.trim() != "OK" {
            return Err(format!("Fixture no confirmó {command}: {reply}"));
        }
        pump(0.12);
        Ok(())
    };
    if mode == "--check-window-motion" {
        if check_reentry {
            return check_space_reentry(&mut manager, &ids, space, area, |action| {
                send(action, &mut input, &mut output)
            });
        }
        return check_window_motion(&mut manager, &ids, area);
    }
    if mode == "--check-tiling-observers" {
        let rows: Vec<_> = ids
            .iter()
            .map(|&id| (pid, id, manager.windows[&id].original))
            .collect();
        let budget = ax::ReadBudget::Quick;
        if std::env::var_os("AMSPACE_BENCH_AX_SCAN").is_some() {
            let mut timings = [Vec::new(), Vec::new()];
            for round in 0..31 {
                for stage in [round % 2, 1 - round % 2] {
                    let started = Instant::now();
                    let inventory = if stage == 1 {
                        Some(
                            ax::scan_inventory(pid, budget)
                                .ok()
                                .flatten()
                                .ok_or("Sin inventario del proceso de prueba")?,
                        )
                    } else {
                        None
                    };
                    for &id in &ids {
                        let frame = if let Some(list) = &inventory {
                            let window = list.windows.get(&id).ok_or("Falta ventana de prueba")?;
                            ax::scan_tileable(window.0, budget)
                        } else {
                            ax::scan_geometry(manager.windows[&id].element.0, budget)
                        };
                        if frame.ok().flatten().map(|(p, s)| NSRect::new(p, s))
                            != Some(manager.windows[&id].original)
                        {
                            return Err("La medición AX requiere tres marcos coincidentes.".into());
                        }
                    }
                    timings[stage].push(started.elapsed().as_micros());
                }
            }
            for (stage, times) in ["known", "discovery"].into_iter().zip(&mut timings) {
                times.sort_unstable();
                println!(
                    "AX sample={stage} median_us={} p95_us={}",
                    times[15], times[29]
                );
            }
        }
        for known in [true, false] {
            send("slow-once", &mut input, &mut output)?;
            let mut work = event_clock::Work::default();
            let mut inventories = HashMap::new();
            let started = Instant::now();
            work.changes(&rows, started);
            for &id in &ids {
                if work
                    .read_frame(pid, id, |limit| {
                        let retained = known.then(|| &manager.windows[&id].element);
                        scan_window(pid, id, retained, &mut inventories, limit)
                    })
                    .is_some()
                {
                    return Err("El fixture debía seguir ocupado.".into());
                }
            }
            let elapsed = started.elapsed();
            if work.timeouts != 1 || work.skipped != 2 {
                return Err(format!(
                    "Esperas AX: {}, lecturas aplazadas: {}",
                    work.timeouts, work.skipped
                ));
            }
            pump(0.75);
            let now = Instant::now();
            work.due(now);
            work.changes(&rows, now);
            let mut recovered = HashMap::new();
            for &id in &ids {
                let (_, frame) = work
                    .read_frame(pid, id, |limit| {
                        let retained = known.then(|| &manager.windows[&id].element);
                        scan_window(pid, id, retained, &mut recovered, limit)
                    })
                    .ok_or("El fixture no recuperó la geometría al volver a responder.")?;
                if frame != manager.windows[&id].original {
                    return Err("La posición recuperada no corresponde al marco inicial.".into());
                }
            }
            if recovered.len() != usize::from(!known) {
                return Err("Inventarios inesperados al recuperar el propietario.".into());
            }
            println!(
                "PASS: conocidas={known}, 3 ventanas, una espera AX ({elapsed:?}), dos lecturas aplazadas, recuperación de las tres."
            );
        }
        // Verify the actual deadline path, including native Space checks.
        // A missing AX reply cannot confirm a write or teach an app minimum.
        let mut group = Desktop::default();
        group.reconcile_at(&ids, area, 10., None);
        for pair in ids.windows(2) {
            group = group
                .proposed_drop(pair[1], DropIntent::Group(pair[0]), area, 10.)
                .ok_or("No se pudo preparar la tira del proceso de prueba.")?;
        }
        let frames = group.window_frames(area, 10.);
        manager.desktops.insert(space, group);
        let primary = primary_height();
        if manager.draw_strips(space, &frames, primary, 0, false) != 1 {
            return Err("Falta la tira de las tres ventanas de prueba.".into());
        }
        let captions = |m: &Manager| {
            m.strips[0]
                .signature
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>()
        };
        let original = captions(&manager);
        if original.len() != 3 || original.iter().collect::<HashSet<_>>().len() != 3 {
            return Err("Se necesitan tres títulos distintos del fixture.".into());
        }
        let visible: HashMap<_, _> = ids
            .iter()
            .map(|&id| ((pid, id), manager.windows[&id].original))
            .collect();
        for &id in &ids {
            let frame = manager.windows[&id].original;
            let mut pending = Verification::new(frame);
            pending.accepted = true;
            pending.retried = true;
            pending.due = Instant::now();
            manager.verifications.insert(id, pending);
            manager.applied.insert(id, frame);
        }
        send("slow-once", &mut input, &mut output)?;
        let started = Instant::now();
        let visible = PlacementFrames::Index(visible);
        manager.verify_placements(&[(space, area)], &visible, false, &mut HashMap::new());
        let elapsed = started.elapsed();
        if !manager.verifications.is_empty()
            || !manager.minimum_sizes.is_empty()
            || !manager.applied.is_empty()
            || !manager.constrained.is_empty()
            || manager.events.timeouts != 1
            || manager.events.skipped != 2
        {
            return Err("La verificación de una aplicación bloqueada repitió lecturas o confirmó una geometría desconocida.".into());
        }
        println!(
            "PASS: verificación de tres destinos en {elapsed:?}, sin confirmar ni aprender mínimos durante el bloqueo."
        );
        let started = Instant::now();
        if manager.events.scan_focus(pid).is_ok() {
            return Err("Se trató el foco de un propietario bloqueado como conocido.".into());
        }
        manager.native_titles(ids.iter().map(|&id| (pid, id)));
        manager.draw_strips(space, &frames, primary, 0, false);
        if captions(&manager) != original {
            return Err(format!(
                "La tira perdió títulos tras el bloqueo en {:?}.",
                started.elapsed()
            ));
        }
        println!(
            "PASS: se conservaron los tres títulos en {:?}.",
            started.elapsed()
        );
        pump(0.75);
        let now = Instant::now();
        manager.events.due(now);
        manager.events.changes(&rows, now);
        for &id in &ids {
            manager
                .events
                .read_frame(pid, id, |limit| {
                    ax::scan_geometry(manager.windows[&id].element.0, limit)
                })
                .ok_or("La verificación no recuperó la lectura de geometría.")?;
        }
        let probe = ax::ObserverProbe::new(pid)
            .ok_or("No se pudo instalar AXObserver sobre el fixture.")?;
        for (cmd, signal) in [
            ("rename", "AXTitleChanged"),
            ("geometry", "AXResized"),
            ("minimize", "AXWindowMiniaturized"),
            ("restore", "AXWindowDeminiaturized"),
            ("new", "AXWindowCreated"),
        ] {
            send(cmd, &mut input, &mut output)?;
            let id = if cmd == "new" { 0 } else { ids[0] };
            let deadline = Instant::now() + Duration::from_secs(2);
            while !probe.received(id, signal) {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "Sin aviso {signal} para la identidad del fixture ({cmd})."
                    ));
                }
                pump(0.01);
            }
            println!("PASS: {signal} del propietario correcto, sin Borde ni acción de ratón.");
            if cmd == "rename" {
                manager.native_titles(std::iter::once((pid, id)));
                if !captions(&manager).iter().any(|name| name == UPDATED_TITLE) {
                    return Err("La tira no recuperó el título al recibir el aviso.".into());
                }
                manager.trim_overlays(0, 0);
            }
        }
        // AXWindowCreated is an application-level hint. Check the exact
        // NSWindow number independently, as production admission does.
        let mut reply = String::new();
        output.read_line(&mut reply).map_err(|e| e.to_string())?;
        let created = reply.trim().parse::<u32>().map_err(|e| e.to_string())?;
        if created == 0 || ids.contains(&created) {
            return Err(format!("Identidad de alta inválida {created}."));
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut retry = false;
        loop {
            let all = ax::application_windows(pid);
            if all.as_ref().is_some_and(|windows| {
                windows.len() == ids.len() + 1
                    && windows.contains_key(&created)
                    && ids.iter().all(|id| windows.contains_key(id))
            }) {
                println!("PASS: alta de {created} confirmada con los tres ID originales.");
                return Ok(());
            }
            let expired = Instant::now() >= deadline;
            if !retry || expired {
                let observed = all.as_ref().map(|w| w.keys().copied().collect::<Vec<_>>());
                let mismatch = format!(
                    "Inventario tras alta de {created}, anteriores {ids:?}, AX {observed:?}."
                );
                if expired {
                    return Err(mismatch);
                }
                eprintln!("{mismatch}");
            }
            retry = true;
            pump(0.08);
        }
    }
    if mode == "--check-background-activity" {
        use crate::window_move::{Destination, Pending, Progress};
        let id = crate::ui::activity::observe_fixture(pid, || {
            send("new", &mut input, &mut output)?;
            let mut line = String::new();
            output.read_line(&mut line).map_err(|e| e.to_string())?;
            line.trim().parse::<u32>().map_err(|e| e.to_string())
        })?;
        println!("PASS: creación AX identificada por PID e ID del fixture.");
        let (source, work, target) = manager
            .active_areas
            .iter()
            .find_map(|&(key, area)| {
                spaces::desktop_ids_for_display(key.0)
                    .into_iter()
                    .find(|&s| s != key.1)
                    .map(|s| (key, area, s))
            })
            .ok_or("Se necesitan dos escritorios normales en una pantalla visible.")?;
        let e = ax::window_for_id(pid, id).ok_or("Sin ventana nueva")?;
        if spaces::window_space(id) != Some(source.1)
            && !crate::window_move::park_diagnostic_fixture(pid, id, source.1)
        {
            return Err("Sin escritorio de prueba".into());
        }
        pump(0.12);
        if !ax::set_frame(
            e.0,
            rect(work.origin.x + 50., work.origin.y + 60., 360., 300.),
        ) {
            return Err("Sin marco de prueba".into());
        }
        pump(0.15);
        let before = spaces::visible_desktops();
        let suite = NSString::from_str(&format!("amspace.background.{}", std::process::id()));
        let prefs: Retained<AnyObject> = unsafe {
            let a: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
            msg_send![a,initWithSuiteName:&*suite]
        };
        let d = Retained::as_ptr(&prefs) as Obj;
        if pref(d, "tile.enabled") != 0 {
            return Err("Se necesita un dominio de prueba vacío".into());
        }
        let mut p = Pending::start_expected(
            &mut manager,
            d,
            Destination::Background(target),
            Some((pid, id)),
        )?;
        if p.follow || !p.automatic || !p.plan.background_frames().is_empty() {
            return Err("El envío no está aislado".into());
        }
        loop {
            match p.poll() {
                Progress::Waiting => pump(0.05),
                Progress::Failed(reason) => return Err(reason.into()),
                Progress::Arrived => break,
            }
        }
        if !p.arrived()
            || spaces::window_space(id) != Some(target)
            || spaces::visible_desktops() != before
        {
            return Err("No se confirmó un traslado en segundo plano.".into());
        }
        println!(
            "PASS: llegada nativa confirmada sin cambiar de escritorio ni colocar ventanas de terceros."
        );
        return Ok(());
    }
    if mode == "--check-floating-transfer" {
        use crate::window_move::{Destination, Pending, Progress};
        let float = *ids.last().ok_or("Falta la flotante del fixture")?;
        let destination = spaces::desktop_ids_for_display(space.0)
            .into_iter()
            .enumerate()
            .find(|(_, other)| *other != space.1)
            .ok_or("Se necesitan dos escritorios en el monitor del fixture")?;
        let manual = std::env::args().any(|arg| arg == "--resizable-float");
        if ax::resizable(manager.windows[&float].element.0) != manual {
            return Err(
                "La capacidad AX de redimensionar no coincide con el caso de prueba".into(),
            );
        }
        if manual {
            manager.floating.insert(float);
        }
        send("focus-last", &mut input, &mut output)?;
        pump(0.35);
        let original = manager.windows[&float].original;
        let suite = NSString::from_str(&format!("amspace.float-transfer.{}", std::process::id()));
        let prefs: Retained<AnyObject> = unsafe {
            let alloc: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
            let prefs: Retained<AnyObject> = msg_send![alloc, initWithSuiteName:&*suite];
            let yes: Obj = msg_send![class!(NSNumber), numberWithInt:1i32];
            let values: Obj = msg_send![class!(NSDictionary), dictionaryWithObject:yes, forKey:ns_string!("tile.enabled")];
            let _: () = msg_send![&prefs, registerDefaults:values];
            prefs
        };
        let defaults = Retained::as_ptr(&prefs) as Obj;
        let mut pending = Pending::start_expected(
            &mut manager,
            defaults,
            Destination::Space(destination.0),
            Some((pid, float)),
        )?;
        if !pending.plan.background_frames().is_empty() {
            return Err("El envío flotante preparó escrituras de mosaico".into());
        }
        loop {
            match pending.poll() {
                Progress::Waiting => pump(0.05),
                Progress::Failed(reason) => return Err(reason.into()),
                Progress::Arrived => break,
            }
        }
        if !pending.arrived() || spaces::window_space(float) != Some(destination.1) {
            return Err("WindowServer no confirmó el escritorio solicitado".into());
        }
        manager.commit_keyboard_transfer(pending);
        if !manager.floating.contains(&float)
            || manager.windows[&float].space != (space.0, destination.1)
            || !ws::bounds(float).is_some_and(|actual| near(actual, original))
            || !spaces::visible_desktops().contains(&space)
        {
            return Err("Se alteró el marco, el estado flotante o el escritorio de origen".into());
        }
        println!(
            "PASS: flotante {float} enviada de {} a {} con escritorio de origen, marco y mosaico conservados al terminar.",
            space.1, destination.1
        );
        return Ok(());
    }
    if mode == "--check-floating-tabs" {
        let [first, active, float] = ids[..] else {
            return Err("Faltan ventanas del fixture".into());
        };
        let mut desktop = Desktop::default();
        desktop.reconcile_at(&[first], area, 10., None);
        let desktop = desktop
            .proposed_drop(active, DropIntent::Group(first), area, 10.)
            .ok_or("Sin grupo de prueba")?;
        manager.desktops.insert(space, desktop);
        manager.floating.insert(float);
        // Put the header in the middle of the floating window.
        let front = manager.windows[&float].original;
        let mut slot = front;
        slot.origin.y += front.size.height / 2.;
        send("focus-last", &mut input, &mut output)?;
        let frames = [(active, slot)];
        manager.draw_strips(space, &frames, primary_height(), 0, false);
        for restore in [false, true] {
            if restore {
                manager.strips[0].hide();
                manager.restore_space_strips(&[space]);
            }
            pump(0.08);
            let strip = &manager.strips[0];
            let panel: isize = unsafe { msg_send![&*strip.panel, windowNumber] };
            let p = NSPoint::new(strip.frame.origin.x + 12., strip.frame.origin.y + 8.);
            if !contains(front, p)
                || ws::window_above(float, panel as u32) != Some(true)
                || ws::window_above(panel as u32, active) != Some(true)
                || manager.tab_strip_at(p)
                || ax::focused_id(pid) != Some(float)
            {
                return Err(format!(
                    "Orden o foco incorrecto al cubrir la tira: restauración={restore}, flotante={float}, tira={panel}, activa={active}"
                ));
            }
        }
        println!(
            "PASS: flotante delante de la tira, foco y hit-test correctos al crearla y restaurarla."
        );
        return Ok(());
    }
    if focus_only {
        send("focus-last", &mut input, &mut output)?;
        if std::env::args().any(|arg| arg == "--sheet-fixture") {
            let parent = manager
                .windows
                .get(&ids[3])
                .ok_or("Falta la ventana de prueba.")?
                .element
                .0;
            for (command, attached) in [
                ("", false),
                ("show-empty-sheet", true),
                ("end-empty-sheet", false),
            ] {
                if !command.is_empty() {
                    send(command, &mut input, &mut output)?;
                }
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    let current = ax::focus_is_protected(pid);
                    let hover = ax::pointer_focus_is_protected(pid);
                    // Model a pointer entering the parent from another app:
                    // the front PID alone cannot protect this destination.
                    let accepts = ax::accepts_pointer_focus(parent, pid, std::process::id() as i32);
                    if front_pid() == pid
                        && current == attached
                        && hover == attached
                        && accepts != attached
                    {
                        break;
                    }
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "Hoja adjunta={attached}, foco protegido={current}, cursor protegido={hover}, destino permitido={accepts}"
                        ));
                    }
                    pump(0.025);
                }
            }
            println!(
                "PASS: hoja AppKit vacía, bloqueo de foco y destino bajo el cursor y recuperación al cerrarla."
            );
        }
        return check_shared_app_tabs(&mut manager, &ids, pid, space, area);
    }
    let mut desktop = Desktop::configured(Layout::Spiral, None);
    desktop.reconcile_at(&ids[..3], area, 10., None);
    if scenes_only {
        manager.restrict_scene_fixture();
        manager.desktops.insert(space, desktop);
        check_template_undo(&mut manager, space, area, &ids[..3])?;
        if two_displays {
            // This phase finishes with all primary windows floating. Never
            // carry that model into the separate legacy tiled-layout scenario.
            let mut probe = Manager::default();
            probe.restrict_scene_fixture();
            let local = admit_launched_fixture(&mut probe, pid, area);
            if local.len() != 3 || !ids[..3].iter().all(|id| local.contains(id)) {
                return Err("Inventario de prueba inicial inesperado.".into());
            }
            probe.floating.clear();
            probe
                .desktops
                .insert(space, manager.desktops[&space].clone());
            check_scene_displays(&mut probe, pid, &ids, space)?;
        }
        return crate::ui::diagnostics::check_scene_fixture(manager, &ids[..3], pid, area, |id| {
            send(&format!("restore-scene:{id}"), &mut input, &mut output)
        });
    }
    for (target, id) in ids.iter().zip(&ids[1..]) {
        desktop = desktop
            .proposed_drop(*id, DropIntent::Group(*target), area, 10.)
            .ok_or("No se pudo agrupar fixture")?;
    }
    manager.desktops.insert(space, desktop);
    if mode == "--check-tab-transfer" {
        return super::drag_diagnostics::check_transfer(&mut manager, &ids, space, area);
    }
    super::drag_diagnostics::check(&mut manager, &ids, space, area)?;
    send("rename", &mut input, &mut output)?;
    let frames = manager.desktops[&space].window_frames(area, 10.);
    manager.draw_strips(space, &frames, primary_height(), 0, false);
    unsafe {
        let scroll: Obj = msg_send![&*manager.strips[0].panel, contentView];
        let document: Obj = msg_send![scroll, documentView];
        let tab: Obj = msg_send![document, viewWithTag:ids[0] as isize];
        let title: Option<Retained<NSString>> = msg_send![tab, title];
        if title.is_none_or(|value| value.to_string() != UPDATED_TITLE) {
            return Err("La pestaña conservó el título AX anterior al cambio.".into());
        }
    }
    println!("PASS: el título nuevo de la ventana llegó al botón de la pestaña.");
    let retire = |manager: &mut Manager| -> Result<(), String> {
        let identities = ws::all_window_ids().ok_or("Sin instantánea del compositor")?;
        manager.retire_closed_windows(&HashSet::new(), Some(&identities));
        Ok(())
    };
    manager.close_tab(ids[0])?;
    pump(0.15);
    retire(&mut manager)?;
    if manager.windows.len() != 3 || manager.desktops[&space].groups()[0].members.len() != 3 {
        return Err("Un cierre vetado eliminó un miembro".into());
    }
    send("disable-close", &mut input, &mut output)?;
    let before = manager.desktops[&space].clone();
    if manager.close_tab(ids[0]).is_ok() || manager.desktops[&space] != before {
        return Err("Un botón de cierre deshabilitado se trató como enviado.".into());
    }
    send("enable-close", &mut input, &mut output)?;
    for command in ["minimize", "restore", "hide", "show"] {
        send(command, &mut input, &mut output)?;
        retire(&mut manager)?;
        if manager.windows.len() != 3 || manager.desktops[&space].groups()[0].members.len() != 3 {
            return Err(format!("{command} se confundió con destruir la ventana"));
        }
    }
    send("allow", &mut input, &mut output)?;
    for index in 0..2 {
        let closing = if index == 0 {
            ids[1]
        } else {
            manager.desktops[&space].order[0]
        };
        let was_active = manager.desktops[&space].tab_role(closing);
        if was_active != Some(index == 1) {
            return Err("La prueba no cubre cierre inactivo y activo".into());
        }
        if index == 0 {
            send("delay-close-once", &mut input, &mut output)?;
            crate::ui::diagnostics::check_reentrant_close(&mut manager, closing)?;
        } else {
            let context = manager.tab_context(closing)?;
            manager.perform_tab_action(&context, TabAction::Close)?;
        }
        pump(if index == 0 { 0.5 } else { 0.15 });
        if ws::ordered_in(closing) != Some(false)
            || !ax::destroyed(manager.windows[&closing].element.0)
        {
            return Err("El fixture no confirmó la retirada y destrucción AX".into());
        }
        retire(&mut manager)?;
        if manager.windows.contains_key(&closing)
            || manager.desktops[&space].tab_role(closing).is_some()
        {
            return Err("La reconciliación dejó una pestaña fantasma".into());
        }
    }
    let remaining = &manager.desktops[&space];
    let [survivor] = remaining.order.as_slice() else {
        return Err("El cierre no conservó exactamente un hueco superviviente".into());
    };
    if manager.windows.len() != 1
        || !manager.windows.contains_key(survivor)
        || ws::ordered_in(*survivor) != Some(true)
        || remaining.window_frames(area, 10.) != remaining.frames(area, 10.)
    {
        return Err("El último miembro no recuperó el hueco sin cabecera".into());
    }
    println!(
        "PASS: × reentrante entregada una vez; caducidad/pausa conservan la ventana; petición AX sobre pestaña inactiva/activa, veto nativo conservado, minimizar/ocultar no destruyen miembros, cierre retenido retirado por reconciliación y singleton sin cabecera. Solo fixtures elevados; preferencias intactas."
    );
    Ok(())
}
