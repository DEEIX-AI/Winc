//! Update the running application's Dock icon without modifying its signed bundle.

use super::*;

fn icon_png(black: bool) -> Option<Vec<u8>> {
    let svg = if black {
        include_str!("../../assets/icon-black.svg")
    } else {
        include_str!("../../assets/icon.svg")
    };
    let image = winc_preview::svg::load(svg, None, None)
        .ok()?
        .render(256, 256);
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 256, 256);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&image.rgba).ok()?;
    }
    Some(bytes)
}

/// Set the Dock icon on the `AppKit` main thread.
pub fn set_app_icon(black: bool) {
    let Some(bytes) = icon_png(black) else { return };
    // SAFETY: The event loop and settings handlers call this on the main thread.
    // NSData copies the PNG, and NSImage retains its decoded representation.
    unsafe {
        let data: *mut AnyObject =
            msg_send![class!(NSData), dataWithBytes: bytes.as_ptr(), length: bytes.len()];
        if data.is_null() {
            return;
        }
        let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let image: *mut AnyObject = msg_send![image, initWithData: data];
        if let Some(image) = Retained::from_raw(image) {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, setApplicationIconImage: &*image];
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_icon_variants_produce_distinct_pngs() {
        let black = super::icon_png(true).unwrap();
        let blue = super::icon_png(false).unwrap();
        assert!(black.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(blue.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_ne!(black, blue);
    }
}
