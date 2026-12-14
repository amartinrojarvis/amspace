//! On-demand advice. Only explicit, accepted commands can update local counters.
use crate::{
    native::Obj,
    tile_manager::{PickerContext, pref},
    tile_rules,
    tiling::Layout,
};
use objc2::msg_send;
use objc2_foundation::{NSRect, NSString, ns_string};

const LIMIT: usize = 64;

pub fn mode(d: Obj) -> isize {
    if d.is_null() {
        return 0;
    }
    match pref(d, "smart.mode") {
        v @ (1 | 2) => v,
        _ => 0,
    }
}
pub fn exclusions(d: Obj) -> Vec<String> {
    tile_rules::dictionary(d, ns_string!("smart.excluded"))
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}
pub fn exclude(d: Obj, id: &str, on: bool) {
    tile_rules::store(d, ns_string!("smart.excluded"), id, on.then_some(id));
    if on {
        let mut history = read(d);
        history.retain(|entry| !entry.apps.iter().any(|a| a.eq_ignore_ascii_case(id)));
        write(d, &history);
    }
}
pub fn erase(d: Obj) {
    unsafe {
        let _: () = msg_send![d,removeObjectForKey:ns_string!("smart.choices.v1")];
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    // H/V: sorted IDs of visible slots. S: directed source and target.
    pub kind: char,
    pub apps: Vec<String>,
    pub layout: Option<Layout>,
    pub count: u8,
}
fn valid(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}
fn parse(line: &str) -> Option<Entry> {
    let mut fields = line.split('|');
    let kind = match fields.next()? {
        "S" => 'S',
        "H" => 'H',
        "V" => 'V',
        _ => return None,
    };
    let code = fields.next()?.parse::<isize>().ok()?;
    let layout = if kind == 'S' && code == 0 {
        None
    } else if kind != 'S' {
        Some(Layout::ALL.into_iter().find(|l| l.index() == code)?)
    } else {
        return None;
    };
    let count = fields.next()?.parse::<u8>().ok()?;
    let apps = fields.map(str::to_owned).collect::<Vec<_>>();
    (count > 0
        && (2..=12).contains(&apps.len())
        && (kind != 'S' || apps.len() == 2)
        && apps.iter().all(|a| valid(a)))
    .then_some(Entry {
        kind,
        apps,
        layout,
        count,
    })
}
pub fn read(d: Obj) -> Vec<Entry> {
    unsafe {
        let raw: *mut NSString = msg_send![d,stringForKey:ns_string!("smart.choices.v1")];
        let Some(raw) = raw.as_ref() else {
            return vec![];
        };
        if raw.len() > 130000 {
            return vec![];
        }
        raw.to_string()
            .lines()
            .take(LIMIT)
            .filter_map(parse)
            .collect()
    }
}
fn write(d: Obj, entries: &[Entry]) {
    if entries.is_empty() {
        erase(d);
        return;
    }
    let text = entries
        .iter()
        .map(|e| {
            format!(
                "{}|{}|{}|{}",
                e.kind,
                e.layout.map_or(0, Layout::index),
                e.count,
                e.apps.join("|")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    unsafe {
        let _: () = msg_send![d,setObject:&*NSString::from_str(&text),forKey:ns_string!("smart.choices.v1")];
    }
}
fn record(entries: &mut Vec<Entry>, mut e: Entry) {
    if let Some(i) = entries
        .iter()
        .position(|v| v.kind == e.kind && v.apps == e.apps && v.layout == e.layout)
    {
        e.count = entries.remove(i).count.saturating_add(1);
    }
    entries.insert(0, e);
    entries.truncate(LIMIT);
}
fn bundle(pid: i32, blocked: &[String]) -> Option<String> {
    tile_rules::application_id(pid)
        .filter(|id| valid(id) && !blocked.iter().any(|b| b.eq_ignore_ascii_case(id)))
}
fn context(
    c: &PickerContext,
    blocked: &[String],
    pid: impl Fn(u32) -> Option<i32>,
) -> Option<Entry> {
    if !(2..=12).contains(&c.desktop.order.len()) || !c.desktop.groups().is_empty() {
        return None;
    }
    let mut apps = c
        .desktop
        .order
        .iter()
        .map(|&id| bundle(pid(id)?, blocked))
        .collect::<Option<Vec<_>>>()?;
    apps.sort();
    Some(Entry {
        kind: if c.area.size.width >= c.area.size.height {
            'H'
        } else {
            'V'
        },
        apps,
        layout: None,
        count: 1,
    })
}
pub fn template(d: Obj, c: &PickerContext, layout: Layout, pid: impl Fn(u32) -> Option<i32>) {
    if mode(d) != 2 {
        return;
    }
    if let Some(mut e) = context(c, &exclusions(d), pid) {
        e.layout = Some(layout);
        let mut entries = read(d);
        record(&mut entries, e);
        write(d, &entries)
    }
}
pub fn stack(d: Obj, source: i32, target: i32) {
    if mode(d) != 2 {
        return;
    }
    let blocked = exclusions(d);
    if let (Some(a), Some(b)) = (bundle(source, &blocked), bundle(target, &blocked)) {
        let mut entries = read(d);
        record(
            &mut entries,
            Entry {
                kind: 'S',
                apps: vec![a, b],
                layout: None,
                count: 1,
            },
        );
        write(d, &entries);
    }
}
pub fn frequent(d: Obj, source: i32, targets: &[i32]) -> Option<usize> {
    if mode(d) != 2 || targets.len() > 12 {
        return None;
    }
    let blocked = exclusions(d);
    let a = bundle(source, &blocked)?;
    let ids = targets
        .iter()
        .map(|&pid| bundle(pid, &blocked))
        .collect::<Vec<_>>();
    let entries = read(d);
    winner(ids.iter().enumerate().filter_map(|(i, id)| {
        let id = id.as_ref()?;
        entries
            .iter()
            .find(|e| e.kind == 'S' && e.apps[0] == a && e.apps[1] == *id)
            .map(|e| (i, e.count))
    }))
}
// Ambiguous targets and ties are deliberately left unmarked.
fn winner<T>(items: impl Iterator<Item = (T, u8)>) -> Option<T> {
    let mut best = None;
    let mut max = 1;
    for (item, n) in items {
        if n > max {
            max = n;
            best = Some(item)
        } else if n == max {
            best = None
        }
    }
    best
}
fn comfort(frames: &[(u32, NSRect)]) -> f64 {
    frames
        .iter()
        .map(|(_, f)| (f.size.width / 720.).min(f.size.height / 480.))
        .fold(1., f64::min)
        * 100.
}
fn choose(c: &PickerContext, favorite: Option<Layout>, valid: &mut Vec<bool>) -> Option<Layout> {
    if !(2..=12).contains(&c.desktop.order.len()) {
        return None;
    }
    let old = c.desktop.window_frames(c.area, 10.);
    if old.len() != c.desktop.order.len() {
        return None;
    }
    let score = comfort(&old);
    let mut best = score + 8.;
    let mut result = None;
    for layout in Layout::ALL {
        let proposal = c.preview(layout);
        valid.push(proposal.is_some());
        if layout == c.desktop.layout {
            continue;
        }
        let Some((_, frames)) = proposal else {
            continue;
        };
        let moved = frames.iter().filter(|f| !old.contains(f)).count();
        if moved == 0 {
            continue;
        }
        let space = comfort(&frames);
        let bonus = if Some(layout) == favorite && space >= score {
            15.
        } else {
            0.
        };
        let value = space + bonus - 5. * moved as f64 / old.len() as f64;
        if value > best {
            best = value;
            result = Some(layout)
        }
    }
    result
}
#[derive(Clone, Copy)]
pub struct Advice {
    pub layout: Option<Layout>,
    pub learned: bool,
    pub learning: bool,
}
pub fn advice(
    d: Obj,
    c: &PickerContext,
    owners: &[(i32, u32)],
    valid: &mut Vec<bool>,
) -> Option<Advice> {
    let m = mode(d);
    if m == 0 || !(2..=12).contains(&c.desktop.order.len()) {
        return None;
    }
    let key = if m == 2 {
        context(c, &exclusions(d), |id| {
            owners.iter().find(|v| v.1 == id).map(|v| v.0)
        })
    } else {
        None
    };
    let favorite = key.as_ref().and_then(|key| {
        winner(
            read(d)
                .iter()
                .filter(|e| e.kind == key.kind && e.apps == key.apps)
                .filter_map(|e| Some((e.layout?, e.count))),
        )
    });
    let choice = choose(c, favorite, valid);
    Some(Advice {
        layout: choice,
        learned: choice.is_some() && choice == favorite,
        learning: key.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{native::rect, tile_manager::save, tiling::Desktop};
    use objc2::{
        class,
        rc::{Allocated, Retained},
        runtime::AnyObject,
    };

    fn fixture(w: f64, h: f64, n: u32) -> PickerContext {
        let area = rect(-900., 40., w, h);
        let mut desktop = Desktop::default();
        desktop.reconcile_at(&(1..=n).collect::<Vec<_>>(), area, 10., None);
        PickerContext {
            area,
            desktop,
            workspace: (1, 9),
        }
    }
    #[test]
    fn geometry_uses_picker_constraints_and_never_mutates_the_desktop() {
        let mut improved = 0;
        for (w, h) in [(1600., 980.), (900., 1450.), (600., 450.)] {
            for n in 2..=10 {
                let c = fixture(w, h, n);
                let before = c.desktop.clone();
                let mut valid = vec![];
                let choice = choose(&c, None, &mut valid);
                assert!(before == c.desktop);
                if valid.is_empty() {
                    assert!(choice.is_none());
                    continue;
                }
                assert_eq!(
                    valid,
                    Layout::ALL.map(|layout| c.proposal(layout).is_some())
                );
                if let Some(layout) = choice {
                    let frames = c.preview(layout).unwrap().1;
                    assert!(comfort(&frames) > comfort(&before.window_frames(c.area, 10.)) + 8.);
                    improved += 1;
                }
            }
        }
        assert!(improved > 0);
        for n in [1, 13] {
            assert_eq!(
                choose(&fixture(1600., 900., n), Some(Layout::Grid), &mut vec![]),
                None
            );
        }
    }
    #[test]
    fn learned_choices_do_not_shrink_the_tightest_slot() {
        let mut c = fixture(1600., 980., 4);
        c.desktop = c.proposal(Layout::Grid).unwrap();
        assert_eq!(choose(&c, Some(Layout::Spiral), &mut vec![]), None);
        let c = fixture(4200., 3300., 4);
        assert_eq!(choose(&c, None, &mut vec![]), None);
        assert_eq!(
            choose(&c, Some(Layout::Grid), &mut vec![]),
            Some(Layout::Grid)
        );
    }
    #[test]
    fn no_guess_for_one_choice_or_ambiguous_destinations() {
        assert_eq!(winner([(0, 1)].into_iter()), None);
        assert_eq!(winner([(0, 3), (1, 3)].into_iter()), None);
        assert_eq!(winner([(0, 3), (1, 3), (2, 4)].into_iter()), Some(2));
    }
    #[test]
    fn bounded_counters_reject_corrupt_or_unexpected_fields() {
        for line in [
            "S|1|1|a|b",
            "V|88|9|a|b",
            "S|0|1|a|b|c",
            "H|2|0|a|b",
            "V|2|1|a|/tmp/title",
            "H|1|1|a|Brave Window",
        ] {
            assert!(parse(line).is_none())
        }
        let mut v = vec![];
        for i in 0..1000 {
            record(&mut v, parse(&format!("S|0|1|a|app{i}")).unwrap())
        }
        for _ in 0..300 {
            record(&mut v, parse("S|0|1|a|app980").unwrap())
        }
        assert_eq!(v.len(), 64);
        assert_eq!(v[0].count, 255);
        assert_eq!(v[0].apps[1], "app980");
    }
    #[test]
    fn opt_in_exclusion_and_deletion_use_an_isolated_domain() {
        unsafe {
            let suite = NSString::from_str(&format!("amspace.tests.smart.{}", std::process::id()));
            let obj: Allocated<AnyObject> = msg_send![class!(NSUserDefaults), alloc];
            let obj: Retained<AnyObject> = msg_send![obj,initWithSuiteName:&*suite];
            let _: () = msg_send![&obj,removePersistentDomainForName:&*suite];
            let d = Retained::as_ptr(&obj) as Obj;
            assert_eq!(mode(d), 0);
            let c = fixture(1600., 980., 4);
            for m in [0, 1, 99] {
                save(d, "smart.mode", m);
                template(d, &c, Layout::Grid, |_| {
                    panic!("app lookup without consent")
                });
                assert!(read(d).is_empty());
                assert_eq!(advice(d, &c, &[], &mut vec![]).is_some(), m == 1);
            }
            save(d, "smart.mode", 2);
            let e = parse("H|2|4|app.a|app.b").unwrap();
            write(d, &[e.clone(), parse("S|0|2|app.b|app.c").unwrap()]);
            save(d, "smart.mode", 0);
            exclude(d, "APP.C", true);
            assert_eq!(read(d), vec![e]);
            erase(d);
            assert!(read(d).is_empty());
            assert_eq!(exclusions(d), ["APP.C"]);
            exclude(d, "APP.C", false);
            assert!(exclusions(d).is_empty());
            let _: () = msg_send![&obj,removePersistentDomainForName:&*suite];
        }
    }
}
