//! Scene preferences use ordinal slots, not process-local window IDs.
use crate::{
    i18n::tr,
    native::{Obj, rect},
    tile_manager::scenes::{SceneDisplay, SceneGeometry, planned_groups},
    tiling::Desktop,
};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSRect, NSString, ns_string};

const LIMIT: usize = 64;
fn key() -> &'static NSString {
    ns_string!("tile.scenes.v1")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Profile {
    Laptop,
    Station,
}
impl Profile {
    pub(crate) fn for_count(screens: usize) -> Option<Self> {
        match screens {
            0 => None,
            1 => Some(Self::Laptop),
            _ => Some(Self::Station),
        }
    }
    pub(crate) fn current() -> Option<Self> {
        // CoreGraphics is safe from a metadata-only reader without launching
        // NSApplication (e.g. validating a shortcut in a separate process).
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGGetActiveDisplayList(max: u32, list: *mut u32, count: *mut u32) -> i32;
        }
        let mut count = 0;
        if unsafe { CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count) } != 0 {
            return None;
        }
        Self::for_count(count as usize)
    }
    pub(crate) fn label(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::Laptop => "Portátil",
            Self::Station => "Estación",
        })
    }
    fn key(self) -> &'static NSString {
        match self {
            Self::Laptop => ns_string!("main.laptop"),
            Self::Station => ns_string!("main.station"),
        }
    }
    fn other(self) -> Self {
        match self {
            Self::Laptop => Self::Station,
            Self::Station => Self::Laptop,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub id: String,
    pub name: String,
    pub displays: Vec<SceneDisplay>,
    pub profile: Option<Profile>,
}

fn valid_text(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
}

pub(crate) fn ordinal_desktop(display: &SceneDisplay) -> Option<Desktop> {
    let mut desktop = Desktop::configured(Default::default(), None);
    let tiled = display
        .geometry
        .as_ref()
        .map_or(display.bundles.len(), |g| g.tiled);
    desktop.order = (1..=tiled as u32).collect();
    if tiled == 0 {
        return display.distribution.is_empty().then_some(desktop);
    }
    desktop
        .restore_distribution(&display.distribution)
        .then_some(desktop)
}

fn valid_geometry(g: &SceneGeometry, slots: usize) -> bool {
    let valid_rect = |r: NSRect| {
        [r.origin.x, r.origin.y, r.size.width, r.size.height]
            .into_iter()
            .all(|n| n.is_finite() && n.abs() <= 1_000_000.)
            && r.size.width > 0.
            && r.size.height > 0.
    };
    if g.tiled > slots
        || g.frames.len() != slots
        || g.titles.len() != slots
        || !valid_rect(g.area)
        || !g.frames.iter().copied().all(valid_rect)
        || g.titles
            .iter()
            .any(|t| t.len() > 1024 || t.chars().any(char::is_control))
    {
        return false;
    }
    let mut seen = [false; 128];
    g.groups.iter().all(|group| {
        (2..=slots).contains(&group.len())
            && group.iter().filter(|&&i| i < g.tiled).count() == 1
            && group
                .iter()
                .all(|&i| i < slots && !std::mem::replace(&mut seen[i], true))
    })
}

fn valid(displays: &[SceneDisplay]) -> bool {
    (1..=32).contains(&displays.len())
        && displays.iter().enumerate().all(|(i, d)| {
            if !valid_text(&d.uuid, 64)
                || !valid_text(&d.name, 512)
                || displays[..i].iter().any(|other| other.uuid == d.uuid)
                || d.distribution.len() > 65536
                || d.bundles.len() > 128
                || (d.bundles.is_empty() && d.geometry.is_none())
                || !d.bundles.iter().all(|id| valid_text(id, 512))
            {
                return false;
            }
            d.geometry
                .as_ref()
                .is_none_or(|g| valid_geometry(g, d.bundles.len()))
                && ordinal_desktop(d).is_some()
        })
}

fn string(obj: Obj) -> Option<String> {
    (!obj.is_null() && unsafe { msg_send![obj, isKindOfClass:class!(NSString)] })
        .then(|| unsafe { (&*obj.cast::<NSString>()).to_string() })
}

fn array<T>(obj: Obj, limit: usize, parse: impl Fn(Obj) -> Option<T>) -> Option<Vec<T>> {
    if obj.is_null() || !unsafe { msg_send![obj, isKindOfClass:class!(NSArray)] } {
        return None;
    }
    let count: usize = unsafe { msg_send![obj, count] };
    if count > limit {
        return None;
    }
    (0..count)
        .map(|i| parse(unsafe { msg_send![obj, objectAtIndex:i] }))
        .collect()
}

fn is_dict(obj: Obj) -> bool {
    !obj.is_null() && unsafe { msg_send![obj, isKindOfClass:class!(NSDictionary)] }
}

fn property(dict: Obj, key: &NSString) -> Obj {
    unsafe { msg_send![dict, objectForKey:key] }
}

fn number(obj: Obj) -> Option<f64> {
    (!obj.is_null() && unsafe { msg_send![obj, isKindOfClass:class!(NSNumber)] })
        .then(|| unsafe { msg_send![obj, doubleValue] })
}

fn slot(obj: Obj) -> Option<usize> {
    let n = number(obj)?;
    ((0. ..=128.).contains(&n) && n.fract() == 0.).then_some(n as usize)
}

fn frame(obj: Obj) -> Option<NSRect> {
    let [x, y, width, height] = array(obj, 4, number)?.try_into().ok()?;
    Some(rect(x, y, width, height))
}

fn parse_geometry(obj: Obj) -> Option<SceneGeometry> {
    if !is_dict(obj) {
        return None;
    }
    Some(SceneGeometry {
        area: frame(property(obj, ns_string!("area")))?,
        frames: array(property(obj, ns_string!("frames")), 128, frame)?,
        titles: array(property(obj, ns_string!("titles")), 128, string)?,
        tiled: slot(property(obj, ns_string!("tiled")))?,
        groups: array(property(obj, ns_string!("groups")), 64, |group| {
            array(group, 128, slot)
        })?,
    })
}

unsafe fn encode_frame(frame: NSRect) -> Retained<AnyObject> {
    unsafe {
        let values: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
        for n in [
            frame.origin.x,
            frame.origin.y,
            frame.size.width,
            frame.size.height,
        ] {
            let value: Obj = msg_send![class!(NSNumber), numberWithDouble:n];
            let _: () = msg_send![&values, addObject:value];
        }
        values
    }
}

unsafe fn encode_geometry(g: &SceneGeometry) -> Retained<AnyObject> {
    unsafe {
        let dict: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
        let frames: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
        let titles: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
        let groups: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
        for (&frame, title) in g.frames.iter().zip(&g.titles) {
            let _: () = msg_send![&frames, addObject:&*encode_frame(frame)];
            let _: () = msg_send![&titles, addObject:&*NSString::from_str(title)];
        }
        for slots in &g.groups {
            let group: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
            for &slot in slots {
                let value: Obj = msg_send![class!(NSNumber), numberWithUnsignedInteger:slot];
                let _: () = msg_send![&group, addObject:value];
            }
            let _: () = msg_send![&groups, addObject:&*group];
        }
        let tiled: Obj = msg_send![class!(NSNumber), numberWithUnsignedInteger:g.tiled];
        let _: () = msg_send![&dict, setObject:tiled, forKey:ns_string!("tiled")];
        for (key, value) in [
            (ns_string!("area"), encode_frame(g.area)),
            (ns_string!("frames"), frames),
            (ns_string!("titles"), titles),
            (ns_string!("groups"), groups),
        ] {
            let _: () = msg_send![&dict, setObject:&*value, forKey:key];
        }
        dict
    }
}

fn parse_display(obj: Obj) -> Option<SceneDisplay> {
    if !is_dict(obj) {
        return None;
    }
    let geometry = property(obj, ns_string!("geometry"));
    Some(SceneDisplay {
        uuid: string(property(obj, ns_string!("uuid")))?,
        name: string(property(obj, ns_string!("name")))?,
        desktop_uuid: string(property(obj, ns_string!("desktopUUID")))
            .filter(|uuid| uuid.len() <= 64),
        distribution: string(property(obj, ns_string!("layout")))?,
        bundles: array(property(obj, ns_string!("apps")), 128, string)?,
        geometry: if geometry.is_null() {
            None
        } else {
            Some(parse_geometry(geometry)?)
        },
    })
}

// In-memory repair for scenes recorded before auxiliary system applications
// were excluded. Never rewrite preferences or make a previously occupied
// display into an empty scene that could minimize unrelated windows.
fn remove_system_slots(display: &mut SceneDisplay) -> Option<()> {
    if !display
        .bundles
        .iter()
        .any(|id| crate::accessibility::transient_system_bundle(id))
    {
        return Some(());
    }
    let mut slots: Vec<_> = display
        .bundles
        .iter()
        .enumerate()
        .map(|(i, id)| (!crate::accessibility::transient_system_bundle(id)).then_some(i as u32 + 1))
        .collect();
    let tiled = display.geometry.as_ref().map_or(slots.len(), |g| g.tiled);
    let groups = display
        .geometry
        .as_ref()
        .map_or_else(Vec::new, |g| planned_groups(g, &mut slots));
    let mut order: Vec<_> = slots[..tiled].iter().flatten().copied().collect();
    let retained_tiled = order.len();
    if slots[..tiled]
        .iter()
        .enumerate()
        .any(|(i, id)| *id != Some(i as u32 + 1))
    {
        let mut desktop = ordinal_desktop(display)?;
        if !desktop.restore_scene_distribution(&display.distribution, &slots[..tiled]) {
            return None;
        }
        display.distribution = if order.is_empty() {
            String::new()
        } else {
            desktop.save_scene_distribution(
                display
                    .geometry
                    .as_ref()
                    .map_or(rect(0., 0., 1920., 1080.), |g| g.area),
            )?
        };
    }
    for &id in slots[tiled..].iter().flatten() {
        if !order.contains(&id) {
            order.push(id);
        }
    }
    if let Some(g) = &mut display.geometry {
        let mut ordinals = [0; 129];
        for (new, &old) in order.iter().enumerate() {
            ordinals[old as usize] = new;
        }
        g.groups = groups
            .into_iter()
            .map(|group| {
                group
                    .members
                    .iter()
                    .map(|&id| ordinals[id as usize])
                    .collect()
            })
            .collect();
        g.frames = order.iter().map(|&id| g.frames[id as usize - 1]).collect();
        g.titles = order
            .iter()
            .map(|&id| std::mem::take(&mut g.titles[id as usize - 1]))
            .collect();
        g.tiled = retained_tiled;
    }
    display.bundles = order
        .into_iter()
        .map(|id| std::mem::take(&mut display.bundles[id as usize - 1]))
        .collect();
    Some(())
}

fn parse_entry(dict: Obj, key: Obj, id: String, current: Option<Profile>) -> Option<Entry> {
    let obj: Obj = unsafe { msg_send![dict, objectForKey:key] };
    if !valid_text(&id, 80) || !is_dict(obj) {
        return None;
    }
    let name = string(property(obj, ns_string!("name")))?;
    // Prefer the matching variant. Keep historical captures as fallback until
    // explicitly replaced on that configuration. Never mix slots from two profiles.
    let variant = |p: Profile| {
        let data = property(obj, p.key());
        (!data.is_null()).then_some((data, Some(p)))
    };
    let (data, profile) = current
        .and_then(variant)
        .or_else(|| {
            let legacy = property(obj, ns_string!("displays"));
            (!legacy.is_null()).then_some((legacy, None))
        })
        .or_else(|| current.and_then(|p| variant(p.other())))?;
    let mut displays = array(data, if profile.is_some() { 1 } else { 32 }, parse_display)?;
    if !valid_text(&name, 240) || !valid(&displays) {
        return None;
    }
    displays.retain(|d| {
        d.bundles.is_empty()
            || !d
                .bundles
                .iter()
                .all(|id| crate::accessibility::transient_system_bundle(id))
    });
    for display in &mut displays {
        remove_system_slots(display)?;
    }
    (!displays.is_empty()).then_some(Entry {
        id,
        name,
        displays,
        profile,
    })
}

pub(crate) fn entry(defaults: Obj, id: &str) -> Option<Entry> {
    let dict: Obj = unsafe { msg_send![defaults, dictionaryForKey:key()] };
    if dict.is_null() {
        return None;
    }
    let key = NSString::from_str(id);
    parse_entry(
        dict,
        Retained::as_ptr(&key) as Obj,
        id.to_owned(),
        Profile::current(),
    )
}

pub(crate) fn entries(defaults: Obj) -> Vec<Entry> {
    unsafe {
        let dict: Obj = msg_send![defaults, dictionaryForKey:key()];
        if dict.is_null() {
            return Vec::new();
        }
        let keys: Obj = msg_send![dict, allKeys];
        let count: usize = msg_send![keys, count];
        let profile = Profile::current();
        let mut entries: Vec<_> = (0..count.min(LIMIT))
            .filter_map(|i| {
                let key: Obj = msg_send![keys, objectAtIndex:i];
                parse_entry(dict, key, string(key)?, profile)
            })
            .collect();
        entries.sort_by_cached_key(|item| item.name.to_lowercase());
        entries
    }
}

fn mutable_library(defaults: Obj) -> Retained<AnyObject> {
    unsafe {
        let saved: Obj = msg_send![defaults, dictionaryForKey:key()];
        if saved.is_null() {
            msg_send![class!(NSMutableDictionary), new]
        } else {
            msg_send![saved, mutableCopy]
        }
    }
}

pub(crate) fn save(
    defaults: Obj,
    name: &str,
    displays: &[SceneDisplay],
) -> Result<String, &'static str> {
    let profile = Profile::current().ok_or(tr("No se puede guardar esta escena."))?;
    save_profile(defaults, name, displays, profile)
}
pub(crate) fn save_profile(
    defaults: Obj,
    name: &str,
    displays: &[SceneDisplay],
    profile: Profile,
) -> Result<String, &'static str> {
    if displays.len() != 1 || Profile::current() != Some(profile) {
        return Err(tr("No se puede guardar esta escena."));
    }
    store(defaults, name, displays, Some(profile), None)
}

