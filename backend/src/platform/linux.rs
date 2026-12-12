//! Linux integration: X11 window focus, best-effort accessibility and a
//! zenity/kdialog approval prompt.
//!
//! Synthetic input and screenshots are handled by `enigo`/`xcap`. Under
//! Wayland, input injection and window control are restricted by the
//! compositor; X11 (or XWayland) is the supported path.

use crate::platform::AppInfo;
use serde_json::{json, Value};
use std::process::Command;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageData, ClientMessageEvent, ConnectionExt, EventMask};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

fn connect() -> Result<(RustConnection, usize), String> {
    x11rb::connect(None).map_err(|e| format!("connect to X11: {e}"))
}

pub fn frontmost_app() -> Option<AppInfo> {
    let windows = xcap::Window::all().ok()?;
    let focused = windows.into_iter().find(|w| w.is_focused().unwrap_or(false))?;
    Some(AppInfo {
        name: focused.app_name().unwrap_or_default(),
        title: focused.title().ok().filter(|t| !t.is_empty()),
    })
}

pub fn focus_window(
    window_id: Option<u32>,
    app: Option<&str>,
    title: Option<&str>,
) -> Result<String, String> {
    let windows = xcap::Window::all().map_err(|e| format!("list windows: {e}"))?;
    let target = windows
        .into_iter()
        .find(|w| {
            window_id.map(|id| w.id().ok() == Some(id)).unwrap_or(false)
                || app
                    .map(|a| w.app_name().map(|n| n.to_lowercase().contains(&a.to_lowercase())).unwrap_or(false))
                    .unwrap_or(false)
                || title
                    .map(|t| w.title().map(|n| n.to_lowercase().contains(&t.to_lowercase())).unwrap_or(false))
                    .unwrap_or(false)
        })
        .ok_or("no matching window")?;
    let id = target.id().map_err(|e| e.to_string())?;

    let (conn, screen_num) = connect()?;
    let root = conn.setup().roots[screen_num].root;
    let atom = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .atom;
    let event = ClientMessageEvent::new(
        32,
        id,
        atom,
        ClientMessageData::from([1u32, 0, 0, 0, 0]),
    );
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        Event::ClientMessage(event),
    )
    .map_err(|e| e.to_string())?;
    conn.flush().map_err(|e| e.to_string())?;
    Ok(format!("Focused window {id}"))
}

pub fn accessibility_tree(
    _window_id: Option<u32>,
    _max_depth: usize,
    _max_nodes: usize,
) -> Result<String, String> {
    Err(
        "The accessibility tree is not supported on Linux yet. Use screenshot and find_text with OCR instead."
            .into(),
    )
}

pub fn press_element(_element_ref: &str) -> Result<String, String> {
    Err("click_element is not supported on Linux yet; use mouse_click with coordinates".into())
}

pub fn permission_status() -> Value {
    json!({ "screen_recording": true, "accessibility": true })
}

pub fn request_screen_permission() -> Value {
    permission_status()
}

pub fn request_accessibility_permission() -> Value {
    permission_status()
}

pub fn confirm(prompt: &str) -> bool {
    if Command::new("zenity")
        .args(["--question", "--title", "Desktop Control", "--text", prompt])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return true;
    }
    Command::new("kdialog")
        .args(["--title", "Desktop Control", "--yesno", prompt])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn platform_name() -> &'static str {
    "linux"
}
