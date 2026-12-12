//! Screen capture and window listing (cross-platform via `xcap`).

use crate::geometry::{self, DisplayInfo};
use crate::platform::WindowInfo;
use base64::Engine as _;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub fn parse_region(args: &Value) -> Option<Region> {
    let r = args.get("region")?;
    Some(Region {
        x: r["x"].as_i64()? as i32,
        y: r["y"].as_i64()? as i32,
        width: r["width"].as_u64()?.clamp(1, 10_000) as u32,
        height: r["height"].as_u64()?.clamp(1, 10_000) as u32,
    })
}

fn encode(image: &image::RgbaImage, format: &str) -> Result<(String, Vec<u8>), String> {
    let mut bytes = Vec::new();
    let mime = if format.eq_ignore_ascii_case("png") {
        image::DynamicImage::ImageRgba8(image.clone())
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .map_err(|e| format!("encode PNG: {e}"))?;
        "image/png"
    } else {
        let mut cursor = std::io::Cursor::new(&mut bytes);
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 82);
        image::DynamicImage::ImageRgba8(image.clone())
            .write_with_encoder(encoder)
            .map_err(|e| format!("encode JPEG: {e}"))?;
        "image/jpeg"
    };
    Ok((mime.to_string(), bytes))
}

/// Capture a display or a region (absolute screen points) and return the
/// `companion_media` envelope the chat plugin understands.
pub fn screenshot(args: &Value) -> Result<Value, String> {
    let permissions = crate::platform::permission_status();
    if permissions["screen_recording"] == Value::Bool(false) {
        return Err(
            "Screen Recording permission is not granted. Enable Companion in System Settings → Privacy & Security → Screen Recording, then retry."
                .into(),
        );
    }
    let displays = geometry::list_displays()?;
    let display_id = args["display"].as_u64().map(|v| v as u32);
    let region = parse_region(args);
    let format = args["format"].as_str().unwrap_or("jpeg");

    let display: &DisplayInfo = if let Some(region) = region {
        geometry::display_containing(&displays, region.x, region.y)
            .or_else(|| geometry::display_containing(&displays, region.x + region.width as i32, region.y))
            .ok_or("region is outside every display")?
    } else if let Some(id) = display_id {
        displays
            .iter()
            .find(|d| d.id == id)
            .ok_or_else(|| format!("unknown display id {id}"))?
    } else {
        geometry::primary_display(&displays)
    };

    let monitor = xcap::Monitor::all()
        .map_err(|e| format!("displays: {e}"))?
        .into_iter()
        .find(|m| m.id().ok() == Some(display.id))
        .ok_or_else(|| format!("display {} disappeared", display.id))?;

    let image = if let Some(region) = region {
        let rx = (region.x - display.x).max(0) as u32;
        let ry = (region.y - display.y).max(0) as u32;
        let rw = region.width.min(display.width.saturating_sub(rx)).max(1);
        let rh = region.height.min(display.height.saturating_sub(ry)).max(1);
        monitor
            .capture_region(rx, ry, rw, rh)
            .map_err(|e| format!("capture region: {e}"))?
    } else {
        monitor.capture_image().map_err(|e| format!("capture display: {e}"))?
    };

    let (mime, bytes) = encode(&image, format)?;
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let scale = display.scale_factor.max(1.0);
    let text = format!(
        "Screenshot of {}: {}x{} px image of a {}x{} point display (scale {:.2}). \
Coordinates for mouse tools are SCREEN POINTS with a top-left origin; \
convert image pixel (px, py) with point = display origin + px / {:.2}.",
        display.name, image.width(), image.height(), display.width, display.height, scale, scale
    );

    Ok(json!({
        "companion_media": {
            "text": text,
            "image": {
                "mime": mime,
                "data_base64": data,
                "width": image.width(),
                "height": image.height(),
                "scale_factor": scale,
                "origin_x": display.x,
                "origin_y": display.y,
                "display_id": display.id,
            }
        }
    }))
}

pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
    let windows = xcap::Window::all().map_err(|e| format!("list windows: {e}"))?;
    let mut out = Vec::with_capacity(windows.len());
    for w in windows {
        let title = w.title().unwrap_or_default();
        let app = w.app_name().unwrap_or_default();
        if app.is_empty() && title.is_empty() {
            continue;
        }
        out.push(WindowInfo {
            id: w.id().unwrap_or(0),
            app,
            title,
            x: w.x().unwrap_or(0),
            y: w.y().unwrap_or(0),
            width: w.width().unwrap_or(0),
            height: w.height().unwrap_or(0),
            focused: w.is_focused().unwrap_or(false),
            minimized: w.is_minimized().unwrap_or(false),
        });
    }
    // Focused first, then on-screen (non-minimized) windows.
    out.sort_by_key(|w| (!w.focused, w.minimized, w.id));
    Ok(out)
}

pub fn capture_window_pixels(window_id: u32) -> Result<image::RgbaImage, String> {
    let windows = xcap::Window::all().map_err(|e| format!("list windows: {e}"))?;
    let window = windows
        .into_iter()
        .find(|w| w.id().ok() == Some(window_id))
        .ok_or_else(|| format!("no window with id {window_id}"))?;
    window
        .capture_image()
        .map_err(|e| format!("capture window {window_id}: {e}"))
}
