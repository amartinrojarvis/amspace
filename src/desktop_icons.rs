//! The system's Desktop & Dock setting; no Finder restart or overlay of our own.
use crate::accessibility::{Cf, Owned, boolean, number};
use objc2_foundation::{NSProcessInfo, NSString, ns_string};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesAppSynchronize(domain: Cf) -> u8;
    fn CFPreferencesAppValueIsForced(key: Cf, domain: Cf) -> u8;
    fn CFPreferencesCopyAppValue(key: Cf, domain: Cf) -> Cf;
    fn CFPreferencesSetAppValue(key: Cf, value: Cf, domain: Cf);
    static kCFBooleanTrue: Cf;
    static kCFBooleanFalse: Cf;
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Error {
    Unavailable,
    Managed,
}

#[derive(Clone, Copy)]
pub(crate) enum Item {
    Icons,
    Widgets,
}

pub(crate) fn supported() -> bool {
    NSProcessInfo::processInfo()
        .operatingSystemVersion()
        .majorVersion
        >= 14
}

fn cf(s: &NSString) -> Cf {
    (s as *const NSString).cast()
}

fn synchronize(domain: Cf) -> Result<(), Error> {
    (unsafe { CFPreferencesAppSynchronize(domain) } != 0)
        .then_some(())
        .ok_or(Error::Unavailable)
}

fn flag(key: Cf, domain: Cf) -> Result<bool, Error> {
    let Some(value) = Owned::new(unsafe { CFPreferencesCopyAppValue(key, domain) }) else {
        return Ok(false);
    };
    // WindowManager has stored both CFBooleans and numeric 0/1.
    boolean(value.0)
        .or_else(|| match number(value.0) {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        })
        .ok_or(Error::Unavailable)
}

fn current_stage_manager(domain: Cf) -> Result<bool, Error> {
    if !supported() {
        return Err(Error::Unavailable);
    }
    synchronize(domain)?;
    flag(cf(ns_string!("GloballyEnabled")), domain)
}

fn writable_key(domain: Cf, stage_manager: bool, item: Item) -> Result<Cf, Error> {
    // Both item types have independent standard desktop and Stage Manager settings.
    let key = cf(match (item, stage_manager) {
        (Item::Icons, false) => ns_string!("StandardHideDesktopIcons"),
        (Item::Icons, true) => ns_string!("HideDesktop"),
        (Item::Widgets, false) => ns_string!("StandardHideWidgets"),
        (Item::Widgets, true) => ns_string!("StageManagerHideWidgets"),
    });
    if unsafe { CFPreferencesAppValueIsForced(key, domain) } != 0 {
        return Err(Error::Managed);
    }
    Ok(key)
}

/// Read both independent switches from the same active mode on menu opening.
pub(crate) fn visibility() -> [(Item, Result<bool, Error>); 2] {
    let domain = cf(ns_string!("com.apple.WindowManager"));
    let stage_manager = current_stage_manager(domain);
    [Item::Icons, Item::Widgets].map(|item| {
        let hidden = stage_manager
            .and_then(|stage| writable_key(domain, stage, item))
            .and_then(|key| flag(key, domain));
        (item, hidden)
    })
}

/// A menu action carries its explicit intent, not a stale toggle.
pub(crate) fn change(item: Item, requested: Option<bool>) -> Result<bool, Error> {
    let domain = cf(ns_string!("com.apple.WindowManager"));
    let key = writable_key(domain, current_stage_manager(domain)?, item)?;
    let current = flag(key, domain)?;
    let hidden = requested.unwrap_or(!current);
    if current == hidden {
        return Ok(hidden);
    }
    unsafe {
        CFPreferencesSetAppValue(
            key,
            if hidden {
                kCFBooleanTrue
            } else {
                kCFBooleanFalse
            },
            domain,
        );
    }
    synchronize(domain)?;
    (flag(key, domain)? == hidden)
        .then_some(hidden)
        .ok_or(Error::Unavailable)
}
