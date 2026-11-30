//! Carbon reserves the shortcut, so it is not also delivered to the focused app.
use objc2_foundation::ns_string;
use std::{ffi::c_void, ptr};
#[repr(C)]
struct HotKeyId {
    signature: u32,
    id: u32,
}
#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetEventTime(event: *mut c_void) -> f64;
    fn GetEventKind(event: *mut c_void) -> u32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        kind: u32,
        actual: *mut u32,
        size: u32,
        actual_size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn CopySymbolicHotKeys(out: *mut crate::accessibility::Cf) -> i32;
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
        count: u32,
        types: *const EventType,
        data: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
}
// Keep the original first four indices: existing preferences remain valid.
pub const KEYS: &[(&str, u32)] = &[
    ("T", 17),
    ("F", 3),
    ("Espacio", 49),
    ("Retorno", 36),
    ("A", 0),
    ("B", 11),
    ("C", 8),
    ("D", 2),
    ("E", 14),
    ("G", 5),
    ("H", 4),
    ("I", 34),
    ("J", 38),
    ("K", 40),
    ("L", 37),
    ("M", 46),
    ("N", 45),
    ("O", 31),
    ("P", 35),
    ("Q", 12),
    ("R", 15),
    ("S", 1),
    ("U", 32),
    ("V", 9),
    ("W", 13),
    ("X", 7),
    ("Y", 16),
    ("Z", 6),
    ("0", 29),
    ("1", 18),
    ("2", 19),
    ("3", 20),
    ("4", 21),
    ("5", 23),
    ("6", 22),
    ("7", 26),
    ("8", 28),
    ("9", 25),
    ("F1", 122),
    ("F2", 120),
    ("F3", 99),
    ("F4", 118),
    ("F5", 96),
    ("F6", 97),
    ("F7", 98),
    ("F8", 100),
    ("F9", 101),
    ("F10", 109),
    ("F11", 103),
    ("F12", 111),
    ("←", 123),
    ("→", 124),
    ("↓", 125),
    ("↑", 126),
];
pub const MODIFIERS: &[(&str, u32)] = &[
    ("⌃⌥", 4096 | 2048),
    ("⌘⌥", 256 | 2048),
    ("⌃⌥⇧", 4096 | 2048 | 512),
    ("⌘⇧", 256 | 512),
    ("⌃⌘", 4096 | 256),
    ("⌃⇧", 4096 | 512),
    ("⌥⇧", 2048 | 512),
    ("⌘⌥⇧", 256 | 2048 | 512),
    ("⌃⌘⇧", 4096 | 256 | 512),
    ("⌃⌘⌥", 4096 | 256 | 2048),
    ("⌃⌘⌥⇧", 4096 | 256 | 2048 | 512),
    ("⌘", 256),
];
pub fn key_index(value: isize) -> usize {
    value.clamp(0, KEYS.len() as isize - 1) as usize
}
pub fn modifier_index(value: isize) -> usize {
    value.clamp(0, MODIFIERS.len() as isize - 1) as usize
}
pub fn title(key: usize, mods: usize) -> String {
    format!("{}{}", MODIFIERS[mods].0, crate::i18n::tr(KEYS[key].0))
}
pub fn system_shortcuts() -> Option<std::collections::HashSet<(u32, u32)>> {
    use crate::accessibility::{Owned, array, get, number};
    let mut raw = ptr::null();
    if unsafe { CopySymbolicHotKeys(&mut raw) } != 0 {
        return None;
    }
    let list = Owned::new(raw)?;
    Some(
        array(list.0)
            .filter_map(|entry| {
                let enabled = get(entry, ns_string!("kHISymbolicHotKeyEnabled"));
                if enabled.is_null() {
                    return None;
                }
                let on: bool =
                    unsafe { objc2::msg_send![enabled as crate::native::Obj, boolValue] };
                if !on {
                    return None;
                }
                Some((
                    number(get(entry, ns_string!("kHISymbolicHotKeyCode")))? as u32,
                    number(get(entry, ns_string!("kHISymbolicHotKeyModifiers")))? as u32,
                ))
            })
            .collect(),
    )
}
fn probe(key: usize, mods: usize) -> bool {
    unsafe {
        let mut handle = ptr::null_mut();
        let status = RegisterEventHotKey(
            KEYS[key].1,
            MODIFIERS[mods].1,
            HotKeyId {
                signature: u32::from_be_bytes(*b"AMSp"),
                id: 1,
            },
            GetApplicationEventTarget(),
            1, // kEventHotKeyExclusive
            &mut handle,
        );
        if status == 0 {
            UnregisterEventHotKey(handle);
            true
        } else {
            false
        }
    }
}

