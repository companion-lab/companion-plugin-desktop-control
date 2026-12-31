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

/// Effective capture rectangle in screen points: `(x, y, width, height)`.
///
/// A region is clamped to the display exactly like the capture call does, so
/// the returned origin is the top-left of the image the caller receives.
fn capture_rect(display: &DisplayInfo, region: Option<&Region>) -> (i32, i32, u32, u32) {
    match region {
        Some(region) => {
            let rx = (region.x - display.x).max(0) as u32;
            let ry = (region.y - display.y).max(0) as u32;
            let width = region
                .width
                .min(display.width.saturating_sub(rx))
                .max(1);
            let height = region
                .height
                .min(display.height.saturating_sub(ry))
                .max(1);
            (display.x + rx as i32, display.y + ry as i32, width, height)
        }
        None => (display.x, display.y, display.width, display.height),
    }
}

/// Display of the frontmost window, so a capture shows the screen the user is
/// looking at instead of always the primary display.
pub fn frontmost_display(displays: &[DisplayInfo]) -> Option<&DisplayInfo> {
    let windows = list_windows().ok()?;
    let window = windows.iter().find(|w| w.focused && !w.minimized)?;
    let x = window.x + window.width as i32 / 2;
    let y = window.y + window.height as i32 / 2;
    geometry::display_containing(displays, x, y)
}

// ─── Coordinate grid overlay ────────────────────────────────────────────────

fn blend(image: &mut image::RgbaImage, x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= image.width() as i32 || y >= image.height() as i32 {
        return;
    }
    let pixel = image.get_pixel_mut(x as u32, y as u32);
    let alpha = color[3] as f32 / 255.0;
    for (channel, value) in color.iter().take(3).enumerate() {
        pixel.0[channel] =
            (*value as f32 * alpha + pixel.0[channel] as f32 * (1.0 - alpha)).round() as u8;
    }
    pixel.0[3] = 255;
}

fn glyph(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

/// Draw a number with a light backing box so it stays readable on any content.
fn draw_number(image: &mut image::RgbaImage, x: i32, y: i32, value: i32, scale: i32) {
    let text = value.to_string();
    let advance = 4 * scale;
    let width = text.chars().count() as i32 * advance;
    for yy in y..y + 5 * scale + 2 {
        for xx in x..x + width {
            blend(image, xx, yy, [255, 255, 255, 190]);
        }
    }
    for (i, ch) in text.chars().enumerate() {
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        blend(
                            image,
                            x + i as i32 * advance + col * scale + dx,
                            y + row as i32 * scale + dy,
                            [0, 0, 0, 255],
                        );
                    }
                }
            }
        }
    }
}

