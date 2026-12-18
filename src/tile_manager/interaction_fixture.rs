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
        let bounce = std::env::args().any(|a| a == "--bounce-fixture");
        manager.set_resize_bounce(bounce);
        let mut pulses = 0;
        // Start off every notch so even reaching the midpoint is a native resize.
        let all_dividers = [true, false].into_iter().flat_map(|vertical| {
            [true, false].into_iter().flat_map(move |first| {
                (2..=4).map(move |mark| (vertical, first, mark, false, false, true, false))
            })
        });
        let extra = [
            (true, true, 2, true, false, true, false),
            (false, true, 3, true, false, true, false),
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
            let (first, first_pointer) = target_at(14.);
            let (held, held_pointer) = target_at(17.);
            let (yielded, yielded_pointer) = target_at(23.);
            let (past, past_pointer) = target_at(31.);
            let (hand, pointer) = target_at(-5.);
            let guide = (axis, stop);
            let magnets_off = |manager: &Manager| {
                !manager.animating_magnetic_edge()
                    && (0..2).all(|i| {
                        !manager.magnet_glow.visible(i) && !manager.magnet_glow.has_elastic(i)
                    })
            };
            let division = |frame: NSRect| {
                (match (vertical, first_side) {
                    (true, true) => frame.origin.x + frame.size.width,
                    (true, false) => frame.origin.x,
                    (false, true) => frame.origin.y + frame.size.height,
                    (false, false) => frame.origin.y,
                }) + gap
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
            if (!magnetic && !ws::bounds(grab).is_some_and(|r| near(r, first)))
                || (!enabled && !ws::bounds(other).is_some_and(|r| near(r, neighbour)))
            {
                return Err("La primera muestra movió una ventana sin permiso.".into());
            }
            if magnetic {
                let (lo, hi, flash) =
                    settle_edge(manager, prefs, grab, guide, first_pointer, division, stop)?;
                if reduced {
                    if manager.magnet_glow.has_elastic(axis) {
                        return Err("Reducir movimiento no suprimió el rebote.".into());
                    }
                } else if preview && !enabled {
                    if lo > stop - 0.6 || hi < stop + 8. || flash < 0.2 {
                        return Err(format!(
                            "El borde nativo no completó la entrada elástica: {lo:.2}…{hi:.2}; muesca {stop:.2}, destello {flash:.2}."
                        ));
                    }
                    if std::env::var_os("AMSPACE_MAGNET_CAPTURE").is_some() {
                        let panel = manager
                            .magnet_glow
                            .panel(axis)
                            .ok_or("Falta el panel del imán")?;
                        crate::ui::diagnostics::capture_window(
                            panel,
                            &format!(".cache/magnetic-glow-{direction}.png"),
                        )?;
                    }
                }
                deliver_motion(manager, prefs, grab, held, held_pointer)?;
                let proposed_split = |manager: &Manager| {
                    manager
                        .resize_guide
                        .as_ref()?
                        .frames
                        .iter()
                        .find(|(id, _)| *id == grab)
                        .map(|(_, r)| division(*r))
                };
                if !manager.magnet_glow.visible(axis)
                    || !proposed_split(manager).is_some_and(|at| (at - stop).abs() < 0.51)
                {
                    return Err("El imán soltó el divisor dentro del umbral de retención.".into());
                }
                settle_edge(manager, prefs, grab, guide, held_pointer, division, stop)?;
                deliver_motion(manager, prefs, grab, yielded, yielded_pointer)?;
                let eased = proposed_split(manager);
                // WindowServer can round the requested 23 pt input. Require
                // a clearly intermediate split, neither retained nor free.
                if !eased.is_some_and(|at| (4. ..19.).contains(&(at - stop)))
                    || !manager.magnet_glow.visible(axis)
                {
                    return Err(format!(
                        "La división no cedió gradualmente: {eased:?}, muesca {stop}."
                    ));
                }
                settle_edge(
                    manager,
                    prefs,
                    grab,
                    guide,
                    yielded_pointer,
                    division,
                    eased.unwrap(),
                )?;
                // Advance only the hand: this isolates the outward movement
                // driven by AMSpace from a new change made by the owner.
                manager.mouse_motion(prefs, past_pointer, Duration::from_millis(16));
                let (lo, hi, _) = settle_edge(
                    manager,
                    prefs,
                    grab,
                    guide,
                    past_pointer,
                    division,
                    division(past),
                )?;
                if preview && !reduced && (lo > division(past) - 8. || hi < division(past) + 0.6) {
                    return Err(format!(
                        "El borde nativo no rebotó al salir: {lo:.2}…{hi:.2}."
                    ));
                }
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
            if magnetic && !switch_off {
                settle_edge(manager, prefs, grab, guide, pointer, division, stop)?;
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
            if changed != enabled {
                return Err(format!(
                    "Antes de soltar: modo en vivo={enabled}, vecina cambió={changed}, lote={:?}.",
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
                if !bounce
                    || reduced
                    || manager.transitions.len() != 1
                    || !manager
                        .transitions
                        .get(&grab)
                        .is_some_and(|t| t.released && t.recoil.is_some())
                {
                    return Err("El gesto final lanzó otra animación.".into());
                }
                pulses += 1;
            }
            let targets = actual.window_frames(area, 10.);
            let target = targets
                .iter()
                .find(|(id, _)| *id == grab)
                .ok_or("Desapareció la ventana agarrada")?
                .1;
            let seam = division(target);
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
                let visible = PlacementFrames::Index(visible);
                manager.verify_placements(&[(key, area)], &visible, false, &mut HashMap::new());
                if !manager.transitions.is_empty() {
                    manager.animate(&[(key, area)], &visible, &mut HashMap::new(), None);
                }
                if manager.transitions.is_empty()
                    && manager.verifications.is_empty()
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
        if bounce {
            println!("Rebotes al soltar divisores: {pulses}");
            if pulses == 0 {
                return Err("No se comprobó el rebote del divisor".into());
            }
            manager.set_resize_bounce(false);
        }
        super::drag_diagnostics::check_overflow(manager, prefs, ids, key, area)
    })();
    unsafe {
        let _: () = msg_send![&defaults,removePersistentDomainForName:&*suite];
    }
    result
}

fn settle_edge(
    manager: &mut Manager,
    prefs: Obj,
    grab: u32,
    (axis, stop): (usize, f64),
    point: NSPoint,
    division: impl Fn(NSRect) -> f64,
    expected: f64,
) -> Result<(f64, f64, f32), String> {
    let deadline = Instant::now() + Duration::from_millis(400);
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut flash: f32 = 0.;
    let mut fixed = None;
    let mut stacked = false;
    loop {
        let frame = ws::bounds(grab).ok_or("Desapareció la ventana durante el efecto.")?;
        let seam = division(frame);
        lo = lo.min(seam);
        hi = hi.max(seam);
        flash = flash.max(
            manager
                .magnet_glow
                .presented_flash(axis)
                .unwrap_or_default(),
        );
        let visible = manager.magnet_glow.visible(axis);
        if visible {
            let panel = manager
                .magnet_glow
                .panel(axis)
                .ok_or("Falta el panel del imán")?;
            let panel_frame: NSRect = unsafe { msg_send![panel, frame] };
            let guide = appkit(panel_frame, primary_height());
            let center = if axis == 0 {
                guide.origin.x + guide.size.width / 2.
            } else {
                guide.origin.y + guide.size.height / 2.
            };
            if (center - stop).abs() > 0.51 || fixed.is_some_and(|r| r != guide) {
                return Err(format!(
                    "El filamento abandonó su posición fija: {guide:?} (centro {center:.2}, muesca {stop:.2})."
                ));
            }
            fixed = Some(guide);
            if !stacked {
                let id: isize = unsafe { msg_send![panel, windowNumber] };
                match ws::window_above(grab, id as u32) {
                    Some(true) => stacked = true,
                    Some(false) => return Err("El filamento se dibujó sobre la ventana.".into()),
                    None => {}
                }
            }
        }
        let settled = !manager.animating_magnetic_edge() && (seam - expected).abs() <= 0.75;
        if settled && (!visible || stacked) {
            return Ok((lo, hi, flash));
        }
        if Instant::now() >= deadline {
            if settled {
                let panel = manager
                    .magnet_glow
                    .panel(axis)
                    .ok_or("Falta el panel del imán")?;
                let id: isize = unsafe { msg_send![panel, windowNumber] };
                return Err(format!(
                    "WindowServer no confirmó el orden del filamento {id}: Space {:?}, ventana {grab} en {:?}.",
                    spaces::window_space(id as u32),
                    spaces::window_space(grab)
                ));
            }
            return Err(format!(
                "WindowServer no presentó el borde imantado: presentó {seam:.2}, esperado {expected:.2}; rango {lo:.2}…{hi:.2}."
            ));
        }
        diagnostics::pump(0.012);
        if manager.animating_magnetic_edge() {
            manager.mouse_motion(prefs, point, Duration::from_millis(16));
        }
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
