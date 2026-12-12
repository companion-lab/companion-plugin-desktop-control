//! Append-only JSONL audit log in the plugin data dir.

use serde::Serialize;
use std::io::Write;
use std::path::Path;

pub const AUDIT_FILE: &str = "audit.jsonl";

#[derive(Debug, Serialize)]
pub struct AuditEntry<'a> {
    pub ts: String,
    pub tool: &'a str,
    pub args: serde_json::Value,
    pub outcome: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'a str>,
}

pub fn append(
    dir: &Path,
    enabled: bool,
    tool: &str,
    args: serde_json::Value,
    outcome: &str,
    error: Option<&str>,
) {
    if !enabled {
        return;
    }
    let entry = AuditEntry {
        ts: chrono::Utc::now().to_rfc3339(),
        tool,
        args,
        outcome,
        error,
    };
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    let path = dir.join(AUDIT_FILE);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Last `limit` entries, newest last. Malformed lines are skipped.
pub fn tail(dir: &Path, limit: usize) -> Vec<serde_json::Value> {
    let path = dir.join(AUDIT_FILE);
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut lines: Vec<serde_json::Value> = raw
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    if lines.len() > limit {
        lines.drain(0..lines.len() - limit);
    }
    lines
}

pub fn clear(dir: &Path) -> Result<(), String> {
    let path = dir.join(AUDIT_FILE);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("clear audit log: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_and_tails() {
        let dir = tempfile::tempdir().unwrap();
        append(dir.path(), true, "mouse_click", serde_json::json!({"x": 1}), "ok", None);
        append(dir.path(), true, "type_text", serde_json::json!({"text": "[redacted]"}), "denied", Some("blocked app"));
        append(dir.path(), false, "ignored", serde_json::json!({}), "ok", None);
        let entries = tail(dir.path(), 10);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1]["outcome"], "denied");
        clear(dir.path()).unwrap();
        assert!(tail(dir.path(), 10).is_empty());
    }
}