/// Overlay a grid labeled in absolute screen points: minor lines every 100
/// points, heavier lines and a number every 500. Labels ride the top and left
/// edges. Reading a position off the grid does not depend on the image's
/// resolution, so it survives provider-side downscaling.
fn draw_coordinate_grid(image: &mut image::RgbaImage, origin: (i32, i32)) {
    const MINOR: i32 = 100;
    const MAJOR: i32 = 500;
    let width = image.width() as i32;
    let height = image.height() as i32;

    for x in 0..width {
        let point = origin.0 + x;
        if point.rem_euclid(MAJOR) == 0 {
            for y in 0..height {
                blend(image, x, y, [255, 0, 0, 110]);
            }
        } else if point.rem_euclid(MINOR) == 0 {
            for y in 0..height {
                blend(image, x, y, [255, 255, 255, 35]);
            }
        }
    }
    for y in 0..height {
        let point = origin.1 + y;
        if point.rem_euclid(MAJOR) == 0 {
            for x in 0..width {
                blend(image, x, y, [255, 0, 0, 110]);
            }
        } else if point.rem_euclid(MINOR) == 0 {
            for x in 0..width {
                blend(image, x, y, [255, 255, 255, 35]);
            }
        }
    }

    for x in 0..width {
        let point = origin.0 + x;
        if point.rem_euclid(MAJOR) == 0 {
            draw_number(image, x + 2, 2, point, 2);
        }
    }
    for y in 0..height {
        let point = origin.1 + y;
        if point.rem_euclid(MAJOR) == 0 {
            draw_number(image, 2, y + 2, point, 2);
        }
    }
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

/// A display or region capture at native resolution plus the screen-point
/// geometry it covers.
pub struct Capture {
    /// Image to hand to the model (native resolution for one display, the
    /// point-space composite for several).
    pub image: image::RgbaImage,
    /// Top-left of the capture in screen points.
    pub origin: (i32, i32),
    /// Size of the captured area in screen points.
    pub points: (u32, u32),
    /// Primary display, used for id/scale metadata.
    pub display: DisplayInfo,
    /// Displays included in the capture.
    pub displays: Vec<DisplayInfo>,
    pub region: bool,
    pub composite: bool,
    pub grid: bool,
    /// Native-resolution sources for the OCR excerpt (one per display).
    pub ocr_images: Vec<image::RgbaImage>,
}

/// Union of display bounds in points: `(min_x, min_y, width, height)`.
fn display_union(displays: &[DisplayInfo]) -> (i32, i32, u32, u32) {
    let min_x = displays.iter().map(|d| d.x).min().unwrap_or(0);
    let min_y = displays.iter().map(|d| d.y).min().unwrap_or(0);
    let max_x = displays.iter().map(|d| d.x + d.width as i32).max().unwrap_or(0);
    let max_y = displays.iter().map(|d| d.y + d.height as i32).max().unwrap_or(0);
    (
        min_x,
        min_y,
        (max_x - min_x).max(1) as u32,
        (max_y - min_y).max(1) as u32,
    )
}

fn capture_one(
    display: &DisplayInfo,
    region: Option<&Region>,
    grid: bool,
) -> Result<Capture, String> {
    let monitor = xcap::Monitor::all()
        .map_err(|e| format!("displays: {e}"))?
        .into_iter()
        .find(|m| m.id().ok() == Some(display.id))
        .ok_or_else(|| format!("display {} disappeared", display.id))?;

    let (origin_x, origin_y, width, height) = capture_rect(display, region);
    let image = if region.is_some() {
        monitor
            .capture_region(
                (origin_x - display.x) as u32,
                (origin_y - display.y) as u32,
                width,
                height,
            )
            .map_err(|e| format!("capture region: {e}"))?
    } else {
        monitor.capture_image().map_err(|e| format!("capture display: {e}"))?
    };

    Ok(Capture {
        ocr_images: vec![image.clone()],
        image,
        origin: (origin_x, origin_y),
        points: (width, height),
        display: display.clone(),
        displays: vec![display.clone()],
        region: region.is_some(),
        composite: false,
        grid,
    })
}

/// Capture the requested area: a region, one display, or (by default) every
/// display laid out in one point-space image.
pub fn capture(args: &Value) -> Result<Capture, String> {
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
    let grid = args["grid"].as_bool().unwrap_or(true);

    let display: Option<&DisplayInfo> = if let Some(region) = region {
        Some(
            geometry::display_containing(&displays, region.x, region.y)
                .or_else(|| {
                    geometry::display_containing(
                        &displays,
                        region.x + region.width as i32,
                        region.y,
                    )
                })
                .ok_or("region is outside every display")?,
        )
    } else if let Some(id) = display_id {
        Some(
            displays
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| format!("unknown display id {id}"))?,
        )
    } else {
        None
    };
    if let Some(display) = display {
        return capture_one(display, region.as_ref(), grid);
    }

    if !args["all_displays"].as_bool().unwrap_or(true) {
        let display =
            frontmost_display(&displays).unwrap_or_else(|| geometry::primary_display(&displays));
        return capture_one(display, None, grid);
    }

    // Composite: lay every display out in one point-space canvas so the model
    // can see all screens at once, using the same global coordinates the
    // mouse tools accept.
    let (min_x, min_y, width, height) = display_union(&displays);
    let mut canvas =
        image::RgbaImage::from_pixel(width, height, image::Rgba([24, 24, 24, 255]));
    let monitors = xcap::Monitor::all().map_err(|e| format!("displays: {e}"))?;
    let mut captured = Vec::new();
    let mut ocr_images = Vec::new();
    for display in &displays {
        let Some(monitor) = monitors.iter().find(|m| m.id().ok() == Some(display.id)) else {
            continue;
        };
        let Ok(native) = monitor.capture_image() else {
            continue;
        };
        let scaled = image::imageops::resize(
            &native,
            display.width.max(1),
            display.height.max(1),
            image::imageops::FilterType::Triangle,
        );
        image::imageops::replace(
            &mut canvas,
            &scaled,
            (display.x - min_x) as i64,
            (display.y - min_y) as i64,
        );
        ocr_images.push(native);
        captured.push(display.clone());
    }
    if captured.is_empty() {
        return Err("could not capture any display".into());
    }

    Ok(Capture {
        image: canvas,
        origin: (min_x, min_y),
        points: (width, height),
        display: geometry::primary_display(&displays).clone(),
        displays: captured,
        region: false,
        composite: true,
        grid,
        ocr_images,
    })
}

