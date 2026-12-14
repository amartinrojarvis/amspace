//! Native, transient template gallery. Preview uses the same pure model as commit.
use crate::{
    native::{Obj, alloc_view, color, label, rect},
    tile_manager::PickerContext,
    tiling::{Desktop, Layout},
};
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
    sel,
};
use objc2_foundation::{NSPoint, NSRect, NSString};
use std::{ptr, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Templates,
    Scenes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Input {
    Template(usize),
    Scene(usize),
    Page(Section, isize),
    Library,
    Move(isize),
    Confirm,
    Cancel,
}

/// A gallery card: one of the eight built-in templates or one saved distribution.
#[derive(Clone, Debug, PartialEq)]
pub enum Selection {
    Layout(Layout),
    Custom(String),
    Scene(String),
}
/// Mirror of the acceptance test used by `apply_custom_distribution`.
fn fits_area(desktop: &Desktop, area: NSRect) -> bool {
    let frames = desktop.window_frames(area, 10.);
    !frames.is_empty()
        && frames.len() == desktop.order.len()
        && frames.iter().all(|(_, r)| {
            [r.origin.x, r.origin.y, r.size.width, r.size.height]
                .iter()
                .all(|n| n.is_finite())
                && r.size.width >= 80.
                && r.size.height >= 60.
                && r.origin.x >= area.origin.x - 0.001
                && r.origin.y >= area.origin.y - 0.001
                && r.origin.x + r.size.width <= area.origin.x + area.size.width + 0.001
                && r.origin.y + r.size.height <= area.origin.y + area.size.height + 0.001
        })
}
fn custom_proposal(
    context: &PickerContext,
    template: &crate::custom_templates::Template,
) -> Option<Desktop> {
    if template.count != context.desktop.order.len() {
        return None;
    }
    let mut desktop = context.desktop.clone();
    if !desktop.restore_distribution(&template.distribution) {
        return None;
    }
    // Named templates preserve the current grid, app minimums and tab groups,
    // exactly like Manager::restore_distribution_with_grid.
    desktop.grid = context.desktop.grid;
    fits_area(&desktop, context.area).then_some(desktop)
}
// macOS virtual key codes paired with the glyph on each card.
const TEMPLATE_KEYS: [(u16, &str); 10] = [
    (18, "1"),
    (19, "2"),
    (20, "3"),
    (21, "4"),
    (23, "5"),
    (22, "6"),
    (26, "7"),
    (28, "8"),
    (25, "9"),
    (29, "0"),
];
const SCENE_KEYS: [(u16, &str); 6] = [(0, "A"), (1, "S"), (2, "D"), (3, "F"), (5, "G"), (4, "H")];

pub(crate) fn key_input(key: u16, columns: usize, shift: bool) -> Option<Input> {
    if !shift {
        if let Some(index) = TEMPLATE_KEYS.iter().position(|&(code, _)| code == key) {
            return Some(Input::Template(index));
        }
        if let Some(index) = SCENE_KEYS.iter().position(|&(code, _)| code == key) {
            return Some(Input::Scene(index));
        }
        if key == 37 {
            return Some(Input::Library);
        }
    }
    Some(match key {
        116 | 121 => Input::Page(
            if shift {
                Section::Scenes
            } else {
                Section::Templates
            },
            if key == 116 { -1 } else { 1 },
        ),
        123 => Input::Move(-1),
        124 => Input::Move(1),
        125 => Input::Move(columns as isize),
        126 => Input::Move(-(columns as isize)),
        48 => Input::Move(if shift { -1 } else { 1 }),
        36 | 76 => Input::Confirm,
        53 => Input::Cancel,
        _ => return None,
    })
}
struct Gallery {
    frame: NSRect,
    viewport: NSRect,
    document: NSRect,
    cards: Vec<NSRect>,
    columns: usize,
}

const SCENE_HEIGHT: f64 = 122.;
const SCENE_WIDTH: f64 = 150.;
const SCENE_GAP: f64 = 12.;
const PAGE_TEMPLATE_PREVIOUS: isize = -3;
const PAGE_TEMPLATE_NEXT: isize = -4;
const PAGE_SCENE_PREVIOUS: isize = -5;
const PAGE_SCENE_NEXT: isize = -6;

fn scene_capacity(width: f64) -> usize {
    (((width - 16. + SCENE_GAP) / (SCENE_WIDTH + SCENE_GAP)) as usize).clamp(1, SCENE_KEYS.len())
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Pages {
    pub(crate) templates: usize,
    pub(crate) scenes: usize,
}

#[derive(Clone, Copy)]
struct Page {
    index: usize,
    count: usize,
    start: usize,
    end: usize,
}

impl Page {
    fn new(index: usize, total: usize, capacity: usize) -> Self {
        let count = total.div_ceil(capacity).max(1);
        let index = index.min(count - 1);
        let start = index * capacity;
        Self {
            index,
            count,
            start,
            end: (start + capacity).min(total),
        }
    }

    fn step(self, direction: isize) -> Option<usize> {
        self.index
            .checked_add_signed(direction)
            .filter(|&i| i < self.count)
    }
}

fn gallery_geometry(area: NSRect, count: usize) -> Gallery {
    let portrait = area.size.height > area.size.width;
    let columns = if portrait { 2 } else { 4 };
    let rows = count.div_ceil(columns);
    let (cw, ch) = if portrait { (180., 244.) } else { (210., 158.) };
    let grid_width = columns as f64 * (cw + 12.) - 12.;
    let width = (grid_width + 80.).min(area.size.width - 48.);
    let scale = ((width - 80.) / grid_width).clamp(0.1, 1.);
    let (cw, ch, gap) = (cw * scale, ch * scale, 12. * scale);
    let content_height = 16. + rows as f64 * ch + rows.saturating_sub(1) as f64 * gap;
    let height = (content_height + 132. + SCENE_HEIGHT).min(area.size.height - 32.);
    let frame = rect(
        (area.size.width - width) / 2.,
        (area.size.height - height) / 2.,
        width,
        height,
    );
    let viewport = rect(
        frame.origin.x + 24.,
        frame.origin.y + 52. + SCENE_HEIGHT,
        width - 48.,
        height - 132. - SCENE_HEIGHT,
    );
    let document = rect(0., 0., viewport.size.width, content_height);
    let cards = (0..count)
        .map(|index| {
            rect(
                8. + (index % columns) as f64 * (cw + gap),
                content_height - 8. - ch - (index / columns) as f64 * (ch + gap),
                cw,
                ch,
            )
        })
        .collect();
    Gallery {
        frame,
        viewport,
        document,
        cards,
        columns,
    }
}
fn thumbnail_area(card: NSRect, screen: NSRect) -> NSRect {
    let room = rect(
        card.origin.x + 14.,
        card.origin.y + 35.,
        card.size.width - 28.,
        card.size.height - 49.,
    );
    let scale = (room.size.width / screen.size.width).min(room.size.height / screen.size.height);
    let w = screen.size.width * scale;
    let h = screen.size.height * scale;
    rect(
        room.origin.x + (room.size.width - w) / 2.,
        room.origin.y + (room.size.height - h) / 2.,
        w,
        h,
    )
}
unsafe fn plate(parent: Obj, frame: NSRect, alpha: f64, accent: bool, radius: f64) -> Obj {
    unsafe {
        let view = alloc_view(class!(NSView), frame);
        let _: () = msg_send![&view, setWantsLayer:true];
        let layer: Obj = msg_send![&view, layer];
        let c = if accent {
            let accent: Obj = msg_send![class!(NSColor), controlAccentColor];
            msg_send![accent, colorWithAlphaComponent:alpha]
        } else {
            color(0.10, 0.12, 0.18, alpha)
        };
        let cg: *const crate::native::CgColor = msg_send![c, CGColor];
        let _: () = msg_send![layer, setBackgroundColor:cg];
        let _: () = msg_send![layer, setCornerRadius:radius];
        let _: () = msg_send![parent, addSubview:&*view];
        Retained::as_ptr(&view) as Obj
    }
}
unsafe fn light_label(parent: Obj, frame: NSRect, value: &str, size: f64, bold: bool) -> Obj {
    unsafe {
        let v = label(
            parent,
            frame,
            value,
            size,
            if bold { 0.35 } else { 0. },
            false,
        );
        let _: () = msg_send![v,setTextColor:color(0.94,0.96,1.,1.)];
        v
    }
}

unsafe fn card_caption(root: Obj, card: NSRect, key: &str, title: &str, fits: bool) {
    unsafe {
        if !fits {
            let badge = rect(
                card.origin.x + card.size.width - 84.,
                card.origin.y + card.size.height - 28.,
                74.,
                20.,
            );
            plate(root, badge, 0.98, false, 6.);
            let reason = light_label(root, badge, crate::i18n::tr("No cabe"), 11., true);
            let _: () = msg_send![reason, setAlignment:1isize];
        }
        let chip = rect(card.origin.x + 12., card.origin.y + 10., 25., 22.);
        plate(root, chip, 0.94, false, 6.);
        let key = light_label(root, chip, key, 12., true);
        let _: () = msg_send![key, setAlignment:1isize];
        let caption = light_label(
            root,
            rect(
                card.origin.x + 45.,
                card.origin.y + 10.,
                (card.size.width - 57.).max(1.),
                22.,
            ),
            title,
            12.,
            true,
        );
        let _: () = msg_send![caption, setLineBreakMode:4usize];
    }
}
fn transparent_view_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| unsafe {
        let mut builder = ClassBuilder::new(c"AMSpaceLayoutGhost", class!(NSView)).unwrap();
        builder.add_method(
            sel!(hitTest:),
            no_hit as extern "C-unwind" fn(Obj, Sel, objc2_foundation::NSPoint) -> Obj,
        );
        builder.register()
    })
}
extern "C-unwind" fn no_hit(_: Obj, _: Sel, _: objc2_foundation::NSPoint) -> Obj {
    ptr::null_mut()
}
fn panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| unsafe {
        let mut b = ClassBuilder::new(c"AMSpaceLayoutPanel", class!(NSPanel)).unwrap();
        b.add_method(
            sel!(canBecomeKeyWindow),
            can_key as extern "C-unwind" fn(Obj, Sel) -> Bool,
        );
        b.add_method(
            sel!(sendEvent:),
            send_event as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        b.add_method(
            sel!(resignKeyWindow),
            resign as extern "C-unwind" fn(Obj, Sel),
        );
        b.register()
    })
}
extern "C-unwind" fn can_key(_: Obj, _: Sel) -> Bool {
    Bool::YES
}
extern "C-unwind" fn send_event(panel: Obj, _: Sel, event: Obj) {
    unsafe {
        let _keep = Retained::retain(panel);
        let kind: usize = msg_send![event, type];
        let flags: usize = msg_send![event, modifierFlags];
        if kind == 10 && flags & ((1 << 18) | (1 << 19) | (1 << 20)) == 0 {
            let key: u16 = msg_send![event, keyCode];
            let shift = flags & (1 << 17) != 0;
            if let Some(input) = key_input(key, 1, shift) {
                let repeated: Bool = msg_send![event, isARepeat];
                if !repeated.as_bool() || matches!(input, Input::Move(_)) {
                    let timestamp: f64 = msg_send![event, timestamp];
                    crate::ui::layout_picker_key(panel, key, shift, Some(timestamp));
                }
                return;
            }
        }
        let _: () = msg_send![super(panel, class!(NSPanel)), sendEvent:event];
    }
}
extern "C-unwind" fn resign(panel: Obj, _: Sel) {
    unsafe {
        let _keep = Retained::retain(panel);
        let _: () = msg_send![super(panel, class!(NSPanel)), resignKeyWindow];
        crate::ui::cancel_layout_picker(panel);
    }
}
fn button_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| unsafe {
        let mut b = ClassBuilder::new(c"AMSpaceLayoutChoice", class!(NSButton)).unwrap();
        b.add_method(
            sel!(mouseEntered:),
            entered as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        b.add_method(
            sel!(mouseMoved:),
            entered as extern "C-unwind" fn(Obj, Sel, Obj),
        );
        b.register()
    })
}
extern "C-unwind" fn entered(button: Obj, _: Sel, _: Obj) {
    let tag: isize = unsafe { msg_send![button, tag] };
    if tag >= 0 {
        let panel: Obj = unsafe { msg_send![button, window] };
        if !panel.is_null() {
            crate::ui::layout_picker_hover(panel, tag as usize);
        }
    }
}
unsafe fn choice(
    parent: Obj,
    frame: NSRect,
    target: Obj,
    index: isize,
    name: &str,
    enabled: bool,
) -> Obj {
    unsafe {
        let button = alloc_view(button_class(), frame);
        let _: () = msg_send![&button,setTitle:&*NSString::from_str("")];
        let _: () = msg_send![&button,setBordered:false];
        let _: () = msg_send![&button,setTarget:target];
        let _: () = msg_send![&button,setAction:sel!(layoutChoice:)];
        let _: () = msg_send![&button,setTag:index];
        let _: () = msg_send![&button,setEnabled:enabled];
        let _: () = msg_send![&button,setAccessibilityLabel:&*NSString::from_str(name)];
        if index >= 0 && enabled {
            let tracking: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
            let tracking: Retained<AnyObject> = msg_send![tracking,initWithRect:NSRect::ZERO,options:(1usize|2|128|512),owner:&*button,userInfo:ptr::null::<AnyObject>()];
            let _: () = msg_send![&button,addTrackingArea:&*tracking];
        }
        let _: () = msg_send![parent,addSubview:&*button];
        Retained::as_ptr(&button) as Obj
    }
}

