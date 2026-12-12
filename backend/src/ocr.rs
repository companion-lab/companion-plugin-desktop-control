//! Optional OCR (`ocrs`) used by `find_text` when the accessibility tree has
//! no match or the target is a canvas/image-only UI.
//!
//! Models live in `<plugin_dir>/assets/ocr/` and are fetched by
//! `scripts/download-ocr-models.sh`; without them OCR is simply unavailable.

use image::RgbaImage;
use ocrs::{ImageSource, OcrEngine, OcrEngineParams, TextItem};
use std::path::{Path, PathBuf};

pub const DETECTION_MODEL: &str = "text-detection.onnx";
pub const RECOGNITION_MODEL: &str = "text-recognition.onnx";

#[derive(Debug, Clone)]
pub struct OcrMatch {
    pub text: String,
    /// Bounding box in image pixels: (left, top, right, bottom).
    pub bbox: (i32, i32, i32, i32),
}

pub struct Ocr {
    engine: OcrEngine,
}

impl Ocr {
    /// Load the engine, or return a descriptive error when the models are
    /// missing.
    pub fn load(assets_dir: &Path) -> Result<Ocr, String> {
        let detection = assets_dir.join(DETECTION_MODEL);
        let recognition = assets_dir.join(RECOGNITION_MODEL);
        if !detection.exists() || !recognition.exists() {
            return Err(format!(
                "OCR models are not installed (looked in {}). Run scripts/download-ocr-models.sh and rebuild the plugin.",
                assets_dir.display()
            ));
        }
        let detection_model =
            rten::Model::load_file(&detection).map_err(|e| format!("load OCR detection model: {e}"))?;
        let recognition_model = rten::Model::load_file(&recognition)
            .map_err(|e| format!("load OCR recognition model: {e}"))?;
        let engine = OcrEngine::new(OcrEngineParams {
            detection_model: Some(detection_model),
            recognition_model: Some(recognition_model),
            ..Default::default()
        })
        .map_err(|e| format!("create OCR engine: {e}"))?;
        Ok(Ocr { engine })
    }

    pub fn find(&self, image: &RgbaImage, query: &str) -> Result<Vec<OcrMatch>, String> {
        let rgb = image::DynamicImage::ImageRgba8(image.clone()).into_rgb8();
        let source = ImageSource::from_bytes(rgb.as_raw(), rgb.dimensions())
            .map_err(|e| format!("OCR image source: {e}"))?;
        let input = self
            .engine
            .prepare_input(source)
            .map_err(|e| format!("OCR prepare: {e}"))?;
        let words = self
            .engine
            .detect_words(&input)
            .map_err(|e| format!("OCR detect: {e}"))?;
        let lines = self.engine.find_text_lines(&input, &words);
        let recognized = self
            .engine
            .recognize_text(&input, &lines)
            .map_err(|e| format!("OCR recognize: {e}"))?;

        let needle = query.to_lowercase();
        let mut out = Vec::new();
        for line in recognized.into_iter().flatten() {
            let text = line.to_string();
            if !text.to_lowercase().contains(&needle) {
                continue;
            }
            let rect = line.bounding_rect();
            out.push(OcrMatch {
                text,
                bbox: (rect.left(), rect.top(), rect.right(), rect.bottom()),
            });
        }
        Ok(out)
    }
}

/// Model directory inside the installed plugin package.
pub fn assets_dir(plugin_dir: &Path) -> PathBuf {
    plugin_dir.join("assets").join("ocr")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_models_when_present() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/ocr");
        if !dir.join(DETECTION_MODEL).exists() || !dir.join(RECOGNITION_MODEL).exists() {
            eprintln!("OCR models not downloaded; skipping load test");
            return;
        }
        Ocr::load(&dir).expect("load OCR models");
    }
}
