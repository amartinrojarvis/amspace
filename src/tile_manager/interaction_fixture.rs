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
        // A persisted two-slot split lets one real display exercise both axes.
        // Start off every notch so even reaching the midpoint is a native resize.
        let all_dividers = [true, false].into_iter().flat_map(|vertical| {
            [true, false].into_iter().flat_map(move |first| {
                (2..=4).map(move |mark| (vertical, first, mark, false, false, true, false))
            })
        });
        let extra = [
            (true, true, 2, true, false, true, false),
            (true, true, 2, true, true, true, false),
            (true, true, 2, false, true, true, false),
            (false, true, 3, true, true, true, true),
            (true, false, 4, false, false, false, false),
            (false, false, 2, true, true, false, false),
        ];
        for (vertical, first_side, mark, preview, enabled, magnetic, switch_off) in
            all_dividers.chain(extra)
        {
            let mut baseline = Desktop::configured(Layout::Spiral, None);
            baseline.reconcile_at(&ids[..2], area, 10., None);
            let direction = if vertical { 'v' } else { 'h' };
            if !baseline.restore_distribution(&format!("2 1 2 0 0 {direction}0.42 w0 w1")) {
                return Err("No se pudo preparar el divisor del fixture.".into());
            }
            let frames = baseline.window_frames(area, 10.);
            let (grab, source) = frames[usize::from(!first_side)];
            let (other, neighbour) = frames[usize::from(first_side)];
            let (base, span, low, size, cross) = if vertical {
                (
                    area.origin.x,
                    area.size.width,
                    source.origin.x,
                    source.size.width,
                    source.origin.y + source.size.height / 2.,
                )
            } else {
                (
                    area.origin.y,
                    area.size.height,
                    source.origin.y,
                    source.size.height,
                    source.origin.x + source.size.width / 2.,
                )
            };
            let edge = if first_side { low + size } else { low };
            let gap = if first_side { 5. } else { -5. };
            let inset = if first_side { -1. } else { 1. };
            let locate_point = |at| {
                if vertical {
                    NSPoint::new(at + inset, cross)
                } else {
                    NSPoint::new(cross, at + inset)
                }
            };
            let point = locate_point(edge);
            let stop = base + span * f64::from(mark) / 6.;
            let target_at = |offset| {
                let at = stop + offset - gap;
                let delta = at - edge;
                let mut frame = source;
                match (vertical, first_side) {
                    (true, true) => frame.size.width += delta,
                    (true, false) => {
                        frame.origin.x += delta;
                        frame.size.width -= delta;
                    }
                    (false, true) => frame.size.height += delta,
                    (false, false) => {
                        frame.origin.y += delta;
                        frame.size.height -= delta;
                    }
                }
                (frame, locate_point(at))
            };
            let axis = usize::from(!vertical);
            let (first, first_pointer) = target_at(10.);
            let (held, held_pointer) = target_at(18.);
            let (past, past_pointer) = target_at(-27.);
            let (hand, pointer) = target_at(-5.);
            let magnets_off = |manager: &Manager| {
                (0..2)
                    .all(|i| !manager.magnet_glow.visible(i) && !manager.magnet_glow.has_elastic(i))
            };
            if !magnetic {
                save(prefs, MAGNET_PREF, 0);
            }
            save(prefs, "tile.resize.preview", isize::from(preview));
            save(prefs, "tile.resize.live", isize::from(enabled));
            let reduced = !preview && !enabled && first_side;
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
            if magnetic != manager.magnet_glow.visible(axis)
                || manager.magnet_glow.visible(1 - axis)
                || (!magnetic && !magnets_off(manager))
            {
                return Err(format!(
                    "Brillo inicial incorrecto: divisor {direction}, muesca {mark}/6, lado inicial={first_side}, imán={magnetic}."
                ));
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
            if magnetic {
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
                if !magnets_off(manager) {
                    return Err("El brillo quedó atrapado al sobrepasar la muesca.".into());
                }
                diagnostics::pump(1. / 60.);
            }
            deliver_motion(manager, prefs, grab, hand, pointer)?;
            if magnetic != manager.magnet_glow.visible(axis) {
                return Err(
                    "La división no respetó el ajuste al entrar desde el otro lado.".into(),
                );
            }
            if switch_off {
                // Release at the very same frame and point: a stale guide
                // would otherwise commit the previously snapped division.
                save(prefs, MAGNET_PREF, 0);
                manager.set_magnet_enabled(false);
                if !magnets_off(manager) {
                    return Err("Al desactivar el ajuste quedó un brillo o rebote activo.".into());
                }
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
            let seam = match (vertical, first_side) {
                (true, true) => target.origin.x + target.size.width,
                (true, false) => target.origin.x,
                (false, true) => target.origin.y + target.size.height,
                (false, false) => target.origin.y,
            } + gap;
            let expected = if magnetic && !switch_off {
                stop
            } else {
                stop - 5.
            };
            if (seam - expected).abs() > 0.51 || !magnets_off(manager) {
                return Err(format!(
                    "Divisor {direction}, muesca {mark}/6, lado inicial={first_side}: soltado {seam}, esperado {expected}, o brillo residual."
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
            println!(
                "PASS: divisor {direction}, muesca {mark}/6, lado inicial={first_side}, imán={magnetic}, apagado durante el gesto={switch_off}, guía={preview}, en vivo={enabled}, reducir movimiento={reduced}; reparto final AX y WindowServer tras el up en {:.2} ms, sin brillo residual.",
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
