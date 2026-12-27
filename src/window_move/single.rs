//! Fast path for a single ordinary window. A process assignment changes ALL
//! its windows, so absence of siblings requires two independent inventories.
//! Never apply it to rules, hidden senders or an application pinned in Dock.
use super::*;
use objc2_foundation::{NSString, ns_string};

type Assign = unsafe extern "C" fn(i32, i32, u64) -> i32;
type Connection = unsafe extern "C" fn() -> i32;
fn api() -> Option<(Assign, i32)> {
    unsafe {
        let a = libc::dlsym(libc::RTLD_DEFAULT, c"SLSProcessAssignToSpace".as_ptr());
        let c = libc::dlsym(libc::RTLD_DEFAULT, c"SLSMainConnectionID".as_ptr());
        if a.is_null() || c.is_null() {
            return None;
        }
        let connection = std::mem::transmute::<*mut libc::c_void, Connection>(c)();
        (connection != 0).then(|| {
            (
                std::mem::transmute::<*mut libc::c_void, Assign>(a),
                connection,
            )
        })
    }
}
fn unbound(pid: i32) -> bool {
    let Some(bundle) = crate::tile_rules::application_id(pid).filter(|s| !s.is_empty()) else {
        return false;
    };
    unsafe {
        let app: Obj =
            msg_send![class!(NSRunningApplication),runningApplicationWithProcessIdentifier:pid];
        if app.is_null() {
            return false;
        }
        let policy: isize = msg_send![app, activationPolicy];
        if policy != 0 {
            return false;
        }
        let defaults: Obj = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let domain: Obj =
            msg_send![defaults,persistentDomainForName:ns_string!("com.apple.spaces")];
        if !ax::is_dictionary(domain.cast()) {
            return false;
        }
        let bindings = ax::get(domain.cast(), ns_string!("app-bindings"));
        bindings.is_null()
            || (ax::is_dictionary(bindings)
                && ax::get(bindings, &NSString::from_str(&bundle)).is_null())
    }
}
fn alone(
    pid: i32,
    id: u32,
    rows: impl IntoIterator<Item = (i32, u32)>,
    empty: impl Fn(u32) -> bool,
) -> bool {
    let mut found = false;
    for (owner, window) in rows {
        if window == id {
            if owner != pid || found {
                return false;
            }
            found = true;
        } else if owner == pid && !empty(window) {
            return false;
        }
    }
    found
}

pub(super) fn try_send(
    pid: i32,
    id: u32,
    from: Workspace,
    target: u64,
) -> Result<bool, &'static str> {
    let Some((assign, c)) = api() else {
        return Ok(false);
    };
    if !unbound(pid)
        || !ax::application_windows(pid).is_some_and(|w| w.len() == 1 && w.contains_key(&id))
    {
        return Ok(false);
    }
    if super::current_document(pid, id, from).is_none()
        || !spaces::desktop_ids_for_display(from.0).contains(&target)
    {
        return Err(crate::i18n::tr(manual::STOP));
    }
    // Repeat the WindowServer census last, including minimized windows,
    // inactive desktops and other displays. A partial read is never proof.
    if !ws::all_window_ids().is_some_and(|rows| {
        alone(pid, id, rows, |other| {
            spaces::window_spaces(other).is_some_and(|s| s.is_empty())
        })
    }) {
        return Ok(false);
    }
    if super::buttons_down()
        || crate::ui::input_boundary_pending()
        || crate::focus::secure_input()
        || !ws::owned_visible_window(pid, id).is_some_and(|w| w.normal_level)
        || spaces::window_space(id) != Some(from.1)
    {
        return Err(crate::i18n::tr(manual::STOP));
    }
    // Keep these synchronous calls adjacent. No AX, allocations, callbacks,
    // timers or early returns between assigning and clearing. Never retry
    // through another mechanism after submitting a process request.
    let moved = unsafe { assign(c, pid, target) };
    let cleared = unsafe { assign(c, pid, 0) };
    if std::env::var_os("AMSPACE_TRACE_TRANSFERS").is_some() {
        eprintln!("single pid={pid} id={id} target={target} submit={moved} clear={cleared}");
    }
    if cleared != 0 {
        return Err(crate::i18n::tr(
            "No se pudo liberar la asignación temporal de la aplicación al escritorio.",
        ));
    }
    if moved != 0 {
        return Err(crate::i18n::tr(manual::STOP));
    }
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_confirmed_empty_auxiliary_surfaces_are_ignored() {
        let rows = [(73, 5), (73, 8), (73, 11)];
        assert!(alone(73, 5, rows, |wid| matches!(wid, 8 | 11)));
        assert!(!alone(73, 5, rows, |wid| wid == 8));
        assert!(!alone(73, 5, [(73, 8)], |_| true));
    }
    #[test]
    fn conflicting_owners_never_authorize_process_assignment() {
        for rows in [[(73, 5), (81, 5)], [(81, 5), (73, 5)], [(73, 5), (73, 5)]] {
            assert!(!alone(73, 5, rows, |_| false));
        }
    }
    #[test]
    fn only_a_single_matching_compositor_identity_allows_process_assignment() {
        assert!(alone(73, 5, [(81, 6), (73, 5)], |_| false));
        for rows in [
            vec![],
            vec![(81, 5)],
            vec![(73, 6)],
            vec![(73, 5), (73, 6)],
            vec![(73, 6), (73, 5)],
        ] {
            assert!(!alone(73, 5, rows, |_| false));
        }
    }
}
