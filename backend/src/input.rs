//! Synthetic mouse/keyboard input via `enigo`, created per call so the plugin
//! state stays `Send` and no platform handle is held across calls.

use enigo::{
    Axis, Button, Coordinate, Direction, Enigo, Key, Mouse, Settings as EnigoSettings,
};
#[cfg(not(target_os = "macos"))]
use enigo::Keyboard;
use std::thread;
use std::time::Duration;

fn enigo() -> Result<Enigo, String> {
    Enigo::new(&EnigoSettings::default()).map_err(|e| format!("input backend: {e}"))
}

/// Map a button and direction to the CoreGraphics event it should post.
///
/// `Direction::Click` is treated as a press; callers post the matching
/// release separately so both events share the same click state.
#[cfg(target_os = "macos")]
fn macos_button_spec(
    button: Button,
    direction: Direction,
) -> Result<
    (
        core_graphics::event::CGEventType,
        core_graphics::event::CGMouseButton,
        Option<i64>,
    ),
    String,
> {
    use core_graphics::event::{CGEventType, CGMouseButton};

    let down = !matches!(direction, Direction::Release);
    let (down_type, up_type, mouse_button, button_number) = match button {
        Button::Left => (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
            None,
        ),
        Button::Right => (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
            None,
        ),
        Button::Middle => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
            Some(2),
        ),
        Button::Back => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
            Some(3),
        ),
        Button::Forward => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
            Some(4),
        ),
        Button::ScrollUp
        | Button::ScrollDown
        | Button::ScrollLeft
        | Button::ScrollRight => return Err("scroll buttons are not click events".into()),
    };
    Ok((
        if down { down_type } else { up_type },
        mouse_button,
        button_number,
    ))
}

/// Post a mouse button event at an explicit screen point.
///
/// `enigo`'s macOS backend posts button events at `Enigo::location()`, which
/// mixes points with physical pixels and lands clicks a screen-height off on
/// Retina displays. Posting the event ourselves keeps the requested point.
#[cfg(target_os = "macos")]
fn macos_post_button(
    x: i32,
    y: i32,
    button: Button,
    direction: Direction,
    click_state: i64,
) -> Result<(), String> {
    use core_graphics::event::{CGEvent, CGEventTapLocation, EventField};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::CGPoint;

    let (event_type, mouse_button, button_number) = macos_button_spec(button, direction)?;
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "create mouse event source".to_string())?;
    let event = CGEvent::new_mouse_event(
        source,
        event_type,
        CGPoint::new(x as f64, y as f64),
        mouse_button,
    )
    .map_err(|_| "create mouse event".to_string())?;
    event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_state);
    if let Some(number) = button_number {
        event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, number);
    }
    event.post(CGEventTapLocation::HID);
    Ok(())
}

pub fn move_mouse(x: i32, y: i32, duration_ms: Option<u64>) -> Result<(), String> {
    let mut e = enigo()?;
    match duration_ms {
        Some(ms) if ms > 0 => {
            let (sx, sy) = cursor_position()?;
            let steps = ((ms / 16).clamp(1, 120)) as i64;
            for i in 1..=steps {
                let t = i as f64 / steps as f64;
                let nx = sx as f64 + (x - sx) as f64 * t;
                let ny = sy as f64 + (y - sy) as f64 * t;
                e.move_mouse(nx.round() as i32, ny.round() as i32, Coordinate::Abs)
                    .map_err(|err| err.to_string())?;
                thread::sleep(Duration::from_millis(ms / steps as u64));
            }
            Ok(())
        }
        _ => e
            .move_mouse(x, y, Coordinate::Abs)
            .map_err(|err| err.to_string()),
    }
}

pub fn parse_button(name: &str) -> Result<Button, String> {
    match name.to_lowercase().as_str() {
        "" | "left" => Ok(Button::Left),
        "right" => Ok(Button::Right),
        "middle" => Ok(Button::Middle),
        "back" => Ok(Button::Back),
        "forward" => Ok(Button::Forward),
        other => Err(format!("unknown mouse button: {other}")),
    }
}

pub fn click(x: Option<i32>, y: Option<i32>, button: &str, clicks: u32) -> Result<(), String> {
    if let (Some(x), Some(y)) = (x, y) {
        move_mouse(x, y, None)?;
    }
    let button = parse_button(button)?;
    let clicks = clicks.max(1);

    #[cfg(target_os = "macos")]
    {
        let (x, y) = match (x, y) {
            (Some(x), Some(y)) => (x, y),
            _ => cursor_position()?,
        };
        for i in 0..clicks {
            let click_state = i as i64 + 1;
            macos_post_button(x, y, button, Direction::Press, click_state)?;
            macos_post_button(x, y, button, Direction::Release, click_state)?;
            thread::sleep(Duration::from_millis(40));
        }
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let mut e = enigo()?;
        for _ in 0..clicks {
            e.button(button, Direction::Click)
                .map_err(|err| err.to_string())?;
            thread::sleep(Duration::from_millis(40));
        }
        Ok(())
    }
}

