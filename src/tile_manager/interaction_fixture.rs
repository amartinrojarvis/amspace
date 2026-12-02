//! No global CGEvents and no unfiltered manager tick. Only the PID/IDs created
//! by close_diagnostics enter this manager. WindowServer is the geometry oracle.
use super::*;

pub(super) fn check(
    manager: &mut Manager,
    ids: &[u32],
    key: Workspace,
    area: NSRect,
) -> Result<(), String> {
    let suite = NSString::from_str(&format!("amspace.010.interaction.{}", std::process::id()));
    let defaults: Retained<AnyObject> = unsafe {
        let o: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
        msg_send![o,initWithSuiteName:&*suite]
    };
    let prefs = Retained::as_ptr(&defaults) as Obj;
    let result = (|| {
        save(prefs, "tile.animate", 1);
        manager.active_areas = spaces::visible_desktops()
            .into_iter()
            .filter_map(|k| super::area(k.0).map(|r| (k, r)))
            .collect();
        let mut baseline = Desktop::configured(Layout::Spiral, None);
        baseline.reconcile_at(&ids[..2], area, 10., None);
        let frames = baseline.window_frames(area, 10.);
        let (grab, source) = frames[0];
        let (other, neighbour) = frames[1];
        let vertical = (source.origin.x - neighbour.origin.x).abs()
            > (source.origin.y - neighbour.origin.y).abs();
        let point = if vertical {
            NSPoint::new(
                source.origin.x + source.size.width - 1.,
                source.origin.y + source.size.height * 0.5,
            )
        } else {
            NSPoint::new(
                source.origin.x + source.size.width * 0.5,
                source.origin.y + source.size.height - 1.,
            )
        };
        let target_at = |delta| {
            let (mut frame, mut cursor) = (source, point);
            if vertical {
                frame.size.width -= delta;
                cursor.x -= delta;
            } else {
                frame.size.height -= delta;
                cursor.y -= delta;
            }
            (frame, cursor)
        };
        let (start_seam, third) = if vertical {
            (
                source.origin.x + source.size.width + 5.,
                area.origin.x + area.size.width / 3.,
            )
        } else {
            (
                source.origin.y + source.size.height + 5.,
                area.origin.y + area.size.height / 3.,
            )
        };
        let axis = usize::from(!vertical);
        let (first, first_pointer) = target_at(start_seam - third - 10.);
        let (held, held_pointer) = target_at(start_seam - third - 18.);
        let (past, past_pointer) = target_at(start_seam - third + 27.);
        let (hand, pointer) = target_at(start_seam - third + 3.);
        let mut final_layout = None;
        for (preview, enabled) in [(true, false), (true, true), (false, false), (false, true)] {
            save(prefs, "tile.resize.preview", isize::from(preview));
            save(prefs, "tile.resize.live", isize::from(enabled));
            let reduced = !preview && !enabled;
            manager.set_reduce_motion(reduced);
            manager.cancel_drag();
            manager.desktops.insert(key, baseline.clone());
            manager.events.authority_missing = false;
            for &(id, frame) in &frames {
                if !ax::set_frame(manager.windows[&id].element.0, frame) {
                    return Err("AX rechazó la preparación del fixture.".into());
                }
            }
            let settle = Instant::now() + Duration::from_millis(400);
            while !frames
                .iter()
                .all(|&(id, r)| ws::bounds(id).is_some_and(|f| near(f, r)))
            {
                if Instant::now() >= settle {
                    return Err("El fixture no alcanzó los marcos de partida.".into());
                }
                diagnostics::pump(0.005);
            }
            // The referee deliberately restored a different layout outside the
            // manager. Publish that verified baseline, not the previous run's
            // last observed frame, exactly as a fresh native inventory does.
            for &(id, frame) in &frames {
                manager.observed_frames.insert(
                    id,
                    ObservedFrame {
                        pid: manager.windows[&id].pid,
                        space: key,
                        area,
                        frame,
                    },
                );
            }
            manager.mouse_event(
                prefs,
                true,
                point,
                Some(crate::tile_mouse::Grab {
                    pid: manager.windows[&grab].pid,
                    id: grab,
                    frame: source,
                }),
            );
            if !manager.native_pointer_captured() {
                return Err(format!(
                    "El borde del fixture no se capturó: Space={key:?}, autoridad ausente={}, reentrada={}, seguro={}, modo={:?}, áreas={:?}, elegible={}, botón={}.",
                    manager.events.authority_missing,
                    manager.space_reentry.is_some(),
                    crate::focus::secure_input(),
                    crate::desktop_mode::current(),
                    manager.active_areas,
                    manager.can_tile_drag(grab, key),
                    manager.pressed
                ));
            }
            // Represents the external owner's geometry change; does not pretend
            // to measure a physical gesture or the asynchronous global monitor.
            deliver_motion(manager, prefs, grab, first, first_pointer)?;
            if !manager.magnet_glow.visible(axis) {
                return Err("Sin brillo en el tercio alcanzable al primer movimiento.".into());
            }
            let guide_visible = manager
                .preview
                .iter()
                .any(|p| unsafe { msg_send![&**p, isVisible] });
            if guide_visible != preview {
                return Err(format!(
                    "Guía al primer movimiento={guide_visible}, esperada={preview}; en vivo={enabled}, captura={:?}, marco nativo={:?}, Space real={:?}, destino={key:?}.",
                    manager
                        .drag
                        .as_ref()
                        .map(|d| (d.id, d.start, d.point, d.moved, d.resized)),
                    ws::bounds(grab),
                    spaces::window_space(grab)
                ));
            }
            if !ws::bounds(grab).is_some_and(|r| near(r, first))
                || (!enabled && !ws::bounds(other).is_some_and(|r| near(r, neighbour)))
            {
                return Err("La primera muestra movió una ventana sin permiso.".into());
            }
            if reduced {
                if manager.magnet_glow.has_elastic(axis) {
                    return Err("Reducir movimiento no suprimió el rebote.".into());
                }
            } else if preview && !enabled {
                check_elastic(&manager.magnet_glow, axis)?;
            }
            deliver_motion(manager, prefs, grab, held, held_pointer)?;
            if !manager.magnet_glow.visible(axis) {
                return Err("El imán soltó el divisor dentro del umbral de salida.".into());
            }
            deliver_motion(manager, prefs, grab, past, past_pointer)?;
            if manager.magnet_glow.visible(axis) || manager.magnet_glow.has_elastic(axis) {
                return Err("El brillo quedó atrapado al sobrepasar el tercio.".into());
            }
            diagnostics::pump(1. / 60.);
            deliver_motion(manager, prefs, grab, hand, pointer)?;
            if !manager.magnet_glow.visible(axis) {
                return Err(
                    "La división no recuperó la muesca al volver desde el otro lado.".into(),
                );
            }
            let deadline = Instant::now() + Duration::from_millis(300);
            let changed = loop {
                let frame = ws::bounds(other).ok_or("Desapareció la vecina")?;
                if !near(frame, neighbour) {
                    break true;
                }
                if !enabled || Instant::now() >= deadline {
                    break false;
                }
                diagnostics::pump(0.005);
            };
            let untouched = ws::bounds(grab).is_some_and(|r| near(r, hand));
            if !untouched || changed != enabled {
                return Err(format!(
                    "Antes de soltar: modo en vivo={enabled}, vecina cambió={changed}, ventana agarrada intacta={untouched}, lote={:?}.",
                    manager.live
                ));
            }
            let started = Instant::now();
            let cause = timing::begin(timing::Source::Release, None);
            {
                let _scope = timing::enter(cause);
                timing::mark(Effect::Delivered);
                manager.mouse_event(prefs, false, pointer, None);
            }
            let actual = manager.desktops[&key].clone();
            if actual == baseline || final_layout.as_ref().is_some_and(|d| d != &actual) {
                return Err(
                    "El reparto final no refleja el mismo gesto en las dos modalidades.".into(),
                );
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while manager.drain_direct() {
                if Instant::now() >= deadline {
                    return Err("El lote final no cedió el hilo.".into());
                }
                diagnostics::pump(0.001);
            }
            if !manager.transitions.is_empty() {
                return Err("El gesto final lanzó otra animación.".into());
            }
            let targets = actual.window_frames(area, 10.);
            let target = targets
                .iter()
                .find(|(id, _)| *id == grab)
                .ok_or("Desapareció la ventana agarrada")?
                .1;
            let seam = if vertical {
                target.origin.x + target.size.width
            } else {
                target.origin.y + target.size.height
            } + 5.;
            if (seam - third).abs() > 0.51
                || manager.magnet_glow.visible(axis)
                || manager.magnet_glow.has_elastic(axis)
            {
                return Err(format!(
                    "Soltado magnético: división {seam}, tercio {third} o brillo residual."
                ));
            }
            loop {
                let visible = targets
                    .iter()
                    .filter_map(|(id, _)| Some(((manager.windows[id].pid, *id), ws::bounds(*id)?)))
                    .collect::<HashMap<_, _>>();
                manager.verify_placements(&[(key, area)], &visible, false, &mut HashMap::new());
                if manager.verifications.is_empty()
                    && targets.iter().all(|(id, target)| {
                        visible
                            .get(&(manager.windows[id].pid, *id))
                            .is_some_and(|r| near(*r, *target))
                            && ax::geometry(manager.windows[id].element.0)
                                .is_some_and(|(p, s)| near(NSRect::new(p, s), *target))
                    })
                {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err("El up no produjo el reparto final en AX y WindowServer.".into());
                }
                diagnostics::pump(0.003);
            }
            final_layout = Some(actual);
            println!(
                "PASS: atracción, retención, sobrepaso libre y reentrada; guía={preview}, en vivo={enabled}, reducir movimiento={reduced}, vecina cambió antes del up={changed}, agarrada intacta; tercio final AX y WindowServer tras el up en {:.2} ms, sin brillo residual.",
                started.elapsed().as_secs_f64() * 1000.
            );
        }
        Ok(())
    })();
    unsafe {
        let _: () = msg_send![&defaults,removePersistentDomainForName:&*suite];
    }
    result
}

fn check_elastic(glow: &magnets::Feedback, axis: usize) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(450);
    let mut approach = 0f64;
    let mut overshoot = 0f64;
    loop {
        if let Some(offset) = glow.presented_offset(axis) {
            approach = approach.max(offset);
            overshoot = overshoot.min(offset);
            if approach > 2. && overshoot < -0.5 && offset.abs() < 0.1 && !glow.has_elastic(axis) {
                println!(
                    "PASS: Core Animation presentó atracción ({approach:.2} pt), rebote ({overshoot:.2} pt) y reposo con el brillo visible."
                );
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "El brillo no mostró entrada, sobrepaso y reposo: {approach:.2}, {overshoot:.2}."
            ));
        }
        diagnostics::pump(0.005);
    }
}

fn deliver_motion(
    manager: &mut Manager,
    prefs: Obj,
    grab: u32,
    hand: NSRect,
    pointer: NSPoint,
) -> Result<(), String> {
    if !ax::set_frame(manager.windows[&grab].element.0, hand) {
        return Err("El propietario no aceptó su cambio de tamaño.".into());
    }
    let settle = Instant::now() + Duration::from_millis(400);
    while !ws::bounds(grab).is_some_and(|frame| near(frame, hand)) {
        if Instant::now() >= settle {
            return Err("El compositor no confirmó el resize externo.".into());
        }
        diagnostics::pump(0.002);
    }
    let cause = timing::begin(timing::Source::Motion, None);
    let _scope = timing::enter(cause);
    timing::mark(Effect::Delivered);
    manager.mouse_motion(prefs, pointer, Duration::from_nanos(16_666_667));
    Ok(())
}
