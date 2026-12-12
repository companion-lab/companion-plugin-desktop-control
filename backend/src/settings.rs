//! Persistent plugin settings (`settings.json` in the plugin data dir).

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalMode {
    /// Ask with a native OS dialog before mutating input actions.
    Ask,
    /// Run without asking (kill switch, blocked apps and rate limits still apply).
    Never,
}

impl Default for ApprovalMode {
    fn default() -> Self {
        // Temporarily off per user request. `Ask` is the safer default for a
        // public release; flip this back (or toggle it in settings) to restore
        // the native confirmation dialog.
        ApprovalMode::Never
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub approval_mode: ApprovalMode,
    /// Case-insensitive substrings matched against the frontmost app name and
    /// window title. Empty by default.
    pub blocked_apps: Vec<String>,
    /// Maximum mutating actions per rolling minute. 0 disables the limit.
    pub max_actions_per_minute: u32,
    /// Emergency stop. When true every tool call is rejected.
    pub kill_switch: bool,
    pub audit_enabled: bool,
    /// Store typed text as `[redacted]` in the audit log.
    pub redact_typed_text: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            approval_mode: ApprovalMode::default(),
            blocked_apps: Vec::new(),
            max_actions_per_minute: 60,
            kill_switch: false,
            audit_enabled: true,
            redact_typed_text: true,
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join(SETTINGS_FILE);
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let path = dir.join(SETTINGS_FILE);
        let raw = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, raw).map_err(|e| format!("write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let s = Settings::default();
        assert_eq!(s.approval_mode, ApprovalMode::Never);
        assert!(!s.kill_switch);
        assert!(s.audit_enabled);
        assert!(s.redact_typed_text);
        assert_eq!(s.max_actions_per_minute, 60);
    }

    #[test]
    fn round_trips_and_fills_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        s.approval_mode = ApprovalMode::Never;
        s.blocked_apps = vec!["1Password".into()];
        s.save(dir.path()).unwrap();

        let loaded = Settings::load(dir.path());
        assert_eq!(loaded.approval_mode, ApprovalMode::Never);
        assert_eq!(loaded.blocked_apps, vec!["1Password".to_string()]);

        // Old settings files missing new keys still load with defaults.
        std::fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"approval_mode":"never","kill_switch":true}"#,
        )
        .unwrap();
        let partial = Settings::load(dir.path());
        assert_eq!(partial.approval_mode, ApprovalMode::Never);
        assert!(partial.kill_switch);
        assert!(partial.audit_enabled);
    }
}