pub fn drag(
    from: (i32, i32),
    to: (i32, i32),
    button: &str,
    duration_ms: Option<u64>,
) -> Result<(), String> {
    let button = parse_button(button)?;
    move_mouse(from.0, from.1, None)?;
    let ms = duration_ms.unwrap_or(300).clamp(0, 10_000);
    let steps = ((ms / 16).clamp(1, 120)) as i64;

    #[cfg(target_os = "macos")]
    {
        let mut e = enigo()?;
        macos_post_button(from.0, from.1, button, Direction::Press, 1)?;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let nx = from.0 as f64 + (to.0 - from.0) as f64 * t;
            let ny = from.1 as f64 + (to.1 - from.1) as f64 * t;
            e.move_mouse(nx.round() as i32, ny.round() as i32, Coordinate::Abs)
                .map_err(|err| err.to_string())?;
            thread::sleep(Duration::from_millis(ms / steps as u64));
        }
        macos_post_button(to.0, to.1, button, Direction::Release, 1)?;
    }

    #[cfg(not(target_os = "macos"))]
    {
        let mut e = enigo()?;
        e.button(button, Direction::Press)
            .map_err(|err| err.to_string())?;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let nx = from.0 as f64 + (to.0 - from.0) as f64 * t;
            let ny = from.1 as f64 + (to.1 - from.1) as f64 * t;
            e.move_mouse(nx.round() as i32, ny.round() as i32, Coordinate::Abs)
                .map_err(|err| err.to_string())?;
            thread::sleep(Duration::from_millis(ms / steps as u64));
        }
        e.button(button, Direction::Release)
            .map_err(|err| err.to_string())?;
    }

    Ok(())
}

