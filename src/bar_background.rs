//! Historical palette indices and custom opaque sRGB in the same defaults key.
use crate::native::{Obj, color};
use objc2::msg_send;

const LEGACY: [u32; 6] = [0x86ACCF, 0x95B49B, 0xADA0C9, 0xC5B18B, 0xC79EA8, 0xA7ADB5];
const CUSTOM: isize = 1 << 24;

pub fn encode(rgb: [f64; 3]) -> isize {
    rgb.into_iter().fold(0, |packed, v| {
        (packed << 8) | (v.clamp(0., 1.) * 255.).round() as isize
    }) | CUSTOM
}

pub fn decode(value: isize) -> Option<[f64; 3]> {
    let bits = match value {
        1..=6 => LEGACY[value as usize - 1],
        0x1000000..=0x1ffffff => value as u32,
        _ => return None,
    };
    Some([16, 8, 0].map(|shift| ((bits >> shift) & 255u32) as f64 / 255.))
}

pub unsafe fn apply(button: Obj, rgb: Option<[f64; 3]>) {
    unsafe {
        let _: () = msg_send![button, setWantsLayer:true];
        let layer: Obj = msg_send![button, layer];
        let cg: *const crate::native::CgColor = rgb.map_or(std::ptr::null(), |[r, g, b]| {
            let c = color(r, g, b, 0.24);
            msg_send![c, CGColor]
        });
        let _: () = msg_send![layer, setBackgroundColor:cg];
        let _: () = msg_send![layer, setCornerRadius:6f64];
        // Keep AppKit's native highlight, hit testing and accessibility intact.
        let _: () = msg_send![button, setNeedsDisplay:true];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_black_and_old_palette_are_distinct_from_transparent() {
        assert_eq!(decode(0), None);
        assert_eq!(decode(encode([0.; 3])), Some([0.; 3]));
        assert_eq!(decode(1), Some([0x86, 0xac, 0xcf].map(|v| v as f64 / 255.)));
        let rgb = [13, 87, 205].map(|v| v as f64 / 255.);
        assert_eq!(decode(encode(rgb)), Some(rgb));
    }
}