/// Produces the pre-profile record for the explicit compatibility diagnostic.
pub(crate) fn save_legacy_fixture(
    defaults: Obj,
    name: &str,
    displays: &[SceneDisplay],
) -> Result<String, &'static str> {
    store(defaults, name, displays, None, None)
}

pub(crate) fn save_variant(
    defaults: Obj,
    id: &str,
    name: &str,
    displays: &[SceneDisplay],
    profile: Profile,
) -> Result<(), &'static str> {
    if displays.len() != 1 || Profile::current() != Some(profile) {
        return Err(tr("No se puede guardar esta escena."));
    }
    store(defaults, name, displays, Some(profile), Some(id)).map(drop)
}

fn store(
    defaults: Obj,
    name: &str,
    displays: &[SceneDisplay],
    profile: Option<Profile>,
    existing: Option<&str>,
) -> Result<String, &'static str> {
    let name = name.trim();
    if !valid_text(name, 240) || name.chars().count() > 60 {
        return Err(tr("Escribe un nombre de entre 1 y 60 caracteres."));
    }
    if !valid(displays) {
        return Err(tr("No se puede guardar esta escena."));
    }
    unsafe {
        let library = mutable_library(defaults);
        let count: usize = msg_send![&library, count];
        if existing.is_none() && count >= LIMIT {
            return Err(tr("La biblioteca admite hasta 64 escenas."));
        }
        if existing.is_none() {
            let normalized = name.to_lowercase();
            let values: Obj = msg_send![&library, allValues];
            if (0..count).any(|i| {
                let value: Obj = msg_send![values,objectAtIndex:i];
                is_dict(value)
                    && string(property(value, ns_string!("name")))
                        .is_some_and(|old| old.to_lowercase() == normalized)
            }) {
                return Err(tr("Ya existe una escena con ese nombre."));
            }
        }
        let screens: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
        for d in displays {
            let record: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
            for (key, value) in [
                (ns_string!("uuid"), &d.uuid),
                (ns_string!("name"), &d.name),
                (ns_string!("layout"), &d.distribution),
            ] {
                let _: () = msg_send![&record, setObject:&*NSString::from_str(value), forKey:key];
            }
            if let Some(uuid) = &d.desktop_uuid {
                let _: () = msg_send![&record, setObject:&*NSString::from_str(uuid), forKey:ns_string!("desktopUUID")];
            }
            let apps: Retained<AnyObject> = msg_send![class!(NSMutableArray), new];
            for bundle in &d.bundles {
                let _: () = msg_send![&apps, addObject:&*NSString::from_str(bundle)];
            }
            let _: () = msg_send![&record, setObject:&*apps, forKey:ns_string!("apps")];
            if let Some(g) = &d.geometry {
                let _: () = msg_send![&record, setObject:&*encode_geometry(g), forKey:ns_string!("geometry")];
            }
            let _: () = msg_send![&screens, addObject:&*record];
        }
        let (entry, id) = if let Some(id) = existing {
            let id = NSString::from_str(id);
            let old = property(Retained::as_ptr(&library) as Obj, &id);
            if !is_dict(old) || string(property(old, ns_string!("name"))).as_deref() != Some(name) {
                return Err(tr("No se puede guardar esta escena."));
            }
            (msg_send![old, mutableCopy], id)
        } else {
            let uuid: Obj = msg_send![class!(NSUUID), UUID];
            let id: Retained<NSString> = msg_send![uuid, UUIDString];
            let entry: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
            (entry, id)
        };
        let field = profile.map_or(ns_string!("displays"), Profile::key);
        let _: () = msg_send![&entry, setObject:&*screens, forKey:field];
        let _: () =
            msg_send![&entry, setObject:&*NSString::from_str(name), forKey:ns_string!("name")];
        let result = id.to_string();
        let _: () = msg_send![&library, setObject:&*entry, forKey:&*id];
        let _: () = msg_send![defaults, setObject:&*library, forKey:key()];
        Ok(result)
    }
}