pub fn scroll(dx: i32, dy: i32) -> Result<(), String> {
    let mut e = enigo()?;
    if dx != 0 {
        e.scroll(dx, Axis::Horizontal)
            .map_err(|err| err.to_string())?;
    }
    if dy != 0 {
        e.scroll(dy, Axis::Vertical)
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Type text as Unicode keyboard events without going through the layout/TSM
/// lookup that enigo uses for characters.
///
/// macOS Text Services (TSMGetInputSourceProperty et al.) asserts it runs on
/// the main queue; plugin tool calls run on tokio blocking threads, which
/// crashed the host with SIGTRAP. CGEvent Unicode injection is thread-safe.
#[cfg(target_os = "macos")]
fn macos_type_text(text: &str, interval_ms: Option<u64>) -> Result<(), String> {
    use core_graphics::event::{CGEvent, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "create keyboard event source".to_string())?;
    for ch in text.chars() {
        match ch {
            '\n' => macos_press_shortcut("Return", &[])?,
            '\t' => macos_press_shortcut("Tab", &[])?,
            _ => {
                let s = ch.to_string();
                let down = CGEvent::new_keyboard_event(source.clone(), 0, true)
                    .map_err(|_| "create key event".to_string())?;
                down.set_string(&s);
                down.post(CGEventTapLocation::HID);
                let up = CGEvent::new_keyboard_event(source.clone(), 0, false)
                    .map_err(|_| "create key event".to_string())?;
                up.post(CGEventTapLocation::HID);
            }
        }
        if let Some(ms) = interval_ms {
            if ms > 0 {
                thread::sleep(Duration::from_millis(ms));
            }
        }
    }
    Ok(())
}

pub fn type_text(text: &str, interval_ms: Option<u64>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_type_text(text, interval_ms)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut e = enigo()?;
        match interval_ms {
            Some(ms) if ms > 0 => {
                for ch in text.chars() {
                    e.key(Key::Unicode(ch), Direction::Click)
                        .map_err(|err| err.to_string())?;
                    thread::sleep(Duration::from_millis(ms));
                }
                Ok(())
            }
            _ => e.text(text).map_err(|err| err.to_string()),
        }
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn parse_key(name: &str) -> Result<Key, String> {
    let lower = name.trim().to_lowercase();
    let key = match lower.as_str() {
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "escape" | "esc" => Key::Escape,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "up" | "uparrow" | "arrowup" => Key::UpArrow,
        "down" | "downarrow" | "arrowdown" => Key::DownArrow,
        "left" | "leftarrow" | "arrowleft" => Key::LeftArrow,
        "right" | "rightarrow" | "arrowright" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "page_up" => Key::PageUp,
        "pagedown" | "page_down" => Key::PageDown,
        "shift" => Key::Shift,
        "ctrl" | "control" => Key::Control,
        "alt" | "option" => Key::Alt,
        "meta" | "cmd" | "command" | "win" | "super" => Key::Meta,
        other if other.starts_with('f') && other[1..].parse::<u8>().is_ok() => {
            let n: u8 = other[1..].parse().unwrap();
            match n {
                1 => Key::F1,
                2 => Key::F2,
                3 => Key::F3,
                4 => Key::F4,
                5 => Key::F5,
                6 => Key::F6,
                7 => Key::F7,
                8 => Key::F8,
                9 => Key::F9,
                10 => Key::F10,
                11 => Key::F11,
                12 => Key::F12,
                _ => return Err(format!("unsupported function key: {name}")),
            }
        }
        other => {
            let mut chars = other.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Unicode(c),
                _ => return Err(format!("unknown key: {name}")),
            }
        }
    };
    Ok(key)
}

#[cfg(not(target_os = "macos"))]
fn parse_modifier(name: &str) -> Result<Key, String> {
    match name.trim().to_lowercase().as_str() {
        "meta" | "cmd" | "command" | "win" | "super" => Ok(Key::Meta),
        "ctrl" | "control" => Ok(Key::Control),
        "shift" => Ok(Key::Shift),
        "alt" | "option" | "opt" => Ok(Key::Alt),
        other => Err(format!("unknown modifier: {other}")),
    }
}

#[cfg(target_os = "macos")]
fn macos_keycode(name: &str) -> Option<u16> {
    let lower = name.trim().to_lowercase();
    let named = match lower.as_str() {
        "enter" | "return" => Some(36),
        "tab" => Some(48),
        "escape" | "esc" => Some(53),
        "space" => Some(49),
        "backspace" => Some(51),
        "delete" | "del" => Some(117),
        "up" | "uparrow" | "arrowup" => Some(126),
        "down" | "downarrow" | "arrowdown" => Some(125),
        "left" | "leftarrow" | "arrowleft" => Some(123),
        "right" | "rightarrow" | "arrowright" => Some(124),
        "home" => Some(115),
        "end" => Some(119),
        "pageup" | "page_up" => Some(116),
        "pagedown" | "page_down" => Some(121),
        "f1" => Some(122),
        "f2" => Some(120),
        "f3" => Some(99),
        "f4" => Some(118),
        "f5" => Some(96),
        "f6" => Some(97),
        "f7" => Some(98),
        "f8" => Some(100),
        "f9" => Some(101),
        "f10" => Some(109),
        "f11" => Some(103),
        "f12" => Some(111),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let mut chars = name.chars();
    let c = match (chars.next(), chars.next()) {
        (Some(c), None) => c.to_ascii_lowercase(),
        _ => return None,
    };
    // US ANSI virtual keycodes.
    let code = match c {
        'a' => 0,
        's' => 1,
        'd' => 2,
        'f' => 3,
        'h' => 4,
        'g' => 5,
        'z' => 6,
        'x' => 7,
        'c' => 8,
        'v' => 9,
        'b' => 11,
        'q' => 12,
        'w' => 13,
        'e' => 14,
        'r' => 15,
        'y' => 16,
        't' => 17,
        '1' => 18,
        '2' => 19,
        '3' => 20,
        '4' => 21,
        '6' => 22,
        '5' => 23,
        '=' => 24,
        '9' => 25,
        '7' => 26,
        '-' => 27,
        '8' => 28,
        '0' => 29,
        ']' => 30,
        'o' => 31,
        'u' => 32,
        '[' => 33,
        'i' => 34,
        'p' => 35,
        'l' => 37,
        'j' => 38,
        '\'' => 39,
        'k' => 40,
        ';' => 41,
        '\\' => 42,
        ',' => 43,
        '/' => 44,
        'n' => 45,
        'm' => 46,
        '.' => 47,
        ' ' => 49,
        '`' => 50,
        _ => return None,
    };
    Some(code)
}

/// Post a shortcut as one flagged key event pair.
///
/// Holding modifiers as separate press/release events left Command logically
/// down for later calls on macOS (Cmd+A followed by typed text ran menu
/// shortcuts), so the whole combination is posted as a single event.
#[cfg(target_os = "macos")]
fn macos_press_shortcut(key: &str, modifiers: &[String]) -> Result<(), String> {
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    let mut flags = CGEventFlags::empty();
    for m in modifiers {
        match m.trim().to_lowercase().as_str() {
            "meta" | "cmd" | "command" | "win" | "super" => {
                flags.insert(CGEventFlags::CGEventFlagCommand)
            }
            "ctrl" | "control" => flags.insert(CGEventFlags::CGEventFlagControl),
            "shift" => flags.insert(CGEventFlags::CGEventFlagShift),
            "alt" | "option" | "opt" => flags.insert(CGEventFlags::CGEventFlagAlternate),
            other => return Err(format!("unknown modifier: {other}")),
        }
    }
    let keycode = match macos_keycode(key) {
        Some(code) => {
            // The keycode table is lowercase; uppercase letters need Shift.
            if key
                .chars()
                .next()
                .map(|c| c.is_uppercase())
                .unwrap_or(false)
            {
                flags.insert(CGEventFlags::CGEventFlagShift);
            }
            code
        }
        // Symbols that need a different layout/shift combination are typed
        // as Unicode text instead of guessing a keycode.
        None => return macos_type_text(key, None),
    };
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "create keyboard event source".to_string())?;
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.clone(), keycode, down)
            .map_err(|_| "create keyboard event".to_string())?;
        event.set_flags(flags);
        event.post(CGEventTapLocation::HID);
    }
    Ok(())
}

