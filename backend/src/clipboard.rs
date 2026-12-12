//! Clipboard read/write via `arboard`.

pub fn read() -> Result<String, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    clipboard.get_text().map_err(|e| format!("read clipboard: {e}"))
}

pub fn write(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("write clipboard: {e}"))
}
