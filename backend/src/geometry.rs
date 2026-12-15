//! One coordinate model for the whole plugin.
//!
//! Every coordinate the model sees or sends is in **screen points** (the
//! logical space used by accessibility frames and synthetic input events).
//! Captured images are in physical pixels, so callers convert with the
//! display's `scale_factor`.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct DisplayInfo {
    pub id: u32,
    pub name: String,
    /// Logical origin in screen points.
    pub x: i32,
    pub y: i32,
    /// Logical size in screen points.
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub primary: bool,
}

impl DisplayInfo {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && x < self.x + self.width as i32
            && y < self.y + self.height as i32
    }

    /// Physical pixel offset inside the captured image for a screen point.
    ///
    /// Kept as the symmetric counterpart of `pixel_to_point` (currently used
    /// by tests and by callers that map model coordinates back to images).
    #[allow(dead_code)]
    pub fn point_to_pixel(&self, x: i32, y: i32) -> (i64, i64) {
        let scale = self.scale_factor.max(1.0) as f64;
        (
            ((x - self.x) as f64 * scale).round() as i64,
            ((y - self.y) as f64 * scale).round() as i64,
        )
    }

    /// Screen point for a pixel offset inside the captured image.
    #[allow(dead_code)]
    pub fn pixel_to_point(&self, px: f64, py: f64) -> (f64, f64) {
        let scale = self.scale_factor.max(1.0) as f64;
        (self.x as f64 + px / scale, self.y as f64 + py / scale)
    }
}

pub fn list_displays() -> Result<Vec<DisplayInfo>, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("list displays: {e}"))?;
    let mut out = Vec::with_capacity(monitors.len());
    for m in monitors {
        let id = m.id().map_err(|e| format!("display id: {e}"))?;
        let name = m.friendly_name().unwrap_or_else(|_| format!("Display {id}"));
        let x = m.x().map_err(|e| format!("display x: {e}"))?;
        let y = m.y().map_err(|e| format!("display y: {e}"))?;
        let width = m.width().map_err(|e| format!("display width: {e}"))?;
        let height = m.height().map_err(|e| format!("display height: {e}"))?;
        let scale_factor = m.scale_factor().unwrap_or(1.0);
        let primary = m.is_primary().unwrap_or(false);
        out.push(DisplayInfo {
            id,
            name,
            x,
            y,
            width,
            height,
            scale_factor,
            primary,
        });
    }
    if out.is_empty() {
        return Err("no displays found".into());
    }
    Ok(out)
}

pub fn primary_display(displays: &[DisplayInfo]) -> &DisplayInfo {
    displays
        .iter()
        .find(|d| d.primary)
        .unwrap_or_else(|| &displays[0])
}

pub fn display_containing(displays: &[DisplayInfo], x: i32, y: i32) -> Option<&DisplayInfo> {
    displays.iter().find(|d| d.contains(x, y))
}

/// Display selected by an optional id, falling back to the primary display.
pub fn display_by_id_or_primary<'a>(
    displays: &'a [DisplayInfo],
    display_id: Option<u32>,
) -> &'a DisplayInfo {
    match display_id {
        Some(id) => displays
            .iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| primary_display(displays)),
        None => primary_display(displays),
    }
}

/// Map relative fractions (0..1 from the display's top-left) to absolute
/// screen points. Resolution independent: survives image/video downscaling
/// because the model estimates a share of the frame rather than pixels.
pub fn fraction_to_point(display: &DisplayInfo, nx: f64, ny: f64) -> (i32, i32) {
    let nx = nx.clamp(0.0, 1.0);
    let ny = ny.clamp(0.0, 1.0);
    (
        display.x + (nx * display.width as f64).round() as i32,
        display.y + (ny * display.height as f64).round() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn retina() -> DisplayInfo {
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
    fn converts_points_and_pixels_both_ways() {
        let d = retina();
        assert_eq!(d.point_to_pixel(100, 50), (200, 100));
        assert_eq!(d.pixel_to_point(200.0, 100.0), (100.0, 50.0));
    }

    #[test]
    fn respects_display_origin() {
        let d = DisplayInfo {
            x: -1920,
            y: 100,
            ..retina()
        };
        assert_eq!(d.point_to_pixel(-1820, 150), (200, 100));
        assert!(d.contains(-1820, 150));
        assert!(!d.contains(0, 0));
    }

    #[test]
    fn fraction_maps_to_primary_points() {
        let d = retina(); // 1512x982 at (0,0)
        assert_eq!(fraction_to_point(&d, 0.0, 0.0), (0, 0));
        assert_eq!(fraction_to_point(&d, 1.0, 1.0), (1512, 982));
        assert_eq!(fraction_to_point(&d, 0.5, 0.5), (756, 491));
    }

    #[test]
    fn fraction_respects_negative_display_origin() {
        let d = DisplayInfo {
            x: -1920,
            y: -1080,
            ..retina()
        };
        // Top-left of the secondary display is its negative origin.
        assert_eq!(fraction_to_point(&d, 0.0, 0.0), (-1920, -1080));
        assert_eq!(fraction_to_point(&d, 1.0, 1.0), (-408, -98));
    }

    #[test]
    fn fraction_is_clamped() {
        let d = retina();
        assert_eq!(fraction_to_point(&d, -0.5, 2.0), (0, 982));
    }

    #[test]
    fn selects_display_by_id_else_primary() {
        let main = retina();
        let left = DisplayInfo {
            id: 2,
            x: -1920,
            ..retina()
        };
        let displays = vec![main.clone(), left.clone()];
        assert_eq!(display_by_id_or_primary(&displays, Some(2)).id, 2);
        assert_eq!(display_by_id_or_primary(&displays, Some(999)).id, 1);
        assert_eq!(display_by_id_or_primary(&displays, None).id, 1);
    }

    #[test]
    fn finds_display_for_point() {
        let left = DisplayInfo {
            id: 2,
            x: -1920,
            ..retina()
        };
        let main = retina();
        let displays = vec![main, left];
        assert_eq!(display_containing(&displays, 10, 10).unwrap().id, 1);
        assert_eq!(display_containing(&displays, -1000, 10).unwrap().id, 2);
        assert!(display_containing(&displays, 5000, 10).is_none());
    }
}
