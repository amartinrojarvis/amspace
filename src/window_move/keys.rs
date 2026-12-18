//! Mission Control bindings, read-only. Never enable a system shortcut
//! temporarily, or guess a number key that could reach the front application.
use super::*;

unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(src: ax::Cf, key: u16, down: bool) -> ax::Cf;
    fn CGEventSetIntegerValueField(event: ax::Cf, field: u32, value: i64);
    fn CGEventSetFlags(event: ax::Cf, flags: u64);
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventPost(tap: u32, event: ax::Cf);
    fn CGPreflightPostEventAccess() -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Key {
    hotkey: i32,
    code: u16,
    flags: u32,
}
const DIGITS: [u16; 9] = [18, 19, 20, 21, 23, 22, 26, 28, 25];

fn read(hotkey: i32) -> Option<Key> {
    type Read = unsafe extern "C" fn(i32, *mut u16, *mut u16, *mut u32) -> i32;
    type On = unsafe extern "C" fn(i32) -> bool;
    static API: OnceLock<Option<(Read, On)>> = OnceLock::new();
    let (read, on) = API
        .get_or_init(|| unsafe {
            let a = libc::dlsym(libc::RTLD_DEFAULT, c"CGSGetSymbolicHotKeyValue".as_ptr());
            let b = libc::dlsym(libc::RTLD_DEFAULT, c"CGSIsSymbolicHotKeyEnabled".as_ptr());
            if a.is_null() || b.is_null() {
                return None;
            }
            Some((
                std::mem::transmute::<*mut libc::c_void, Read>(a),
                std::mem::transmute::<*mut libc::c_void, On>(b),
            ))
        })
        .as_ref()?;
    let (mut ch, mut code, mut flags) = (0, 0, 0);
    (unsafe { on(hotkey) && read(hotkey, &mut ch, &mut code, &mut flags) == 0 }).then_some(Key {
        hotkey,
        code,
        flags,
    })
}

pub(super) fn arrow(right: bool) -> Option<Key> {
    let (hotkey, code) = if right { (81, 124) } else { (79, 123) };
    read(hotkey).filter(|k| k.code == code && k.flags == 0x840000)
}
fn matches_digit(index: usize, key: Key) -> bool {
    DIGITS.get(index) == Some(&key.code) && matches!(key.flags, 0x40000 | 0x100000)
}
pub(super) fn numbered(target: u64) -> Option<Key> {
    // System hotkey numbering is global across displays, unlike the UI.
    let index = spaces::mission_control_index(target)?;
    if index >= DIGITS.len() {
        return None;
    }
    read(118 + index as i32).filter(|&key| matches_digit(index, key))
}

impl Key {
    pub(super) fn post(self) -> bool {
        unsafe {
            if !CGPreflightPostEventAccess() || read(self.hotkey) != Some(self) {
                return false;
            }
            let make = |down| {
                ax::Owned::new(CGEventCreateKeyboardEvent(
                    std::ptr::null(),
                    self.code,
                    down,
                ))
            };
            let (Some(down), Some(up)) = (make(true), make(false)) else {
                return false;
            };
            // Restore the flags that preceded this pair. Do not leave a
            // synthetic Command or Control held after the desktop switch.
            CGEventSetFlags(down.0, u64::from(self.flags));
            CGEventSetFlags(up.0, CGEventSourceFlagsState(0));
            for e in [down, up] {
                CGEventSetIntegerValueField(e.0, 42, crate::shortcuts::MISSION_CONTROL_EVENT);
                CGEventPost(0, e.0);
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_known_numbered_system_binding_can_send_a_digit() {
        let key = Key {
            hotkey: 120,
            code: 20,
            flags: 0x100000,
        };
        assert!(matches_digit(2, key));
        assert!(matches_digit(
            2,
            Key {
                flags: 0x40000,
                ..key
            }
        ));
        assert!(!matches_digit(0, key));
        assert!(!matches_digit(9, key));
        for flags in [0, 0x140000, 0x80000] {
            assert!(!matches_digit(2, Key { flags, ..key }));
        }
    }
}
