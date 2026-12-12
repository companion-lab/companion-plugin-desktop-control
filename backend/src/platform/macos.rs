//! macOS integration: Accessibility (AXUIElement), Screen Recording TCC,
//! window focus and the native approval dialog.

use crate::platform::AppInfo;
use accessibility::{AXUIElement, AXUIElementAttributes};
use accessibility_sys::{kAXTrustedCheckOptionPrompt, AXIsProcessTrusted, AXIsProcessTrustedWithOptions};
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use serde_json::{json, Value};
use std::process::Command;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

fn osascript(script: &str) -> Option<String> {
    let out = Command::new("osascript").arg("-e").arg(script).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn screen_recording_allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn accessibility_allowed() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn permission_status() -> Value {
    json!({
        "screen_recording": screen_recording_allowed(),
        "accessibility": accessibility_allowed(),
    })
}

pub fn request_screen_permission() -> Value {
    unsafe {
        CGRequestScreenCaptureAccess();
    }
    permission_status()
}

pub fn request_accessibility_permission() -> Value {
    let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
    let value = CFBoolean::true_value();
    let dict = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
    unsafe {
        AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef());
    }
    permission_status()
}

pub fn frontmost_app() -> Option<AppInfo> {
    // System Events reports the real frontmost process; xcap's per-window
    // `is_focused` can be true for several windows at once.
    let out = osascript(
        r#"tell application "System Events"
set p to first application process whose frontmost is true
set n to name of p
set w to ""
try
  set w to name of front window of p
end try
return n & linefeed & w
end tell"#,
    )?;
    let mut lines = out.lines();
    let name = lines.next().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return None;
    }
    Some(AppInfo {
        name,
        title: lines.next().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string),
    })
}

fn pid_for_app(app: &str) -> Option<i32> {
    let script = format!(
        r#"tell application "System Events" to get unix id of first application process whose name is "{}""#,
        app.replace('\\', "\\\\").replace('"', "\\\"")
    );
    osascript(&script)?.parse().ok()
}

fn frontmost_pid() -> Option<i32> {
    osascript(
        r#"tell application "System Events" to get unix id of first application process whose frontmost is true"#,
    )?
    .parse()
    .ok()
}

fn app_name_for_window(window_id: u32) -> Option<String> {
    xcap::Window::all()
        .ok()?
        .into_iter()
        .find(|w| w.id().ok() == Some(window_id))
        .and_then(|w| w.app_name().ok())
}

pub fn focus_window(
    window_id: Option<u32>,
    app: Option<&str>,
    title: Option<&str>,
) -> Result<String, String> {
    let app_name = app
        .map(str::to_string)
        .or_else(|| window_id.and_then(app_name_for_window))
        .or_else(|| frontmost_app().map(|a| a.name))
        .filter(|a| !a.is_empty())
        .ok_or("no app or window to focus")?;

    let status = Command::new("open")
        .args(["-a", &app_name])
        .status()
        .map_err(|e| format!("open -a {app_name}: {e}"))?;
    if !status.success() {
        return Err(format!("could not activate {app_name}"));
    }

    // Raise the matching window when a title was given and AX is granted.
    if let (Some(title), true) = (title, accessibility_allowed()) {
        if let Some(pid) = pid_for_app(&app_name) {
            let app_el = AXUIElement::application(pid);
            if let Ok(windows) = app_el.windows() {
                for win in windows.iter() {
                    let win_title = win.title().map(|t| t.to_string()).unwrap_or_default();
                    if win_title.contains(title) {
                        let _ = win.perform_action(&CFString::new("AXRaise"));
                        break;
                    }
                }
            }
        }
    }
    Ok(format!("Focused {app_name}"))
}

// ─── Accessibility tree ─────────────────────────────────────────────────────

/// Node reference format: `ax:<pid>:<child index>/<child index>…`.
fn node_ref(pid: i32, path: &[usize]) -> String {
    let path = path
        .iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("/");
    format!("ax:{pid}:{path}")
}

fn parse_ref(value: &str) -> Result<(i32, Vec<usize>), String> {
    let rest = value
        .strip_prefix("ax:")
        .ok_or_else(|| format!("bad element reference {value:?} (expected ax:<pid>:<path>)"))?;
    let (pid, path) = rest
        .split_once(':')
        .ok_or_else(|| format!("bad element reference {value:?}"))?;
    let pid: i32 = pid.parse().map_err(|_| format!("bad pid in {value:?}"))?;
    let path = if path.is_empty() {
        Vec::new()
    } else {
        path.split('/')
            .map(|p| p.parse::<usize>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| format!("bad path in {value:?}"))?
    };
    Ok((pid, path))
}

