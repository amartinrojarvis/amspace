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

#[derive(Debug)]
pub(crate) enum Error {
    Unavailable,
    Managed,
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

fn active_key(domain: Cf) -> Result<Cf, Error> {
    synchronize(domain)?;
    // Standard desktop and Stage Manager are independent System Settings switches.
    Ok(cf(if flag(cf(ns_string!("GloballyEnabled")), domain)? {
        ns_string!("HideDesktop")
    } else {
        ns_string!("StandardHideDesktopIcons")
    }))
}

/// Reads the active mode on demand; don't cache a System Settings switch.
pub(crate) fn hidden() -> Result<bool, Error> {
    let (key, domain) = writable_preference()?;
    flag(key, domain)
}

fn writable_preference() -> Result<(Cf, Cf), Error> {
    if !supported() {
        return Err(Error::Unavailable);
    }
    let domain = cf(ns_string!("com.apple.WindowManager"));
    let key = active_key(domain)?;
    if unsafe { CFPreferencesAppValueIsForced(key, domain) } != 0 {
        return Err(Error::Managed);
    }
    Ok((key, domain))
}

/// A menu action carries its explicit intent, not a stale toggle.
pub(crate) fn change(requested: Option<bool>) -> Result<bool, Error> {
    let (key, domain) = writable_preference()?;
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
