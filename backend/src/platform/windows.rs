//! Windows integration: foreground window, focus, UIAutomation tree and a
//! native MessageBox approval prompt.

use crate::platform::AppInfo;
use serde_json::{json, Value};
use uiautomation::patterns::UIInvokePattern;
use uiautomation::{UIAutomation, UITreeWalker};
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, MessageBoxW, SetForegroundWindow,
    IDYES, MB_ICONWARNING, MB_YESNO,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let written = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..written.max(0) as usize])
    }
}

pub fn frontmost_app() -> Option<AppInfo> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }
    let title = window_title(hwnd);
    Some(AppInfo {
        name: title.clone(),
        title: Some(title),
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
    let ok = unsafe { SetForegroundWindow(id as usize as HWND) };
    if ok == 0 {
        return Err("SetForegroundWindow failed (the window may be elevated)".into());
    }
    Ok(format!("Focused window {id}"))
}

pub fn accessibility_tree(
    window_id: Option<u32>,
    max_depth: usize,
    max_nodes: usize,
) -> Result<String, String> {
    let automation = UIAutomation::new().map_err(|e| format!("UIAutomation: {e}"))?;
    let walker = automation
        .create_tree_walker()
        .map_err(|e| format!("UIAutomation tree walker: {e}"))?;
    let root = match window_id {
        Some(id) => automation
            .element_from_handle((id as isize).into())
            .map_err(|e| format!("window handle {id}: {e}"))?,
        None => automation
            .get_root_element()
            .map_err(|e| format!("UIAutomation root: {e}"))?,
    };

    let mut lines = Vec::new();
    let mut path = Vec::new();
    walk(&walker, &root, &mut path, 0, max_depth, max_nodes, &mut lines);
    Ok(lines.join("\n"))
}

#[allow(clippy::too_many_arguments)]
fn walk(
    walker: &UITreeWalker,
    element: &uiautomation::UIElement,
    path: &mut Vec<usize>,
    depth: usize,
    max_depth: usize,
    max_nodes: usize,
    lines: &mut Vec<String>,
) {
    if lines.len() >= max_nodes {
        return;
    }
    let name = element.get_name().unwrap_or_default();
    let control = element
        .get_control_type()
        .map(|c| format!("{c:?}"))
        .unwrap_or_else(|_| "Element".into());
    let reference = format!(
        "uia:{}:{}",
        element.get_process_id().unwrap_or(0),
        path.iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("/")
    );
    lines.push(format!("{}{} name={name:?} [{reference}]", "  ".repeat(depth), control));
    if depth >= max_depth {
        return;
    }
    let Some(children) = walker.get_children(element) else {
        return;
    };
    for (i, child) in children.iter().enumerate() {
        path.push(i);
        walk(walker, child, path, depth + 1, max_depth, max_nodes, lines);
        path.pop();
        if lines.len() >= max_nodes {
            return;
        }
    }
}

pub fn press_element(element_ref: &str) -> Result<String, String> {
    let rest = element_ref
        .strip_prefix("uia:")
        .ok_or_else(|| format!("bad element reference {element_ref:?}"))?;
    let (_pid, path) = rest
        .split_once(':')
        .ok_or_else(|| format!("bad element reference {element_ref:?}"))?;
    let path: Vec<usize> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<usize>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("bad path in {element_ref:?}"))?;

    let automation = UIAutomation::new().map_err(|e| format!("UIAutomation: {e}"))?;
    let walker = automation
        .create_tree_walker()
        .map_err(|e| format!("UIAutomation tree walker: {e}"))?;
    let mut element = automation
        .get_root_element()
        .map_err(|e| format!("UIAutomation root: {e}"))?;
    for index in path {
        let children = walker
            .get_children(&element)
            .ok_or("element has no children")?;
        element = children
            .into_iter()
            .nth(index)
            .ok_or("element path no longer exists")?;
    }
    let pattern: UIInvokePattern = element
        .get_pattern()
        .map_err(|e| format!("element has no Invoke pattern: {e}"))?;
    pattern.invoke().map_err(|e| format!("invoke: {e}"))?;
    Ok("Invoked element".into())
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
    let text = wide(prompt);
    let title = wide("Desktop Control");
    let result = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING,
        )
    };
    result == IDYES
}

pub fn platform_name() -> &'static str {
    "windows"
}

#[allow(dead_code)]
fn _unused(_: WPARAM, _: LPARAM) {}
