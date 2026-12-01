//! Opt-in, real Finder-style file drag. Source and recipient are separate disposable PIDs.
use super::*;
use std::{fs, path::Path};

fn launch<const N: usize>(helper: &Path, role: &str) -> Result<(Fixture, [u32; N]), String> {
    let mut child = Fixture(
        Command::new(helper)
            .arg(role)
            .args(std::env::args().filter(|s| matches!(s.as_str(), "--secondary" | "--reject")))
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    let mut ready = String::new();
    BufReader::new(child.0.stdout.take().ok_or("Sin salida del fixture")?)
        .read_line(&mut ready)
        .map_err(|e| e.to_string())?;
    let ids = ready
        .split_whitespace()
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| format!("El fixture {role} no creó las {N} ventanas"))?;
    Ok((child, ids))
}

fn wait_for(mut condition: impl FnMut() -> bool, why: &str) -> Result<(), String> {
    let until = Instant::now() + Duration::from_secs(4);
    while !condition() {
        if Instant::now() >= until {
            return Err(why.to_owned());
        }
        pump(0.01);
    }
    Ok(())
}

// AppKit transfers a newly created NSDraggingSession to the WindowServer
// asynchronously. Deliver genuine motion across each boundary, not a cursor warp.
fn drag_to(from: NSPoint, to: NSPoint) -> Result<(), String> {
    for step in 1..=12 {
        let t = f64::from(step) / 12.;
        post_mouse(
            6,
            NSPoint::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
        )?;
        pump(0.012);
    }
    Ok(())
}

fn hit(point: NSPoint) -> u32 {
    let screen = NSPoint::new(point.x, primary_height() - point.y);
    let number: isize = unsafe {
        msg_send![class!(NSWindow), windowNumberAtPoint:screen, belowWindowWithWindowNumber:0isize]
    };
    u32::try_from(number).unwrap_or_default()
}

fn cancel_source(pid: i32) {
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(src: ax::Cf, code: u16, down: bool) -> ax::Cf;
        fn CGEventPostToPid(pid: i32, event: ax::Cf);
    }
    unsafe {
        for down in [true, false] {
            if let Some(key) = ax::Owned::new(CGEventCreateKeyboardEvent(ptr::null(), 53, down)) {
                CGEventPostToPid(pid, key.0);
            }
        }
    }
}

extern "C-unwind" fn reveal_tab(_: Obj, _: Sel, button: Obj, owner: i32) {
    STATE.with_borrow_mut(|state| {
        if let Some(manager) = state {
            let accepted = manager.reveal_file_tab(button, owner);
            if trace_tiling() {
                eprintln!("spring native reveal accepted={accepted}");
            }
        }
    });
}

// A failure must not release a test document over somebody else's window.
struct ReleaseSource {
    pid: i32,
    id: u32,
    down: bool,
    origin: NSPoint,
}
impl Drop for ReleaseSource {
    fn drop(&mut self) {
        if self.down {
            unsafe extern "C" {
                fn CGEventCreateMouseEvent(
                    src: ax::Cf,
                    kind: u32,
                    at: NSPoint,
                    button: u32,
                ) -> ax::Cf;
                fn CGEventPostToPid(pid: i32, event: ax::Cf);
            }
            unsafe {
                cancel_source(self.pid);
                if let Some(up) =
                    ax::Owned::new(CGEventCreateMouseEvent(ptr::null(), 2, self.origin, 0))
                {
                    CGEventPostToPid(self.pid, up.0);
                    // Targeted cleanup ends AppKit tracking, but cannot clear the
                    // synthetic global down. Pair it over our own source only.
                    pump(0.05);
                    if hit(self.origin) == self.id {
                        let _ = post_mouse(2, self.origin);
                    }
                }
            }
        }
    }
}