pub(crate) fn remove(defaults: Obj, id: &str) {
    unsafe {
        let library = mutable_library(defaults);
        let _: () = msg_send![&library, removeObjectForKey:&*NSString::from_str(id)];
        let _: () = msg_send![defaults, setObject:&*library, forKey:key()];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{native::rect, tiling::Layout};
    use objc2::rc::{Allocated, autoreleasepool};

    #[test]
    fn saved_scene_round_trips_without_runtime_window_ids_and_rejects_duplicate_names() {
        autoreleasepool(|_| unsafe {
            let suite = NSString::from_str(&format!("amspace.scene-test.{}", std::process::id()));
            let alloc: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
            let defaults: Retained<AnyObject> = msg_send![alloc, initWithSuiteName:&*suite];
            let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
            let prefs = Retained::as_ptr(&defaults) as Obj;
            let area = rect(0., 0., 1200., 900.);
            let mut desktop = Desktop::configured(Layout::Spiral, None);
            desktop.reconcile(&[3041, 7923], area, 10.);
            let displays = [SceneDisplay {
                name: "Principal".into(),
                uuid: "fixture-screen".into(),
                desktop_uuid: None,
                distribution: desktop.save_distribution(area).unwrap(),
                bundles: vec!["app.notes".into(), "app.notes".into()],
                geometry: None,
            }];
            let id = save(prefs, "  Trabajo  ", &displays).unwrap();
            assert!(save(prefs, "trabajo", &displays).is_err());
            let entry = entries(prefs).pop().unwrap();
            assert_eq!(
                (entry.id.as_str(), entry.name.as_str()),
                (id.as_str(), "Trabajo")
            );
            let display = &entry.displays[0];
            assert_eq!(display.uuid, displays[0].uuid);
            assert_eq!(display.bundles, displays[0].bundles);
            assert!(display.geometry.is_none());
            assert!(display.desktop_uuid.is_none());
            let current = Profile::current().unwrap();
            let mut alternative = displays[0].clone();
            alternative.bundles = vec!["app.other".into(); 2];
            // Simulate disconnect/reconnect without changing the tester's physical setup.
            assert_eq!(
                store(
                    prefs,
                    "Trabajo",
                    std::slice::from_ref(&alternative),
                    Some(current.other()),
                    Some(&id)
                )
                .unwrap(),
                id
            );
            assert_eq!(
                super::entry(prefs, &id).unwrap().displays[0].bundles,
                displays[0].bundles
            );
            let key_id = NSString::from_str(&id);
            let dict: Obj = msg_send![prefs,dictionaryForKey:key()];
            let other = parse_entry(
                dict,
                Retained::as_ptr(&key_id) as Obj,
                id.clone(),
                Some(current.other()),
            )
            .unwrap();
            assert_eq!(other.profile, Some(current.other()));
            assert_eq!(other.displays[0].bundles, alternative.bundles);
            assert!(save_variant(prefs, &id, "Trabajo", &displays, current.other()).is_err());
            let mut mixed = displays[0].clone();
            mixed.bundles.resize(4, "app.notes".into());
            let geometry = SceneGeometry {
                area,
                frames: vec![rect(111., 120., 350., 443.); 4],
                titles: ["Uno", "Dos", "Otra pestaña", "Flotante"]
                    .map(str::to_owned)
                    .to_vec(),
                tiled: 2,
                groups: vec![vec![2, 0]],
            };
            mixed.geometry = Some(geometry.clone());
            mixed.desktop_uuid = Some("6D281A76-C0D5-3F92-3EC6-C3A7C31545E0".into());
            let mixed_id = save(prefs, "Mixta", std::slice::from_ref(&mixed)).unwrap();
            let decoded = super::entry(prefs, &mixed_id).unwrap();
            assert_eq!(decoded.displays[0].geometry, Some(geometry));
            assert_eq!(decoded.displays[0].desktop_uuid, mixed.desktop_uuid);
            mixed.geometry.as_mut().unwrap().groups.push(vec![2, 1]);
            assert!(save(prefs, "Inválida", &[mixed]).is_err());
            remove(prefs, &mixed_id);
            let mut restarted = Desktop::configured(Layout::Spiral, None);
            restarted.reconcile(&[15, 14], area, 10.);
            assert!(restarted.restore_distribution(&display.distribution));
            assert_eq!(restarted.order, [15, 14]);
            remove(prefs, &id);
            assert!(entries(prefs).is_empty());
            let _: () = msg_send![&defaults, removePersistentDomainForName:&*suite];
        });
    }

    #[test]
    fn removing_saved_system_panels_promotes_the_real_tab_and_keeps_its_frame() {
        let panel = "com.apple.accessibility.universalAccessAuthWarn";
        let real = rect(2570., -187., 1060., 620.);
        let other = rect(2570., 443., 1060., 615.);
        let mut display = SceneDisplay {
            uuid: "second-display".into(),
            name: "Second display".into(),
            desktop_uuid: None,
            distribution: "2 4 2 0 0 h0.5 w0 w1".into(),
            bundles: [panel, "com.apple.finder", "org.example.editor", panel]
                .map(str::to_owned)
                .to_vec(),
            geometry: Some(SceneGeometry {
                area: rect(2570., -187., 1060., 1245.),
                frames: vec![real, other, real, rect(2840., 230., 461., 181.)],
                titles: ["Permission", "Desktop", "Document", "Permission 2"]
                    .map(str::to_owned)
                    .to_vec(),
                tiled: 2,
                groups: vec![vec![2, 0]],
            }),
        };
        assert!(valid(std::slice::from_ref(&display)));
        remove_system_slots(&mut display).unwrap();
        assert!(valid(std::slice::from_ref(&display)));
        assert_eq!(display.bundles, ["org.example.editor", "com.apple.finder"]);
        let geometry = display.geometry.unwrap();
        assert_eq!(geometry.titles, ["Document", "Desktop"]);
        assert_eq!(geometry.frames, [real, other]);
        assert_eq!(geometry.tiled, 2);
        assert!(geometry.groups.is_empty());
    }
}
