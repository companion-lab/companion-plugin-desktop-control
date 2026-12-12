//! Policy checks that run before every mutating action: kill switch,
//! blocked apps, rate limits and the always-ask shortcut denylist.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Rollings-window limiter for mutating actions.
#[derive(Debug, Default)]
pub struct RateLimiter {
    window: VecDeque<Instant>,
}

impl RateLimiter {
    pub fn check(&mut self, limit_per_minute: u32) -> Result<(), String> {
        if limit_per_minute == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let cutoff = now - Duration::from_secs(60);
        while self.window.front().is_some_and(|t| *t < cutoff) {
            self.window.pop_front();
        }
        if self.window.len() >= limit_per_minute as usize {
            return Err(format!(
                "rate limit reached ({limit_per_minute} actions/minute); wait a moment or raise the limit in Desktop Control settings"
            ));
        }
        self.window.push_back(now);
        Ok(())
    }
}

/// True when the frontmost app or window title matches a blocked entry.
pub fn is_blocked(blocked: &[String], app: &str, title: &str) -> Option<String> {
    let app_l = app.to_lowercase();
    let title_l = title.to_lowercase();
    blocked
        .iter()
        .map(|b| b.trim())
        .filter(|b| !b.is_empty())
        .find(|b| {
            let needle = b.to_lowercase();
            app_l.contains(&needle) || title_l.contains(&needle)
        })
        .map(|b| b.to_string())
}

/// Shortcuts that always require confirmation, even with approval_mode=never.
pub fn is_dangerous_shortcut(key: &str, modifiers: &[String]) -> bool {
    let key = key.to_lowercase();
    let has = |m: &str| modifiers.iter().any(|x| x.eq_ignore_ascii_case(m));
    let command_like = has("meta") || has("cmd") || has("command") || has("win") || has("super");
    let ctrl = has("ctrl") || has("control");
    let alt = has("alt") || has("option");

    // Quit / force quit / logout / lock / task manager style combos.
    if command_like && matches!(key.as_str(), "q" | "w" | "tab") {
        return true;
    }
    if command_like && alt && matches!(key.as_str(), "escape" | "q") {
        return true;
    }
    if ctrl && alt && matches!(key.as_str(), "delete" | "del" | "backspace") {
        return true;
    }
    if command_like && matches!(key.as_str(), "power" | "lock") {
        return true;
    }
    // Typing into shells is not inherently dangerous; only the combos above
    // get the always-ask treatment.
    false
}

/// Human-readable one-line summary for the native approval dialog.
pub fn approval_summary(tool: &str, args: &serde_json::Value) -> String {
    let detail = match tool {
        "type_text" => {
            let text = args["text"].as_str().unwrap_or("");
            let preview: String = text.chars().take(80).collect();
            format!("type {:?}", preview)
        }
        "press_key" => {
            let key = args["key"].as_str().unwrap_or("?");
            let mods = args["modifiers"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join("+")
                })
                .unwrap_or_default();
            if mods.is_empty() {
                format!("press {key}")
            } else {
                format!("press {mods}+{key}")
            }
        }
        "mouse_click" => format!(
            "click {} at {},{}",
            args["button"].as_str().unwrap_or("left"),
            args["x"].as_i64().unwrap_or(-1),
            args["y"].as_i64().unwrap_or(-1)
        ),
        "mouse_drag" => "drag the mouse".to_string(),
        "mouse_scroll" => "scroll the mouse".to_string(),
        "write_clipboard" => "overwrite the clipboard".to_string(),
        other => other.replace('_', " "),
    };
    format!("Desktop Control wants to {detail}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_blocks_over_limit() {
        let mut r = RateLimiter::default();
        for _ in 0..3 {
            r.check(3).unwrap();
        }
        assert!(r.check(3).is_err());
        // limit 0 disables the check
        assert!(r.check(0).is_ok());
    }

    #[test]
    fn blocked_apps_match_case_insensitively() {
        let blocked = vec!["1Password".to_string(), "System Settings".to_string()];
        assert!(is_blocked(&blocked, "1password 8", "").is_some());
        assert!(is_blocked(&blocked, "Safari", "System Settings").is_some());
        assert!(is_blocked(&blocked, "Safari", "Apple").is_none());
        assert!(is_blocked(&[], "Safari", "Apple").is_none());
    }

    #[test]
    fn dangerous_shortcuts_are_flagged() {
        assert!(is_dangerous_shortcut("q", &["meta".into()]));
        assert!(is_dangerous_shortcut("Q", &["cmd".into()]));
        assert!(is_dangerous_shortcut("delete", &["ctrl".into(), "alt".into()]));
        assert!(!is_dangerous_shortcut("c", &["meta".into()]));
        assert!(!is_dangerous_shortcut("q", &[]));
    }
}
