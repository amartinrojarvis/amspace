//! Opt-in desktop backdrop for full-display recording, not a capture filter.
use crate::native::ScreenGeometry;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSRect;

unsafe extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}

#[derive(Default)]
pub(crate) struct Backdrop {
    panels: Vec<Panel>,
}

struct Panel {
    display: u32,
    frame: NSRect,
    window: Retained<AnyObject>,
}

impl Backdrop {
    pub(crate) fn update(&mut self, enabled: bool, displays: &[ScreenGeometry]) {
        if enabled {
            for display in displays {
                if let Some(panel) = self.panels.iter_mut().find(|p| p.display == display.id) {
                    if panel.frame != display.frame {
                        unsafe {
                            let _: () =
                                msg_send![&panel.window, setFrame:display.frame, display:true];
                        }
                        panel.frame = display.frame;
                    }
                } else {
                    self.panels.push(Panel::new(display));
                }
            }
        }
        self.panels
            .retain(|panel| enabled && displays.iter().any(|d| d.id == panel.display));
    }
}

impl Panel {
    fn new(display: &ScreenGeometry) -> Self {
        unsafe {
            let window: Allocated<AnyObject> = msg_send![class!(NSPanel), alloc];
            // Borderless and nonactivating: the desktop background never takes keyboard focus.
            let window: Retained<AnyObject> = msg_send![window, initWithContentRect:display.frame, styleMask:128usize, backing:2usize, defer:false];
            let color: Retained<AnyObject> = msg_send![class!(NSColor),
                colorWithSRGBRed:0.105f64, green:0.117f64, blue:0.14f64, alpha:1f64];
            let _: () = msg_send![&window, setBackgroundColor:&*color];
            let _: () = msg_send![&window, setOpaque:true];
            let _: () = msg_send![&window, setHasShadow:false];
            let _: () = msg_send![&window, setHidesOnDeactivate:false];
            let _: () = msg_send![&window, setBecomesKeyOnlyIfNeeded:true];
            // Desktop widgets sit above kCGDesktopIconWindowLevelKey. Stay below app windows.
            let level = CGWindowLevelForKey(18) + 6;
            let _: () = msg_send![&window, setLevel:level as isize];
            // CanJoinAllSpaces | Stationary | IgnoresCycle.
            let _: () = msg_send![&window, setCollectionBehavior:1usize | 16 | 64];
            let _: () = msg_send![&window, orderFrontRegardless];
            Self {
                display: display.id,
                frame: display.frame,
                window,
            }
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            let _: () = msg_send![&self.window, orderOut:std::ptr::null::<AnyObject>()];
        }
    }
}
