//! Stable Carbon slots resolve to scene UUIDs; library order is irrelevant.
use super::{Binding, configured};
use crate::{
    native::Obj,
    tile_hotkey::{Action, KEYS, MODIFIERS},
};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSString, ns_string};

const LIMIT: u8 = 64;

fn saved(defaults: Obj) -> Obj {
    unsafe { msg_send![defaults, dictionaryForKey:ns_string!("tile.scenes.shortcuts")] }
}

pub(super) struct Assignment {
    uuid: String,
    pub binding: Binding,
}

fn entry(dict: Obj, slot: u8) -> Option<Assignment> {
    if slot >= LIMIT || dict.is_null() {
        return None;
    }
    unsafe {
        let record: Obj = msg_send![dict, objectForKey:&*NSString::from_str(&slot.to_string())];
        if record.is_null() {
            return None;
        }
        let valid: bool = msg_send![record, isKindOfClass:class!(NSDictionary)];
        if !valid {
            return None;
        }
        let uuid: Obj = msg_send![record, objectForKey:ns_string!("id")];
        if uuid.is_null() {
            return None;
        }
        let valid: bool = msg_send![uuid, isKindOfClass:class!(NSString)];
        if !valid {
            return None;
        }
        let number = |name: &NSString| {
            let value: Obj = msg_send![record, objectForKey:name];
            if value.is_null() {
                return None;
            }
            let valid: bool = msg_send![value, isKindOfClass:class!(NSNumber)];
            if !valid {
                return None;
            }
            Some(msg_send![value, unsignedIntegerValue])
        };
        let key = number(ns_string!("key"))?;
        let mods = number(ns_string!("mods"))?;
        if key >= KEYS.len() || mods >= MODIFIERS.len() {
            return None;
        }
        Some(Assignment {
            uuid: (&*uuid.cast::<NSString>()).to_string(),
            binding: Binding {
                key,
                mods,
                action: Action::Scene(slot),
            },
        })
    }
}

pub(super) fn assignments(defaults: Obj) -> impl Iterator<Item = Assignment> {
    let dict = saved(defaults);
    (0..if dict.is_null() { 0 } else { LIMIT }).filter_map(move |slot| entry(dict, slot))
}

pub(crate) fn id(defaults: Obj, slot: u8) -> Option<String> {
    Some(entry(saved(defaults), slot)?.uuid)
}

pub(crate) fn binding(defaults: Obj, uuid: &str) -> Option<Binding> {
    assignments(defaults)
        .find(|shortcut| shortcut.uuid == uuid)
        .map(|shortcut| shortcut.binding)
}

fn store(defaults: Obj, uuid: &str, slot: u8, chord: Option<(usize, usize)>) {
    unsafe {
        let dict = saved(defaults);
        let dict: Retained<AnyObject> = if dict.is_null() {
            msg_send![class!(NSMutableDictionary), new]
        } else {
            msg_send![dict, mutableCopy]
        };
        let index = NSString::from_str(&slot.to_string());
        if let Some((key, mods)) = chord {
            let record: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
            let _: () =
                msg_send![&record, setObject:&*NSString::from_str(uuid), forKey:ns_string!("id")];
            let key: Obj = msg_send![class!(NSNumber), numberWithUnsignedInteger:key];
            let mods: Obj = msg_send![class!(NSNumber), numberWithUnsignedInteger:mods];
            let _: () = msg_send![&record, setObject:key, forKey:ns_string!("key")];
            let _: () = msg_send![&record, setObject:mods, forKey:ns_string!("mods")];
            let _: () = msg_send![&dict, setObject:&*record, forKey:&*index];
        } else {
            let _: () = msg_send![&dict, removeObjectForKey:&*index];
        }
        let count: usize = msg_send![&dict, count];
        if count == 0 {
            let _: () = msg_send![defaults, removeObjectForKey:ns_string!("tile.scenes.shortcuts")];
        } else {
            let _: () =
                msg_send![defaults, setObject:&*dict, forKey:ns_string!("tile.scenes.shortcuts")];
        }
    }
}

pub(crate) enum EditError {
    Missing,
    Unavailable,
    Conflict,
}

pub(crate) fn set(defaults: Obj, uuid: &str, key: usize, mods: usize) -> Result<Action, EditError> {
    if crate::scene_library::entry(defaults, uuid).is_none() {
        return Err(EditError::Missing);
    }
    if key >= KEYS.len() || mods >= MODIFIERS.len() {
        return Err(EditError::Unavailable);
    }
    let current = binding(defaults, uuid);
    if let Some(old) = current.filter(|old| (old.key, old.mods) == (key, mods)) {
        return Ok(old.action);
    }
    let dict = saved(defaults);
    let slot = match current.map(|b| b.action) {
        Some(Action::Scene(slot)) => slot,
        _ => (0..LIMIT)
            .find(|&slot| entry(dict, slot).is_none())
            .ok_or(EditError::Unavailable)?,
    };
    let action = Action::Scene(slot);
    if configured(defaults, true, true)
        .iter()
        .any(|b| b.action != action && (b.key, b.mods) == (key, mods))
    {
        return Err(EditError::Conflict);
    }
    if !crate::tile_hotkey::shortcut_available(key, mods) {
        return Err(EditError::Unavailable);
    }
    store(defaults, uuid, slot, Some((key, mods)));
    Ok(action)
}

pub(crate) fn remove(defaults: Obj, uuid: &str) -> bool {
    if let Some(Binding {
        action: Action::Scene(slot),
        ..
    }) = binding(defaults, uuid)
    {
        store(defaults, uuid, slot, None);
        true
    } else {
        false
    }
}

pub(crate) fn restore(defaults: Obj, uuid: &str, previous: Option<Binding>, action: Action) {
    if let Action::Scene(slot) = action {
        store(defaults, uuid, slot, previous.map(|b| (b.key, b.mods)));
    }
}