type Images<K> = std::collections::HashMap<K, Retained<AnyObject>>;

unsafe fn icon_view(parent: Obj, bounds: NSRect, image: &AnyObject, maximum: f64) {
    let size = maximum
        .min(bounds.size.width - 4.)
        .min(bounds.size.height - 4.);
    if size < 10. {
        return;
    }
    unsafe {
        let view = alloc_view(
            class!(NSImageView),
            rect(
                bounds.origin.x + (bounds.size.width - size) / 2.,
                bounds.origin.y + (bounds.size.height - size) / 2.,
                size,
                size,
            ),
        );
        let _: () = msg_send![&view,setImage:image];
        let _: () = msg_send![&view,setImageScaling:3usize];
        let _: () = msg_send![&view,setAccessibilityHidden:true];
        let _: () = msg_send![parent,addSubview:&*view];
    }
}

unsafe fn window_icons(context: &PickerContext, owners: &[(i32, u32)]) -> Images<u32> {
    let mut result = Images::new();
    if context.desktop.order.is_empty() {
        return result;
    }
    let mut apps = std::collections::HashMap::<i32, Option<Retained<AnyObject>>>::new();
    unsafe {
        for &(pid, id) in owners {
            if !context.desktop.order.contains(&id) {
                continue;
            }
            let image = apps.entry(pid).or_insert_with(|| {
                let app: Obj = msg_send![class!(NSRunningApplication),runningApplicationWithProcessIdentifier:pid];
                if app.is_null() { return None; }
                msg_send![app,icon]
            });
            if let Some(image) = image {
                result.insert(id, image.clone());
            }
        }
    }
    result
}