/// Encode a capture as the `companion_media` envelope the chat plugin
/// understands, in screen-point space: one image pixel is one point, so a
/// position estimated from the picture is directly usable as a mouse
/// coordinate - no scale arithmetic, and a provider that shrinks the image
/// introduces proportionally less error.
pub fn encode_capture(capture: &Capture, format: &str) -> Result<Value, String> {
    let (origin_x, origin_y) = capture.origin;
    let (width, height) = capture.points;
    let mut image = if capture.image.width() == width && capture.image.height() == height {
        capture.image.clone()
    } else {
        image::imageops::resize(
            &capture.image,
            width.max(1),
            height.max(1),
            image::imageops::FilterType::Triangle,
        )
    };
    if capture.grid {
        draw_coordinate_grid(&mut image, capture.origin);
    }

    let (mime, bytes) = encode(&image, format)?;
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let scale_x = width as f64 / image.width().max(1) as f64;
    let scale_y = height as f64 / image.height().max(1) as f64;
    let display = &capture.display;
    let area = if capture.composite {
        let list = capture
            .displays
            .iter()
            .map(|d| format!("{} {}x{} at ({}, {})", d.name, d.width, d.height, d.x, d.y))
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "all {} displays ({list}), covering x {origin_x}..{} and y {origin_y}..{}",
            capture.displays.len(),
            origin_x + width as i32,
            origin_y + height as i32
        )
    } else if capture.region {
        format!(
            "region at ({origin_x}, {origin_y}) {width}x{height} points of {}",
            display.name
        )
    } else {
        format!(
            "{} ({}x{} points at ({origin_x}, {origin_y}))",
            display.name, display.width, display.height
        )
    };
    let mut text = format!(
        "Screenshot of {area}: {}x{} px image (1 px = {:.2} x {:.2} points). \
Coordinates for mouse tools are SCREEN POINTS with a top-left origin; \
convert image pixel (px, py) with point = ({origin_x}, {origin_y}) + (px * {:.2}, py * {:.2}).",
        image.width(),
        image.height(),
        scale_x,
        scale_y,
        scale_x,
        scale_y
    );
    if capture.grid {
        text.push_str(
            " A grid labeled in screen points is overlaid (lines every 100, numbers every 500): \
read the target's coordinates from it.",
        );
    }
    text.push_str(
        " Vision models should prefer nx/ny fractions measured from the image top-left \
(nx=px/width, ny=py/height; range 0..1, not 0..1000 and not physical Retina pixels). \
mouse_move/mouse_click accept nx/ny directly; pass display_id for the target display.",
    );

    Ok(json!({
        "companion_media": {
            "text": text,
            "image": {
                "mime": mime,
                "data_base64": data,
                "width": image.width(),
                "height": image.height(),
                "scale_factor": scale_x as f32,
                "display_scale_factor": display.scale_factor.max(1.0),
                "origin_x": origin_x,
                "origin_y": origin_y,
                "display_id": display.id,
                "display_ids": capture.displays.iter().map(|d| d.id).collect::<Vec<_>>(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> DisplayInfo {
        DisplayInfo {
            id: 1,
            name: "Built-in".into(),
            x: 0,
            y: 0,
            width: 1512,
            height: 982,
            scale_factor: 2.0,
            primary: true,
        }
    }

    #[test]
    fn union_covers_every_display() {
        let main = display();
        let left = DisplayInfo {
            id: 2,
            x: -1920,
            y: -100,
            ..display()
        };
        assert_eq!(display_union(&[main.clone()]), (0, 0, 1512, 982));
        assert_eq!(
            display_union(&[main, left]),
            (-1920, -100, 1512 + 1920, 982 + 100)
        );
    }

    #[test]
    fn grid_marks_lines_in_screen_points() {
        let base = image::Rgba([10, 20, 30, 255]);
        let mut image = image::RgbaImage::from_pixel(220, 160, base);
        draw_coordinate_grid(&mut image, (0, 0));
        assert_ne!(*image.get_pixel(100, 80), base); // minor vertical line
        assert_eq!(*image.get_pixel(109, 80), base);
        assert_ne!(*image.get_pixel(50, 100), base); // minor horizontal line
        assert_eq!(*image.get_pixel(50, 109), base);
    }

    #[test]
    fn grid_uses_absolute_screen_points() {
        let base = image::Rgba([10, 20, 30, 255]);
        let mut image = image::RgbaImage::from_pixel(300, 120, base);
        draw_coordinate_grid(&mut image, (-237, -1080));
        assert_ne!(*image.get_pixel(37, 60), base); // -200
        assert_eq!(*image.get_pixel(47, 60), base);
        assert_ne!(*image.get_pixel(237, 60), base); // 0 (major)
    }

    #[test]
    #[ignore = "captures the real screen"]
    fn live_capture_is_point_sized() {
        let capture = capture(&serde_json::json!({})).expect("capture");
        assert_eq!(
            (capture.image.width(), capture.image.height()),
            capture.points,
            "the composite image must already be in point space"
        );
        eprintln!(
            "native capture {}x{} px for {}x{} points",
            capture.image.width(),
            capture.image.height(),
            capture.points.0,
            capture.points.1
        );
        let shot = encode_capture(&capture, "jpeg").expect("encode");
        eprintln!("{}", shot["companion_media"]["text"]);
        eprintln!(
            "sent {}x{}",
            shot["companion_media"]["image"]["width"],
            shot["companion_media"]["image"]["height"]
        );
    }

    #[test]
    fn full_display_capture_uses_display_rect() {
        assert_eq!(capture_rect(&display(), None), (0, 0, 1512, 982));
    }

    #[test]
    fn region_capture_reports_region_origin() {
        let region = Region {
            x: 500,
            y: 300,
            width: 400,
            height: 200,
        };
        assert_eq!(
            capture_rect(&display(), Some(&region)),
            (500, 300, 400, 200)
        );
    }

    #[test]
    fn region_respects_display_origin() {
        let display = DisplayInfo {
            x: -1920,
            y: 100,
            ..display()
        };
        let region = Region {
            x: -1820,
            y: 150,
            width: 100,
            height: 50,
        };
        assert_eq!(
            capture_rect(&display, Some(&region)),
            (-1820, 150, 100, 50)
        );
    }

    #[test]
    fn region_is_clamped_to_display() {
        let region = Region {
            x: 1400,
            y: 900,
            width: 400,
            height: 200,
        };
        assert_eq!(
            capture_rect(&display(), Some(&region)),
            (1400, 900, 112, 82)
        );

        let outside = Region {
            x: 2000,
            y: 1200,
            width: 100,
            height: 100,
        };
        assert_eq!(
            capture_rect(&display(), Some(&outside)),
            (2000, 1200, 1, 1)
        );
    }
}