/// AX reads fail with `kAXErrorCannotComplete` while an app is busy; a short
/// retry turns most of those into a usable tree.
fn children_with_retry(element: &AXUIElement, depth: usize) -> Result<Vec<AXUIElement>, String> {
    let mut last = String::new();
    for attempt in 0..3u64 {
        match element.children() {
            Ok(children) => return Ok(children.iter().map(|c| (*c).clone()).collect()),
            Err(e) => {
                last = format!("{e}");
                std::thread::sleep(std::time::Duration::from_millis(100 * (attempt + 1)));
            }
        }
    }
    Err(format!(
        "read children at depth {depth}: {last}. The app may be busy; retry, or take a screenshot and use mouse_click at coordinates."
    ))
}

fn resolve(pid: i32, path: &[usize]) -> Result<AXUIElement, String> {
    let mut element = AXUIElement::application(pid);
    // Don't let one unresponsive app block the whole plugin call.
    let _ = element.set_messaging_timeout(2.0);
    for (depth, index) in path.iter().enumerate() {
        let children = children_with_retry(&element, depth)?;
        element = children
            .get(*index)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "element path {} no longer exists; call get_accessibility_tree again",
                    node_ref(pid, path)
                )
            })?;
    }
    Ok(element)
}

fn describe(element: &AXUIElement) -> String {
    let role = element.role().map(|v| v.to_string()).unwrap_or_default();
    let title = element.title().map(|v| v.to_string()).unwrap_or_default();
    let desc = element
        .description()
        .map(|v| v.to_string())
        .unwrap_or_default();
    let ident = element
        .identifier()
        .map(|v| v.to_string())
        .unwrap_or_default();

    let mut out = if role.is_empty() {
        "element".to_string()
    } else {
        role
    };
    if !title.is_empty() {
        out.push_str(&format!(" title={title:?}"));
    }
    if !desc.is_empty() {
        out.push_str(&format!(" description={desc:?}"));
    }
    if !ident.is_empty() {
        out.push_str(&format!(" id={ident:?}"));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn walk(
    element: &AXUIElement,
    pid: i32,
    path: &mut Vec<usize>,
    depth: usize,
    max_depth: usize,
    max_nodes: usize,
    lines: &mut Vec<String>,
) {
    if lines.len() >= max_nodes {
        return;
    }
    lines.push(format!(
        "{}{} [{}]",
        "  ".repeat(depth),
        describe(element),
        node_ref(pid, path)
    ));
    if depth >= max_depth {
        return;
    }
    let Ok(children) = element.children() else {
        return;
    };
    for (i, child) in children.iter().enumerate() {
        path.push(i);
        walk(&child, pid, path, depth + 1, max_depth, max_nodes, lines);
        path.pop();
        if lines.len() >= max_nodes {
            return;
        }
    }
}

pub fn accessibility_tree(
    window_id: Option<u32>,
    max_depth: usize,
    max_nodes: usize,
) -> Result<String, String> {
    if !accessibility_allowed() {
        return Err(
            "Accessibility permission is not granted. Enable Desktop Control/Companion in System Settings → Privacy & Security → Accessibility."
                .into(),
        );
    }
    let pid = match window_id {
        Some(id) => app_name_for_window(id)
            .and_then(|app| pid_for_app(&app))
            .ok_or_else(|| format!("could not find the app for window {id}"))?,
        None => frontmost_pid().ok_or("no frontmost application")?,
    };
    let app = AXUIElement::application(pid);
    let mut lines = Vec::new();
    let mut path = Vec::new();
    walk(
        &app,
        pid,
        &mut path,
        0,
        max_depth.clamp(1, 12),
        max_nodes.clamp(1, 800),
        &mut lines,
    );
    Ok(lines.join("\n"))
}

pub fn press_element(element_ref: &str) -> Result<String, String> {
    if !accessibility_allowed() {
        return Err("Accessibility permission is not granted".into());
    }
    let (pid, path) = parse_ref(element_ref)?;
    let element = resolve(pid, &path)?;
    let desc = describe(&element);
    element.perform_action(&CFString::new("AXPress")).map_err(|e| {
        format!(
            "press {desc}: {e}. The element may be stale or the app busy: call get_accessibility_tree again, or take a screenshot and use mouse_click at its coordinates."
        )
    })?;
    Ok(format!("Pressed {desc}"))
}

// ─── Approval dialog ────────────────────────────────────────────────────────

pub fn confirm(prompt: &str) -> bool {
    let escaped = prompt.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!(
        r#"display dialog "{}" with title "Desktop Control" buttons {{"Deny","Allow"}} default button "Allow" with icon caution"#,
        escaped
    );
    osascript(&script)
        .map(|out| out.contains("Allow"))
        .unwrap_or(false)
}

pub fn platform_name() -> &'static str {
    "macos"
}