unsafe fn scene_icon<'a>(
    cache: &'a mut std::collections::HashMap<String, Option<Retained<AnyObject>>>,
    bundle: &str,
) -> Option<&'a AnyObject> {
    if !cache.contains_key(bundle) {
        let icon = unsafe {
            let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let url: Obj =
                msg_send![ws,URLForApplicationWithBundleIdentifier:&*NSString::from_str(bundle)];
            if url.is_null() {
                None
            } else {
                let path: Obj = msg_send![url, path];
                msg_send![ws,iconForFile:path]
            }
        };
        cache.insert(bundle.to_owned(), icon);
    }
    cache.get(bundle)?.as_deref()
}

unsafe fn scene_thumbnail(
    root: Obj,
    card: NSRect,
    entry: &crate::scene_library::Entry,
    cache: &mut std::collections::HashMap<String, Option<Retained<AnyObject>>>,
) {
    unsafe {
        let [display] = entry.displays.as_slice() else {
            return;
        };
        let monitor_width = card.size.width - 30.;
        let monitor = rect(card.origin.x + 15., card.origin.y + 32., monitor_width, 32.);
        plate(root, monitor, 0.9, false, 4.);
        let mut draw = |art: NSRect, slot: NSRect, index: usize| {
            let scale = ((monitor_width - 4.) / art.size.width).min(28. / art.size.height);
            let x0 = (slot.origin.x - art.origin.x).clamp(0., art.size.width);
            let y0 = (slot.origin.y - art.origin.y).clamp(0., art.size.height);
            let x1 = (slot.origin.x + slot.size.width - art.origin.x).clamp(x0, art.size.width);
            let y1 = (slot.origin.y + slot.size.height - art.origin.y).clamp(y0, art.size.height);
            if x1 > x0 && y1 > y0 {
                let bounds = rect(
                    monitor.origin.x + (monitor_width - art.size.width * scale) / 2. + x0 * scale,
                    monitor.origin.y + (32. + art.size.height * scale) / 2. - y1 * scale,
                    (x1 - x0) * scale,
                    (y1 - y0) * scale,
                );
                plate(root, bounds, 0.64, true, 1.5);
                if bounds.size.width >= 14.
                    && bounds.size.height >= 14.
                    && let Some(bundle) = display.bundles.get(index)
                    && let Some(icon) = scene_icon(cache, bundle)
                {
                    icon_view(root, bounds, icon, 17.);
                }
            }
        };
        if let Some(g) = &display.geometry {
            for (i, &frame) in g.frames.iter().enumerate() {
                if i < g.tiled || !g.groups.iter().any(|group| group.contains(&i)) {
                    draw(g.area, frame, i);
                }
            }
        } else if let Some(desktop) = crate::scene_library::ordinal_desktop(display) {
            let art = rect(0., 0., 1200., 800.);
            for (id, slot) in desktop.frames(art, 14.) {
                draw(art, slot, id.saturating_sub(1) as usize);
            }
        }
    }
}