pub(crate) fn check() -> Result<(), String> {
    let helper = std::env::var_os("AMSPACE_FILE_DRAG_FIXTURE")
        .ok_or("Usa scripts/check-tab-file-drag.sh con el bundle compilado.")?;
    let helper = Path::new(&helper);
    let dir = helper.parent().ok_or("Sin directorio de prueba")?;
    let reject = std::env::args().any(|a| a == "--reject");
    let cancel = std::env::args().any(|a| a == "--cancel");
    if !ax::trusted() || crate::focus::secure_input() {
        return Err("Se necesita Accesibilidad y entrada no protegida.".into());
    }
    let app: Obj = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    unsafe {
        let _: bool = msg_send![app, setActivationPolicy:1isize];
        let _: () = msg_send![app, finishLaunching];
        let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
        if buttons != 0 {
            return Err("Hay un botón físico pulsado; no se inició la prueba.".into());
        }
    }
    let (recipient, wanted, other_owner, cover) = if std::env::args().any(|a| a == "--secondary") {
        let (target, [wanted]) = launch(helper, "one")?;
        let (other, [cover]) = launch(helper, "cover")?;
        (target, wanted, Some(other), cover)
    } else {
        let (target, [wanted, cover]) = launch(helper, "target")?;
        (target, wanted, None, cover)
    };
    let (source, [source_id]) = launch(helper, "source")?;
    let pid = recipient.0.id() as i32;
    let cover_pid = other_owner
        .as_ref()
        .map_or(pid, |other| other.0.id() as i32);
    let frame = ws::owned_visible_frame(pid, wanted).ok_or("Sin marco del receptor")?;
    let space_id = spaces::window_space(wanted).ok_or("Sin escritorio del receptor")?;
    let (space, area) = spaces::visible_desktops()
        .into_iter()
        .filter_map(|k| Some((k, super::super::area(k.0)?)))
        .find(|(k, a)| k.1 == space_id && overlap(*a, frame) > 0.)
        .ok_or("El receptor no está en un escritorio visible")?;
    let target: Retained<AnyObject> = unsafe {
        let mut b = ClassBuilder::new(c"AMSpaceFileDragCheck", class!(NSObject))
            .ok_or("Clase duplicada")?;
        b.add_method(
            sel!(selectTileTab:),
            select as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        b.add_method(
            sel!(revealFileTab:owner:),
            reveal_tab as extern "C-unwind" fn(Obj, Sel, Obj, i32),
        );
        msg_send![b.register(), new]
    };
    let mut manager = Manager::with_tab_target(target);
    manager.active_areas.push((space, area));
    let mut desk = Desktop::configured(Layout::Spiral, None);
    desk.reconcile_at(&[wanted, cover], area, 10., None);
    let desk = desk
        .proposed_drop(cover, DropIntent::Group(wanted), area, 10.)
        .ok_or("No cabe la pila de prueba")?;
    for (id, pid) in [(wanted, pid), (cover, cover_pid)] {
        let mut element = None;
        wait_for(
            || {
                element = ax::window_for_id(pid, id);
                element.is_some()
            },
            "AX no publicó el receptor",
        )?;
        manager.windows.insert(
            id,
            Managed {
                pid,
                space,
                original: frame,
                original_area: area,
                element: element.unwrap(),
            },
        );
    }
    manager.desktops.insert(space, desk);
    manager.draw_strips(space, &[(cover, frame)], primary_height(), 0, false);
    let strip = manager
        .strips
        .first()
        .ok_or("No se creó la tira del mosaico")?;
    let (bar, tab) = unsafe {
        // Both external fixtures float above the user's work; keep their test strip above them too.
        let _: () = msg_send![&*strip.panel, setLevel:4isize];
        let _: () = msg_send![&*strip.panel, orderFrontRegardless];
        let number: isize = msg_send![&*strip.panel, windowNumber];
        let scroll: Obj = msg_send![&*strip.panel, contentView];
        let document: Obj = msg_send![scroll, documentView];
        let button: Option<Retained<AnyObject>> = msg_send![document, viewWithTag:wanted as isize];
        let button = button.ok_or("Sin botón de la pestaña oculta")?;
        let r: NSRect = msg_send![&button, bounds];
        let p = NSPoint::new(r.size.width / 2., r.size.height / 2.);
        let p: NSPoint = msg_send![&button, convertPoint:p, toView:ptr::null::<AnyObject>()];
        let p: NSPoint = msg_send![&*strip.panel, convertPointToScreen:p];
        (number as u32, NSPoint::new(p.x, primary_height() - p.y))
    };
    STATE.with_borrow_mut(|s| *s = Some(manager));
    let _panels = Panels;
    let _cursor = Cursor(pointer());
    let center = |r: NSRect| {
        NSPoint::new(
            r.origin.x + r.size.width / 2.,
            r.origin.y + r.size.height / 2.,
        )
    };
    let src = center(
        ws::owned_visible_frame(source.0.id() as i32, source_id).ok_or("Sin marco del origen")?,
    );
    let dest = center(frame);
    wait_for(
        || hit(src) == source_id && hit(tab) == bar && hit(dest) == cover,
        "Una ventana ajena cubre el recorrido; no se enviaron eventos",
    )?;
    let mut release = ReleaseSource {
        pid: source.0.id() as i32,
        id: source_id,
        down: true,
        origin: src,
    };
    post_mouse(5, src)?;
    post_mouse(1, src)?;
    pump(0.07);
    let near_source = NSPoint::new(src.x + 18., src.y);
    post_mouse(6, near_source)?;
    wait_for(
        || dir.join("started").exists(),
        "AppKit no inició el arrastre de archivos",
    )?;
    drag_to(near_source, dest)?;
    let front = cover.to_string();
    wait_for(
        || fs::read_to_string(dir.join("over")).as_deref().ok() == Some(&front),
        "AppKit no anunció la entrada en el receptor previo a la pestaña",
    )?;
    drag_to(dest, tab)?;
    pump(0.04);
    drag_to(tab, near_source)?;
    pump(0.85);
    if ws::window_above(cover, wanted) != Some(true) {
        return Err("Pasar de largo abrió una pestaña".into());
    }
    drag_to(near_source, tab)?;
    if cancel {
        pump(0.035);
        cancel_source(release.pid);
        wait_for(
            || dir.join("ended").exists(),
            "Escape no canceló el arrastre nativo",
        )?;
        pump(0.85);
        if fs::read_to_string(dir.join("ended")).as_deref().ok() != Some("0")
            || !matches!(fs::metadata(dir.join("receipt")), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            || ws::window_above(cover, wanted) != Some(true)
        {
            return Err("Escape dejó una apertura o entrega pendiente".into());
        }
        println!(
            "PASS: Escape canceló la sesión AppKit sobre la pestaña sin seleccionarla ni entregar el archivo."
        );
        return Ok(());
    }
    wait_for(
        || ws::window_above(wanted, cover) == Some(true),
        "La permanencia no reveló la ventana receptora",
    )?;
    drag_to(tab, dest)?;
    // The drag image can cover the cursor in WindowServer. Ask the actual
    // receiving NSView, not the image, before releasing the file.
    let receiver = wanted.to_string();
    wait_for(
        || fs::read_to_string(dir.join("over")).as_deref().ok() == Some(&receiver),
        "El receptor no recibió draggingEntered:; se cancela sin soltar globalmente",
    )?;
    post_mouse(2, dest)?;
    release.down = false;
    wait_for(
        || dir.join("ended").exists(),
        "El proceso origen no recibió fin del arrastre",
    )?;
    let ended = fs::read_to_string(dir.join("ended")).map_err(|e| e.to_string())?;
    let receipt = fs::read_to_string(dir.join("receipt"));
    if reject {
        if ended != "0"
            || !matches!(receipt, Err(ref e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err("El rechazo del receptor produjo una entrega".into());
        }
    } else if ended != "1" || receipt.as_deref().ok() != Some(&format!("{wanted} 1")) {
        return Err(format!(
            "Destino/operación incorrectos: entrega={receipt:?}, origen={ended}"
        ));
    }
    println!(
        "PASS: cruzar no selecciona; la pausa revela la ventana oculta; operación nativa={ended} y entregas={}; fuente externa, pila con {} propietario(s).",
        usize::from(!reject),
        1 + usize::from(cover_pid != pid)
    );
    Ok(())
}