pub fn press_key(key: &str, modifiers: &[String]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return macos_press_shortcut(key, modifiers);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut e = enigo()?;
        let mods = modifiers
            .iter()
            .map(|m| parse_modifier(m))
            .collect::<Result<Vec<_>, _>>()?;
        for m in &mods {
            e.key(*m, Direction::Press).map_err(|err| err.to_string())?;
        }
        let result = e
            .key(parse_key(key)?, Direction::Click)
            .map_err(|err| err.to_string());
        for m in mods.iter().rev() {
            let _ = e.key(*m, Direction::Release);
        }
        result
    }
}

pub fn cursor_position() -> Result<(i32, i32), String> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::event::CGEvent;
        use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

        // A null event carries the current cursor location in the same
        // top-left-origin point space as the mouse events we post.
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| "create event source".to_string())?;
        let event = CGEvent::new(source).map_err(|_| "create null event".to_string())?;
        let point = event.location();
        Ok((point.x as i32, point.y as i32))
    }
    #[cfg(not(target_os = "macos"))]
    {
        enigo()?.location().map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_named_and_character_keys() {
        assert!(matches!(parse_key("Enter").unwrap(), Key::Return));
        assert!(matches!(parse_key("esc").unwrap(), Key::Escape));
        assert!(matches!(parse_key("a").unwrap(), Key::Unicode('a')));
        assert!(matches!(parse_key("F5").unwrap(), Key::F5));
        assert!(parse_key("not-a-key").is_err());
    }

    #[test]
    fn parses_buttons() {
        assert!(matches!(parse_button("left").unwrap(), Button::Left));
        assert!(matches!(parse_button("RIGHT").unwrap(), Button::Right));
        assert!(parse_button("wheel").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_button_specs_cover_buttons_and_directions() {
        use core_graphics::event::{CGEventType, CGMouseButton};

        let (event, mouse_button, number) =
            macos_button_spec(Button::Left, Direction::Press).unwrap();
        assert!(matches!(event, CGEventType::LeftMouseDown));
        assert!(matches!(mouse_button, CGMouseButton::Left));
        assert_eq!(number, None);

        let (event, _, _) = macos_button_spec(Button::Left, Direction::Release).unwrap();
        assert!(matches!(event, CGEventType::LeftMouseUp));

        let (event, _, _) = macos_button_spec(Button::Right, Direction::Press).unwrap();
        assert!(matches!(event, CGEventType::RightMouseDown));

        let (event, _, number) = macos_button_spec(Button::Middle, Direction::Press).unwrap();
        assert!(matches!(event, CGEventType::OtherMouseDown));
        assert_eq!(number, Some(2));

        let (_, _, number) = macos_button_spec(Button::Back, Direction::Press).unwrap();
        assert_eq!(number, Some(3));

        let (_, _, number) = macos_button_spec(Button::Forward, Direction::Press).unwrap();
        assert_eq!(number, Some(4));

        assert!(macos_button_spec(Button::ScrollUp, Direction::Press).is_err());
    }

    #[test]
    #[ignore = "posts a real click for the external overlay probe"]
    fn live_click_probe() {
        let x = std::env::var("PROBE_X")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(400);
        let y = std::env::var("PROBE_Y")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(400);
        click(Some(x), Some(y), "left", 1).expect("click");
        std::thread::sleep(Duration::from_millis(400));
        eprintln!(
            "PROBE requested=({x},{y}) cursor_after={:?}",
            cursor_position()
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_keycodes_cover_common_keys() {
        assert_eq!(macos_keycode("a"), Some(0));
        assert_eq!(macos_keycode("S"), Some(1));
        assert_eq!(macos_keycode("Return"), Some(36));
        assert_eq!(macos_keycode("f12"), Some(111));
        assert_eq!(macos_keycode("?"), None);
    }
}