unsafe fn pager(root: Obj, target: Obj, x: f64, y: f64, page: Page, section: Section) {
    if page.count == 1 {
        return;
    }
    let (previous, next) = match section {
        Section::Templates => (PAGE_TEMPLATE_PREVIOUS, PAGE_TEMPLATE_NEXT),
        Section::Scenes => (PAGE_SCENE_PREVIOUS, PAGE_SCENE_NEXT),
    };
    unsafe {
        let position = light_label(
            root,
            rect(x + 28., y, 56., 24.),
            &format!("{} / {}", page.index + 1, page.count),
            11.,
            false,
        );
        let _: () = msg_send![position, setAlignment:1isize];
        for (side, tag, glyph, name, direction) in [
            (
                0.,
                previous,
                "‹",
                crate::tr_format!("Página anterior", "Previous page"),
                -1,
            ),
            (
                84.,
                next,
                "›",
                crate::tr_format!("Página siguiente", "Next page"),
                1,
            ),
        ] {
            let frame = rect(x + side, y, 28., 24.);
            let enabled = page.step(direction).is_some();
            plate(root, frame, if enabled { 0.24 } else { 0.09 }, true, 6.);
            let label = light_label(root, frame, glyph, 14., true);
            let _: () = msg_send![label, setAlignment:1isize];
            let _: () = msg_send![label, setAlphaValue:if enabled {1.0f64} else {0.32f64}];
            let button = choice(root, frame, target, tag, &name, enabled);
            let hint = match (section, direction) {
                (Section::Templates, -1) => "⇞",
                (Section::Templates, _) => "⇟",
                (Section::Scenes, -1) => "⇧⇞",
                (Section::Scenes, _) => "⇧⇟",
            };
            let _: () =
                msg_send![button, setToolTip:&*NSString::from_str(&format!("{name} · {hint}"))];
        }
    }
}

pub struct Picker {
    panel: Retained<AnyObject>,
    scenes: Vec<String>,
    template_page: Page,
    scene_page: Page,
    template_count: usize,
    builtins: usize,
    pub context: PickerContext,
    pub selected: usize,
    pub columns: usize,
    // Scrolling a keyboard-selected card under a stationary pointer may emit
    // mouseEntered. Do not turn that geometry change into a user selection.
    keyboard_pointer: Option<NSPoint>,
    valid: Vec<bool>,
    titles: Vec<String>,
    custom: Vec<crate::custom_templates::Template>,
    card_views: Vec<Obj>,
    buttons: Vec<Obj>,
    window_icons: Images<u32>,
    high_contrast: bool,
    ghost: Obj,
    status: Obj,
}
impl Picker {
    pub fn is_panel_id(&self, id: isize) -> bool {
        let number: isize = unsafe { msg_send![&*self.panel, windowNumber] };
        number == id
    }
    pub fn new(context: PickerContext, target: Obj, defaults: Obj) -> Option<Self> {
        Self::with_pages(context, target, defaults, Pages::default())
    }