pub(crate) fn shortcut_available(key: usize, mods: usize) -> bool {
    let physical = (KEYS[key].1, MODIFIERS[mods].1);
    !system_shortcuts().is_some_and(|system| system.contains(&physical)) && probe(key, mods)
}
/// Only returns candidates successfully reserved and immediately released on this Mac.
/// Local shortcuts inside other apps cannot be enumerated by macOS.
pub fn suggestions(excluded: &[(usize, usize)]) -> Option<Vec<(usize, usize)>> {
    let system = system_shortcuts()?;
    let mut result = Vec::new();
    for mods in [2, 7, 8, 9, 10, 0, 1, 4, 5, 6, 3] {
        for key in [2, 14, 13, 3, 0, 41, 42, 43, 44, 45, 46, 47, 48, 49] {
            if excluded.contains(&(key, mods)) || system.contains(&(KEYS[key].1, MODIFIERS[mods].1))
            {
                continue;
            }
            if probe(key, mods) {
                result.push((key, mods));
                if result.len() == 6 {
                    return Some(result);
                }
            }
        }
    }
    Some(result)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Float,
    Layouts,
    Desktop(u8),
    SendSpace(u8),
    MonitorLeft,
    MonitorRight,
    PreviousTab,
    NextTab,
    DetachTab,
    UndoOrganization,
    Scene(u8),
}
impl Action {
    pub fn id(self) -> u32 {
        match self {
            Self::Float => 1,
            Self::Layouts => 2,
            Self::Desktop(n) => 10 + u32::from(n),
            Self::SendSpace(n) => 30 + u32::from(n),
            Self::MonitorLeft => 50,
            Self::MonitorRight => 51,
            Self::PreviousTab => 60,
            Self::NextTab => 61,
            Self::DetachTab => 62,
            Self::UndoOrganization => 63,
            Self::Scene(slot) => 64 + u32::from(slot),
        }
    }
    pub fn from_id(id: u32) -> Option<Self> {
        match id {
            1 => Some(Self::Float),
            2 => Some(Self::Layouts),
            10..=18 => Some(Self::Desktop((id - 10) as u8)),
            30..=38 => Some(Self::SendSpace((id - 30) as u8)),
            50 => Some(Self::MonitorLeft),
            51 => Some(Self::MonitorRight),
            60 => Some(Self::PreviousTab),
            61 => Some(Self::NextTab),
            62 => Some(Self::DetachTab),
            63 => Some(Self::UndoOrganization),
            64..=127 => Some(Self::Scene((id - 64) as u8)),
            _ => None,
        }
    }
}
fn action(signature: u32, id: u32, handler: usize) -> Option<Action> {
    if signature != u32::from_be_bytes(*b"AMSt") || id as usize != handler {
        return None;
    }
    Action::from_id(id & 0x7f)
}
const PRESSED: u32 = 5;
const RELEASED: u32 = 6;
struct Registration {
    generation: u64,
    id: u32,
    held: std::cell::Cell<bool>,
}
impl Registration {
    fn first_press(&self, kind: u32) -> bool {
        match kind {
            PRESSED => !self.held.replace(true),
            RELEASED => {
                self.held.set(false);
                false
            }
            _ => false,
        }
    }
}
pub struct HotKey {
    key: *mut c_void,
    handler: *mut c_void,
    registration: Box<Registration>,
}
impl HotKey {
    pub fn new(
        key: usize,
        mods: usize,
        action: Action,
        system: Option<&std::collections::HashSet<(u32, u32)>>,
    ) -> Option<Self> {
        let physical = (KEYS.get(key)?.1, MODIFIERS.get(mods)?.1);
        if system.is_some_and(|system| system.contains(&physical)) {
            return None;
        }
        unsafe {
            let generation = crate::shortcuts::generation();
            let id = ((generation as u32) << 7) | action.id();
            let mut this = Self {
                key: ptr::null_mut(),
                handler: ptr::null_mut(),
                registration: Box::new(Registration {
                    generation,
                    id,
                    held: false.into(),
                }),
            };
            let target = GetApplicationEventTarget();
            let events = [PRESSED, RELEASED].map(|kind| EventType {
                class: u32::from_be_bytes(*b"keyb"),
                kind,
            });
            if InstallEventHandler(
                target,
                pressed,
                events.len() as u32,
                events.as_ptr(),
                std::ptr::from_mut(&mut *this.registration).cast(),
                &mut this.handler,
            ) != 0
            {
                return None;
            }
            if RegisterEventHotKey(
                physical.0,
                physical.1,
                HotKeyId {
                    signature: u32::from_be_bytes(*b"AMSt"),
                    id,
                },
                target,
                1, // kEventHotKeyExclusive
                &mut this.key,
            ) != 0
            {
                return None;
            }
            Some(this)
        }
    }
}
impl Drop for HotKey {
    fn drop(&mut self) {
        unsafe {
            if !self.key.is_null() {
                UnregisterEventHotKey(self.key);
            }
            if !self.handler.is_null() {
                RemoveEventHandler(self.handler);
            }
        }
    }
}
extern "C" fn pressed(_: *mut c_void, event: *mut c_void, data: *mut c_void) -> i32 {
    let mut id = HotKeyId {
        signature: 0,
        id: 0,
    };
    let status = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            ptr::null_mut(),
            std::mem::size_of::<HotKeyId>() as u32,
            ptr::null_mut(),
            (&mut id as *mut HotKeyId).cast(),
        )
    };
    if status != 0 {
        return -9874;
    }
    let Some(registration) = (unsafe { data.cast::<Registration>().as_ref() }) else {
        return -9874;
    };
    if let Some(action) = action(id.signature, id.id, registration.id as usize) {
        if registration.first_press(unsafe { GetEventKind(event) }) {
            crate::ui::queue_shortcut(
                action,
                registration.generation,
                crate::ui::ShortcutOrigin::Carbon,
                Some(unsafe { GetEventTime(event) }),
            );
        }
    } else {
        return -9874;
    }
    0
}
impl HotKey {
    pub(crate) fn post_local_press(&self) -> Result<(), String> {
        for kind in [PRESSED, RELEASED] {
            let status = self.send_local(kind)?;
            if status != 0 {
                return Err(format!("Entrega Carbon kind={kind}: estado={status}"));
            }
        }
        Ok(())
    }