    pub(crate) fn with_pages(
        context: PickerContext,
        target: Obj,
        defaults: Obj,
        pages: Pages,
    ) -> Option<Self> {
        unsafe {
            let screens: Obj = msg_send![class!(NSScreen), screens];
            let primary: Obj = msg_send![screens, firstObject];
            if primary.is_null() {
                return None;
            }
            let primary: NSRect = msg_send![primary, frame];
            let area = context.area;
            let appkit = rect(
                area.origin.x,
                primary.size.height - area.origin.y - area.size.height,
                area.size.width,
                area.size.height,
            );
            let panel: Allocated<AnyObject> = msg_send![panel_class(), alloc];
            let panel: Retained<AnyObject> = msg_send![panel,initWithContentRect:appkit,styleMask:128usize,backing:2usize,defer:false];
            let _: () = msg_send![&panel,setReleasedWhenClosed:false];
            let _: () = msg_send![&panel,setOpaque:false];
            let _: () = msg_send![&panel,setBackgroundColor:color(0.,0.,0.,0.10)];
            let _: () = msg_send![&panel,setHasShadow:false];
            let _: () = msg_send![&panel,setLevel:3isize];
            let _: () = msg_send![&panel,setHidesOnDeactivate:false];
            // AppKit may constrain the initial content rect to its launch
            // screen. Position the nonactivating panel on the requested one.
            let _: () = msg_send![&panel,setCollectionBehavior:((1usize<<3)|(1<<6))];
            let _: () = msg_send![&panel,setFrame:appkit, display:false];
            let _: () = msg_send![&panel,setTitle:&*NSString::from_str(crate::i18n::tr("Distribuciones de esta pantalla"))];
            let root: Obj = msg_send![&panel, contentView];
            choice(
                root,
                rect(0., 0., area.size.width, area.size.height),
                target,
                -1,
                crate::i18n::tr("Cancelar selección"),
                true,
            );
            let ghost = alloc_view(
                transparent_view_class(),
                rect(0., 0., area.size.width, area.size.height),
            );
            let _: () = msg_send![root,addSubview:&*ghost];
            let owners = if context.desktop.order.is_empty() {
                vec![]
            } else {
                crate::window_server::visible_stack().unwrap_or_default()
            };
            let window_icons = window_icons(&context, &owners);
            let all_custom = crate::custom_templates::entries(defaults);
            let scene_entries = crate::scene_library::entries(defaults);
            let library_size = Layout::ALL.len() + all_custom.len();
            let template_page = Page::new(pages.templates, library_size, TEMPLATE_KEYS.len());
            let total = template_page.end - template_page.start;
            let builtins = if template_page.index == 0 {
                Layout::ALL.len()
            } else {
                0
            };
            let custom: Vec<_> = all_custom
                .into_iter()
                .skip(template_page.start.saturating_sub(Layout::ALL.len()))
                .take(total - builtins)
                .collect();
            let Gallery {
                frame: gallery,
                viewport,
                document,
                cards,
                columns,
            } = gallery_geometry(area, total);
            let backdrop = plate(root, gallery, 0.96, false, 22.);
            crate::native::hud_surface(backdrop, false, 0.95);
            let scene_page = Page::new(
                pages.scenes,
                scene_entries.len(),
                scene_capacity(viewport.size.width),
            );
            let right = gallery.origin.x + gallery.size.width - 24.;
            let head = gallery.origin.y + gallery.size.height - 43.;
            pager(
                root,
                target,
                right - 112.,
                head,
                template_page,
                Section::Templates,
            );
            // Static snapshot of the managed slots; the live overlay behind
            // the gallery remains the proposed layout, never a screen capture.
            let scale = (60. / area.size.width).min(42. / area.size.height);
            let current = rect(
                gallery.origin.x + 24.,
                head - 16.,
                area.size.width * scale,
                area.size.height * scale,
            );
            plate(root, current, 0.70, false, 4.);
            for (_, frame) in context.desktop.window_frames(area, 10.) {
                plate(
                    root,
                    rect(
                        current.origin.x + (frame.origin.x - area.origin.x) * scale,
                        current.origin.y + current.size.height
                            - (frame.origin.y - area.origin.y + frame.size.height) * scale,
                        frame.size.width * scale,
                        frame.size.height * scale,
                    ),
                    0.55,
                    true,
                    2.,
                );
            }
            let screen: Obj = msg_send![&panel, screen];
            let name: Option<Retained<NSString>> = if screen.is_null() {
                None
            } else {
                msg_send![screen, localizedName]
            };
            let display = name
                .map(|n| n.to_string())
                .unwrap_or_else(|| crate::i18n::tr("Distribuciones de esta pantalla").into());
            let mut valid = Vec::with_capacity(total);
            let advice = if builtins > 0 {
                crate::smart_layout::advice(defaults, &context, &owners, &mut valid)
            } else {
                None
            };
            let suggested = advice.and_then(|a| a.layout);
            let subtitle = if let Some(a) = advice {
                let mode = crate::i18n::tr(if a.learning {
                    "Aprendizaje local"
                } else {
                    "Solo geometría"
                });
                if let Some(layout) = a.layout {
                    let key = TEMPLATE_KEYS[layout.selection_index() as usize].1;
                    if a.learned {
                        crate::tr_format!(
                            "★ {key} · Elección frecuente · {mode}",
                            "★ {key} · Frequent choice · {mode}"
                        )
                    } else {
                        crate::tr_format!(
                            "★ {key} · Más espacio útil · {mode}",
                            "★ {key} · More usable space · {mode}"
                        )
                    }
                } else {
                    crate::tr_format!("Sin mejora clara · {mode}", "No clear improvement · {mode}")
                }
            } else {
                crate::tr_format!(
                    "Ahora · {display} · {} huecos",
                    "Now · {display} · {} slots",
                    context.desktop.order.len()
                )
            };
            let text_x = current.origin.x + current.size.width + 12.;
            light_label(
                root,
                rect(text_x, head, right - 120. - text_x, 26.),
                crate::i18n::tr("Plantillas"),
                21.,
                true,
            );
            light_label(
                root,
                rect(
                    text_x,
                    gallery.origin.y + gallery.size.height - 64.,
                    right - text_x,
                    20.,
                ),
                &subtitle,
                12.,
                false,
            );
            let scroll = alloc_view(class!(NSScrollView), viewport);
            let _: () = msg_send![&scroll, setDrawsBackground:false];
            let _: () = msg_send![&scroll, setHasVerticalScroller:true];
            let _: () = msg_send![&scroll, setAutohidesScrollers:true];
            let document = alloc_view(class!(NSView), document);
            let _: () = msg_send![&scroll, setDocumentView:&*document];
            let _: () = msg_send![root, addSubview:&*scroll];
            let root = Retained::as_ptr(&document) as Obj;
            let mut card_views = vec![];
            let mut buttons = vec![];
            if valid.is_empty() {
                valid.extend(
                    Layout::ALL[..builtins]
                        .iter()
                        .map(|&layout| context.proposal(layout).is_some()),
                );
            }
            let mut titles: Vec<String> = Layout::ALL[..builtins]
                .iter()
                .map(|layout| layout.screen_name(area).to_string())
                .collect();
            for (index, card) in cards.iter().take(builtins).enumerate() {
                let layout = Layout::ALL[index];
                card_views.push(plate(root, *card, 0.10, true, 12.));
                let thumb = thumbnail_area(*card, area);
                plate(root, thumb, 0.75, false, 4.);
                // Representative thumbnails remain recognizable with 0–2 windows.
                let mut example = Desktop::configured(layout, None);
                let examples = layout.example_count();
                let ids: Vec<u32> = (1..=examples).collect();
                example.reconcile_at(&ids, area, 10., None);
                for (slot, (_, frame)) in example.frames(area, 10.).into_iter().enumerate() {
                    let scale = thumb.size.width / area.size.width;
                    plate(
                        root,
                        rect(
                            thumb.origin.x + (frame.origin.x - area.origin.x) * scale,
                            thumb.origin.y + thumb.size.height
                                - (frame.origin.y - area.origin.y + frame.size.height) * scale,
                            frame.size.width * scale,
                            frame.size.height * scale,
                        ),
                        if !valid[index] {
                            0.18
                        } else if slot == 0 {
                            0.94
                        } else {
                            0.52
                        },
                        true,
                        2.,
                    );
                }
                let key = TEMPLATE_KEYS[index].1;
                let mut caption = layout.short_name(area).to_owned();
                if suggested == Some(layout) {
                    caption.insert_str(0, "★ ");
                    titles[index] =
                        crate::tr_format!("{} · Sugerida", "{} · Suggested", titles[index]);
                }
                card_caption(root, *card, key, &caption, valid[index]);
                buttons.push(choice(
                    root,
                    *card,
                    target,
                    index as isize,
                    &titles[index],
                    valid[index],
                ));
            }
            // Guarded library: same slot count, then the same hard 80×60 minimum.
            for (offset, template) in custom.iter().enumerate() {
                let index = builtins + offset;
                let card = &cards[index];
                let proposed = custom_proposal(&context, template);
                let fits = proposed.is_some();
                valid.push(fits);
                titles.push(template.name.clone());
                card_views.push(plate(root, *card, 0.10, true, 12.));
                let thumb = thumbnail_area(*card, area);
                plate(root, thumb, 0.75, false, 4.);
                if let Some(desktop) = proposed.or_else(|| template.preview()) {
                    let scale = thumb.size.width / area.size.width;
                    for (_, frame) in desktop.window_frames(area, 10.) {
                        plate(
                            root,
                            rect(
                                thumb.origin.x + (frame.origin.x - area.origin.x) * scale,
                                thumb.origin.y + thumb.size.height
                                    - (frame.origin.y - area.origin.y + frame.size.height) * scale,
                                frame.size.width * scale,
                                frame.size.height * scale,
                            ),
                            if fits { 0.48 } else { 0.16 },
                            true,
                            2.,
                        );
                    }
                }
                card_caption(root, *card, TEMPLATE_KEYS[index].1, &template.name, fits);
                buttons.push(choice(
                    root,
                    *card,
                    target,
                    index as isize,
                    &template.name,
                    fits,
                ));
            }
            let mut scenes = Vec::with_capacity(scene_page.end - scene_page.start);
            let root: Obj = msg_send![&panel, contentView];
            let y = gallery.origin.y + 52.;
            let scene_header = y + 88.;
            let left = viewport.origin.x;
            plate(
                root,
                rect(left, y + 120., viewport.size.width, 1.),
                0.18,
                true,
                0.,
            );
            light_label(
                root,
                rect(left, scene_header, viewport.size.width - 230., 25.),
                crate::i18n::tr("Escenas de trabajo"),
                16.,
                true,
            );
            let link = rect(right - 99., scene_header, 99., 24.);
            plate(root, link, 0.18, true, 6.);
            let library = crate::tr_format!("L · Ver todas", "L · View all");
            let label = light_label(root, link, &library, 11., true);
            let _: () = msg_send![label, setAlignment:1isize];
            choice(root, link, target, -2, &library, true);
            pager(
                root,
                target,
                link.origin.x - 123.,
                scene_header,
                scene_page,
                Section::Scenes,
            );
            if scene_entries.is_empty() {
                light_label(
                    root,
                    rect(left + 8., y + 26., viewport.size.width - 16., 24.),
                    &crate::tr_format!("No hay escenas guardadas", "No saved scenes"),
                    12.,
                    false,
                );
            }
            let mut scene_icons = std::collections::HashMap::new();
            for (offset, entry) in scene_entries
                .into_iter()
                .skip(scene_page.start)
                .take(scene_page.end - scene_page.start)
                .enumerate()
            {
                let card = rect(
                    left + 8. + offset as f64 * (SCENE_WIDTH + SCENE_GAP),
                    y + 5.,
                    SCENE_WIDTH,
                    72.,
                );
                card_views.push(plate(root, card, 0.10, true, 12.));
                scene_thumbnail(root, card, &entry, &mut scene_icons);
                card_caption(root, card, SCENE_KEYS[offset].1, &entry.name, true);
                buttons.push(choice(
                    root,
                    card,
                    target,
                    (total + offset) as isize,
                    &entry.name,
                    true,
                ));
                let description = if let [display] = entry.displays.as_slice() {
                    let groups = display.geometry.as_ref().map_or(0, |g| g.groups.len());
                    crate::tr_format!(
                        "{} · {} · principal · {} ventanas · {} grupos",
                        "{} · {} · primary display · {} windows · {} groups",
                        entry.name,
                        entry
                            .profile
                            .map_or(crate::i18n::tr("Escenas de trabajo"), |p| p.label()),
                        display.bundles.len(),
                        groups
                    )
                } else {
                    crate::tr_format!(
                        "{} · confirma la pantalla principal antes de cargar",
                        "{} · confirm the primary display before loading",
                        entry.name
                    )
                };
                titles.push(description);
                valid.push(true);
                scenes.push(entry.id);
            }
            let status = light_label(
                root,
                rect(
                    gallery.origin.x + 24.,
                    gallery.origin.y + 17.,
                    gallery.size.width - 48.,
                    24.,
                ),
                "",
                11.,
                false,
            );
            let selected = if builtins == 0 {
                0
            } else {
                context.desktop.layout.selection_index() as usize
            };
            let workspace: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
            let high_contrast = msg_send![workspace, accessibilityDisplayShouldIncreaseContrast];
            let mut picker = Self {
                panel,
                scenes,
                template_page,
                scene_page,
                template_count: total,
                builtins,
                context,
                selected,
                columns,
                // Opening the panel under a parked pointer is not a selection.
                keyboard_pointer: Some(msg_send![class!(NSEvent), mouseLocation]),
                valid,
                titles,
                custom,
                card_views,
                buttons,
                window_icons,
                high_contrast,
                ghost: Retained::as_ptr(&ghost) as Obj,
                status,
            };
            picker.render(None);
            Some(picker)
        }
    }
    pub fn show(&self) {
        unsafe {
            let _: () = msg_send![&self.panel,makeKeyAndOrderFront:ptr::null::<AnyObject>()];
        }
    }
    pub(crate) fn keyboard_navigation(&mut self) {
        self.keyboard_pointer = Some(unsafe { msg_send![class!(NSEvent), mouseLocation] });
    }
    pub(crate) fn hover(&mut self, panel: Obj, index: usize) {
        if !std::ptr::eq(Retained::as_ptr(&self.panel), panel) {
            return;
        }
        if let Some(origin) = self.keyboard_pointer {
            let now: NSPoint = unsafe { msg_send![class!(NSEvent), mouseLocation] };
            if (now.x - origin.x).abs().max((now.y - origin.y).abs()) < 0.5 {
                return;
            }
            self.keyboard_pointer = None;
        }
        self.select(index);
    }
    pub(crate) fn direct(&mut self, section: Section, key: usize) -> bool {
        match section {
            Section::Templates if key < self.template_count => self.choose(key),
            Section::Scenes if key < self.scenes.len() => self.choose(self.template_count + key),
            _ => false,
        }
    }