    fn send_local(&self, kind: u32) -> Result<i32, String> {
        let id = HotKeyId {
            signature: u32::from_be_bytes(*b"AMSt"),
            id: self.registration.id,
        };
        unsafe {
            let mut event = ptr::null_mut();
            let status = CreateEvent(
                ptr::null(),
                u32::from_be_bytes(*b"keyb"),
                kind,
                GetCurrentEventTime(),
                0,
                &mut event,
            );
            if status != 0 || event.is_null() {
                return Err(format!("CreateEvent: {status}"));
            }
            let param = SetEventParameter(
                event,
                u32::from_be_bytes(*b"----"),
                u32::from_be_bytes(*b"hkid"),
                size_of::<HotKeyId>() as u32,
                ptr::from_ref(&id).cast(),
            );
            let status = if param == 0 {
                SendEventToEventTarget(event, GetApplicationEventTarget())
            } else {
                param
            };
            ReleaseEvent(event);
            Ok(status)
        }
    }
}

unsafe extern "C" {
    fn CreateEvent(
        allocator: *const c_void,
        class: u32,
        kind: u32,
        when: f64,
        flags: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn GetCurrentEventTime() -> f64;
    fn SetEventParameter(
        event: *mut c_void,
        name: u32,
        kind: u32,
        size: u32,
        data: *const c_void,
    ) -> i32;
    fn SendEventToEventTarget(event: *mut c_void, target: *mut c_void) -> i32;
    fn ReleaseEvent(event: *mut c_void);
}
/// Deliver Carbon events only to this diagnostic process. No keyboard events
/// are posted to macOS and no App is installed to execute the queued command.
pub(crate) fn check_local_delivery(accepted: impl Fn() -> u64) -> Result<(), String> {
    let action = Action::SendSpace(0);
    let system = system_shortcuts();
    let key = (0..KEYS.len())
        .rev()
        .find_map(|n| HotKey::new(n, 10, action, system.as_ref()))
        .ok_or("No hay una reserva temporal disponible para comprobar Carbon.")?;
    let initial = accepted();
    for (kind, count) in [
        (PRESSED, 1),
        (PRESSED, 1),
        (RELEASED, 1),
        (PRESSED, 2),
        (RELEASED, 2),
    ] {
        let status = key.send_local(kind)?;
        if status != 0 || accepted() != initial + count {
            return Err(format!(
                "Entrega Carbon kind={kind}: estado={status}, órdenes aceptadas={}, esperadas={count}",
                accepted() - initial
            ));
        }
    }
    println!(
        "PASS: reserva Carbon real; dos pulsaciones entregadas antes de soltar, sin duplicar por repetición ni por liberación. Eventos locales, no teclado físico."
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expanded_catalog_preserves_old_preferences_and_has_no_duplicates() {
        assert_eq!(
            &KEYS[..4],
            &[("T", 17), ("F", 3), ("Espacio", 49), ("Retorno", 36)]
        );
        assert_eq!(MODIFIERS[0].1, 4096 | 2048);
        assert_eq!(MODIFIERS[3].1, 256 | 512);
        assert_eq!(
            KEYS.iter()
                .map(|v| v.1)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            KEYS.len()
        );
        assert_eq!(
            MODIFIERS
                .iter()
                .map(|v| v.1)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            MODIFIERS.len()
        );
        assert!(KEYS.len() > 50 && MODIFIERS.len() > 10);
        assert_eq!(key_index(500), KEYS.len() - 1);
        assert_eq!(modifier_index(-1), 0);
    }
    #[test]
    fn suggested_shortcut_is_exclusive_and_probe_releases_its_reservation() {
        objc2::rc::autoreleasepool(|_| {
            let Some(candidates) = suggestions(&[(2, 2)]) else {
                return;
            };
            assert!(!candidates.contains(&(2, 2)));
            let Some(&(key, mods)) = candidates.first() else {
                return;
            };
            let held = HotKey::new(key, mods, Action::Layouts, system_shortcuts().as_ref())
                .expect("suggested shortcut must register");
            assert!(!probe(key, mods));
            drop(held);
            assert!(probe(key, mods));
            assert!(probe(key, mods));
        });
    }

    #[test]
    fn a_held_chord_executes_on_press_only_and_old_registrations_do_not_match() {
        let reg = Registration {
            generation: 2,
            id: 257,
            held: false.into(),
        };
        assert_eq!(
            [PRESSED, PRESSED, RELEASED, PRESSED].map(|kind| reg.first_press(kind)),
            [true, false, false, true]
        );
        let sig = u32::from_be_bytes(*b"AMSt");
        assert_eq!(action(sig, 129, reg.id as usize), None);
        assert_eq!(action(sig, 257, reg.id as usize), Some(Action::Float));
    }
    #[test]
    fn shortcuts_dispatch_only_to_the_matching_handler() {
        let signature = u32::from_be_bytes(*b"AMSt");
        assert_eq!(action(signature, 1, 1), Some(Action::Float));
        assert_eq!(action(signature, 2, 2), Some(Action::Layouts));
        assert_eq!(action(signature, 1, 2), None);
        assert_eq!(action(signature, 2, 1), None);
        assert_eq!(action(0, 2, 2), None);
        assert_eq!(action(signature, 3, 3), None);
        assert_eq!(action(signature, 60, 60), Some(Action::PreviousTab));
        assert_eq!(action(signature, 61, 61), Some(Action::NextTab));
        assert_eq!(action(signature, 62, 62), Some(Action::DetachTab));
        assert_eq!(action(signature, 60, 61), None);
        assert_eq!(action(signature, 192, 192), Some(Action::Scene(0)));
        assert_eq!(action(signature, 255, 255), Some(Action::Scene(63)));
        assert_eq!(action(signature, 192, 320), None);
    }
}