    pub(crate) fn pages_after(&self, section: Section, direction: isize) -> Option<Pages> {
        Some(match section {
            Section::Templates => Pages {
                templates: self.template_page.step(direction)?,
                scenes: self.scene_page.index,
            },
            Section::Scenes => Pages {
                templates: self.template_page.index,
                scenes: self.scene_page.step(direction)?,
            },
        })
    }

    pub(crate) fn mouse_page(tag: isize) -> Option<(Section, isize)> {
        Some(match tag {
            PAGE_TEMPLATE_PREVIOUS => (Section::Templates, -1),
            PAGE_TEMPLATE_NEXT => (Section::Templates, 1),
            PAGE_SCENE_PREVIOUS => (Section::Scenes, -1),
            PAGE_SCENE_NEXT => (Section::Scenes, 1),
            _ => return None,
        })
    }
    pub(crate) fn choose(&mut self, index: usize) -> bool {
        if !self.valid.get(index).copied().unwrap_or(false) {
            return false;
        }
        self.selected = index;
        true
    }

    pub fn select(&mut self, index: usize) -> bool {
        if !self.valid.get(index).copied().unwrap_or(false) {
            return false;
        }
        if index != self.selected {
            let previous = std::mem::replace(&mut self.selected, index);
            self.render(Some(previous));
            crate::interaction_trace::mark(crate::interaction_trace::Stage::Preview);
        }
        true
    }
    pub fn move_selection(&mut self, offset: isize) {
        let total = self.valid.len() as isize;
        for step in 1..=total {
            let index = (self.selected as isize + offset * step).rem_euclid(total) as usize;
            if self.valid[index] {
                self.select(index);
                break;
            }
        }
    }
    /// The chosen card as either a built-in layout or a saved distribution.
    pub fn selection(&self) -> Option<Selection> {
        if !self.valid[self.selected] {
            return None;
        }
        if self.selected < self.builtins {
            return Some(Selection::Layout(Layout::ALL[self.selected]));
        }
        if let Some(index) = self.selected.checked_sub(self.template_count) {
            return self.scenes.get(index).cloned().map(Selection::Scene);
        }
        self.custom
            .get(self.selected - self.builtins)
            .map(|template| Selection::Custom(template.distribution.clone()))
    }
    fn render(&mut self, previous: Option<usize>) {
        unsafe {
            for (index, view) in self.card_views.iter().enumerate() {
                if previous.is_some_and(|old| old != index && index != self.selected) {
                    continue;
                }
                let suffix = if !self.valid[index] {
                    crate::i18n::tr(" · no cabe")
                } else if index == self.selected {
                    crate::i18n::tr(" · seleccionada")
                } else {
                    ""
                };
                let key = if index < self.template_count {
                    TEMPLATE_KEYS[index].1
                } else {
                    SCENE_KEYS[index - self.template_count].1
                };
                let title = format!("{key} · {}{suffix}", self.titles[index]);
                let _: () = msg_send![self.buttons[index],setAccessibilityLabel:&*NSString::from_str(&title)];
                crate::native::hud_surface(
                    *view,
                    index == self.selected && self.valid[index],
                    0.95,
                );
                if self.high_contrast {
                    let layer: Obj = msg_send![*view, layer];
                    let ink: Obj = msg_send![class!(NSColor), whiteColor];
                    let stroke: *const crate::native::CgColor = msg_send![ink, CGColor];
                    let _: () = msg_send![layer,setBorderColor:stroke];
                    let _: () = msg_send![layer,setBorderWidth:if index == self.selected {4f64} else {1.5f64}];
                }
                let _: () = msg_send![self.buttons[index],setState:if index==self.selected {1isize}else{0isize}];
            }
            let selected = self.card_views[self.selected];
            let bounds: NSRect = msg_send![selected, bounds];
            let _: bool = msg_send![selected, scrollRectToVisible:bounds];
            let empty: Retained<AnyObject> = msg_send![class!(NSArray), new];
            let _: () = msg_send![self.ghost,setSubviews:&*empty];
            let proposed = if !self.valid[self.selected] {
                None
            } else if self.selected < self.builtins {
                self.context.proposal(Layout::ALL[self.selected])
            } else {
                self.custom
                    .get(self.selected - self.builtins)
                    .and_then(|template| custom_proposal(&self.context, template))
            };
            if let Some(desktop) = proposed {
                let area = self.context.area;
                for (index, (id, frame)) in desktop.window_frames(area, 10.).iter().enumerate() {
                    let r = rect(
                        frame.origin.x - area.origin.x,
                        area.size.height - (frame.origin.y - area.origin.y) - frame.size.height,
                        frame.size.width,
                        frame.size.height,
                    );
                    plate(self.ghost, r, 0.20, true, 10.);
                    if let Some(icon) = self.window_icons.get(id) {
                        icon_view(self.ghost, r, icon, 46.);
                    }
                    light_label(
                        self.ghost,
                        rect(r.origin.x + 16., r.origin.y + r.size.height - 38., 60., 24.),
                        &(index + 1).to_string(),
                        18.,
                        true,
                    );
                }
            }
            let hint = if self.selected >= self.template_count {
                crate::tr_format!(
                    "{} · Pantalla principal · Intro: revisar",
                    "{} · Primary display · Return: review",
                    self.titles[self.selected]
                )
            } else if self.valid[self.selected] {
                crate::tr_format!(
                    "Vista previa · {} · Intro: aplicar · Esc: cerrar",
                    "Preview · {} · Return: apply · Esc: close",
                    self.titles[self.selected]
                )
            } else {
                crate::i18n::tr("Esta distribución no cabe. Elige otra plantilla.").to_owned()
            };
            crate::native::text(self.status, &hint);
        }
    }
}
impl Drop for Picker {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![&self.panel,orderOut:ptr::null::<AnyObject>()];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_and_thumbnails_fit_landscape_portrait_and_small_screens() {
        for area in [
            rect(0., 0., 1600., 900.),
            rect(-900., -400., 900., 1600.),
            rect(0., 0., 640., 480.),
        ] {
            let geometry = gallery_geometry(area, Layout::ALL.len());
            let gallery = geometry.frame;
            assert_eq!(
                geometry.columns,
                if area.size.height > area.size.width {
                    2
                } else {
                    4
                }
            );
            assert!(gallery.origin.x >= 0. && gallery.origin.y >= 0.);
            assert!(gallery.origin.x + gallery.size.width <= area.size.width);
            assert!(gallery.origin.y + gallery.size.height <= area.size.height);
            for card in geometry.cards {
                assert!(card.origin.x >= 0. && card.origin.y >= -0.001);
                let thumb = thumbnail_area(card, area);
                assert!(thumb.size.width > 0. && thumb.size.height > 0.);
                assert!(
                    (thumb.size.width / thumb.size.height - area.size.width / area.size.height)
                        .abs()
                        < 0.001
                );
                assert!(thumb.origin.x >= card.origin.x && thumb.origin.y >= card.origin.y);
            }
        }
    }
    #[test]
    fn keyboard_selection_adapts_to_gallery_orientation() {
        assert_eq!(key_input(125, 3, false), Some(Input::Move(3)));
        assert_eq!(key_input(124, 3, false), Some(Input::Move(1)));
        assert_eq!(key_input(125, 2, false), Some(Input::Move(2)));
        assert_eq!(key_input(48, 2, true), Some(Input::Move(-1)));
        assert_eq!(key_input(53, 2, false), Some(Input::Cancel));
        assert_eq!(key_input(36, 2, false), Some(Input::Confirm));
        for (index, &(code, _)) in TEMPLATE_KEYS.iter().enumerate() {
            assert_eq!(key_input(code, 3, false), Some(Input::Template(index)));
        }
        for (index, &(code, _)) in SCENE_KEYS.iter().enumerate() {
            assert_eq!(key_input(code, 3, false), Some(Input::Scene(index)));
        }
        assert_eq!(
            key_input(121, 3, false),
            Some(Input::Page(Section::Templates, 1))
        );
        assert_eq!(
            key_input(116, 3, true),
            Some(Input::Page(Section::Scenes, -1))
        );
    }
    #[test]
    fn paged_libraries_reach_every_card_and_compact_the_last_page() {
        for area in [
            rect(0., 0., 1600., 900.),
            rect(-1080., -200., 1080., 1889.),
            rect(0., 0., 640., 480.),
        ] {
            let first = gallery_geometry(area, 10);
            let last = gallery_geometry(area, 2);
            assert_eq!(first.frame.size.width, last.frame.size.width);
            assert!(last.viewport.size.height < first.viewport.size.height);
            assert!(last.viewport.size.height <= last.document.size.height + 0.01);
            assert_eq!(first.cards[0].size, last.cards[0].size);
            let viewport = first.viewport;
            assert!(viewport.size.height > 0.);
            assert!(first.frame.origin.y + first.frame.size.height <= area.size.height);
            for card in &first.cards {
                assert!(card.origin.x >= 8. && card.origin.y >= 7.99);
                assert!(card.origin.x + card.size.width <= first.document.size.width - 23.99);
                let thumb = thumbnail_area(*card, area);
                assert!(thumb.size.width > 0. && thumb.size.height > 0.);
                assert!(thumb.origin.y >= card.origin.y);
                assert!(thumb.origin.y + thumb.size.height <= card.origin.y + card.size.height);
            }
            for (total, capacity) in [(72, 10), (64, scene_capacity(viewport.size.width))] {
                let mut page = Page::new(0, total, capacity);
                assert_eq!(page.step(-1), None);
                let mut next = 0;
                loop {
                    assert_eq!(page.start, next);
                    assert!((1..=capacity).contains(&(page.end - page.start)));
                    next = page.end;
                    let Some(index) = page.step(1) else { break };
                    page = Page::new(index, total, capacity);
                }
                assert_eq!(next, total);
            }
        }
    }
    #[test]
    fn saved_preview_rejects_current_app_minimums_and_wrong_slot_counts() {
        let area = rect(0., 0., 1600., 900.);
        let mut desktop = Desktop::configured(Layout::Spiral, None);
        desktop.reconcile(&[101, 102], area, 10.);
        let text = desktop.save_distribution(area).unwrap();
        let template =
            crate::custom_templates::Template::parse("id".into(), "Mi reparto".into(), text)
                .unwrap();
        assert!(fits_area(&template.preview().unwrap(), area));
        desktop.set_minimum_sizes(&[(101, objc2_foundation::NSSize::new(1600., 90.))].into());
        let mut context = PickerContext {
            workspace: (1, 7),
            area,
            desktop,
        };
        assert!(custom_proposal(&context, &template).is_none());
        context.desktop.set_minimum_sizes(&Default::default());
        assert!(custom_proposal(&context, &template).is_some());
        context.desktop.remove(102);
        assert!(custom_proposal(&context, &template).is_none());
    }
    #[test]
    fn saved_preview_keeps_current_grid_identities_and_tab_bar_reservation() {
        let area = rect(-900., 40., 1800., 1200.);
        let mut saved = Desktop::configured(Layout::Spiral, Some((4, 4)));
        saved.reconcile(&[1, 2], area, 10.);
        let template = crate::custom_templates::Template::parse(
            "id".into(),
            "Con rejilla".into(),
            saved.save_distribution(area).unwrap(),
        )
        .unwrap();
        let mut desktop = Desktop::configured(Layout::Grid, Some((7, 3)));
        desktop.reconcile(&[101, 102], area, 10.);
        desktop = desktop
            .proposed_drop(103, crate::tiling::DropIntent::Group(101), area, 10.)
            .unwrap();
        let context = PickerContext {
            workspace: (1, 7),
            area,
            desktop: desktop.clone(),
        };
        let proposed = custom_proposal(&context, &template).unwrap();
        assert_eq!(proposed.grid, Some((7, 3)));
        assert_eq!(proposed.order, desktop.order);
        assert_eq!(proposed.groups(), desktop.groups());
        let slot = proposed
            .frames(area, 10.)
            .into_iter()
            .find(|(id, _)| *id == 103)
            .unwrap()
            .1;
        let window = proposed
            .window_frames(area, 10.)
            .into_iter()
            .find(|(id, _)| *id == 103)
            .unwrap()
            .1;
        let header = crate::tiling::TAB_BAR_HEIGHT + crate::tiling::TAB_BAR_GAP;
        assert_eq!(window.origin.y, slot.origin.y + header);
        assert_eq!(window.size.height, slot.size.height - header);
        assert!(context.desktop == desktop);
    }
}
