import { useCallback, useEffect, useState } from "react";
import type { CSSProperties } from "react";
import type { PluginContext } from "@companion-lab/plugin";
import { api } from "./api";
import type { AuditEntry, PermissionStatus, Settings } from "./types";

const row: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 12,
  padding: "10px 0",
  borderBottom: "1px solid rgba(127,127,127,0.18)",
};

const label: CSSProperties = { display: "flex", flexDirection: "column", gap: 2 };
const hint: CSSProperties = { opacity: 0.65, fontSize: 12 };
const chip: CSSProperties = {
  display: "inline-flex",
  alignItems: "center",
  gap: 6,
  padding: "3px 8px",
  borderRadius: 999,
  background: "rgba(127,127,127,0.15)",
  fontSize: 12,
};
const h2: CSSProperties = { fontSize: 14, fontWeight: 600, margin: "22px 0 6px" };

function Toggle({
  checked,
  onChange,
  disabled,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <input
      type="checkbox"
      checked={checked}
      disabled={disabled}
      onChange={(e) => onChange(e.target.checked)}
    />
  );
}

export function SettingsTab({ ctx }: { ctx: PluginContext }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [permissions, setPermissions] = useState<PermissionStatus | null>(null);
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [blockedDraft, setBlockedDraft] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const refreshAudit = useCallback(async () => {
    try {
      const { entries } = await api.auditTail(ctx, 50);
      setEntries(entries);
    } catch (e) {
      setError(String(e));
    }
  }, [ctx]);

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const [s, p] = await Promise.all([
          api.getSettings(ctx),
          api.permissions(ctx),
        ]);
        if (!alive) return;
        setSettings(s);
        setPermissions(p);
        await refreshAudit();
      } catch (e) {
        if (alive) setError(String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [ctx, refreshAudit]);

  async function patch(next: Partial<Settings>) {
    if (!settings) return;
    setBusy(true);
    setError("");
    try {
      setSettings(await api.setSettings(ctx, next));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function requestPermission(kind: "screen" | "accessibility") {
    setBusy(true);
    try {
      setPermissions(
        kind === "screen"
          ? await api.requestScreen(ctx)
          : await api.requestAccessibility(ctx),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  if (!settings) {
    return (
      <div style={{ padding: 8 }}>
        {error ? <p style={{ color: "crimson" }}>{error}</p> : <p>Loading Desktop Control…</p>}
      </div>
    );
  }

  return (
    <div style={{ padding: "4px 8px 24px" }}>
      <h2 style={h2}>Permissions</h2>
      <div style={row}>
        <div style={label}>
          <span>Screen Recording</span>
          <span style={hint}>Needed for screenshots and OCR.</span>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <strong>{permissions?.screen_recording ? "Granted" : "Missing"}</strong>
          {!permissions?.screen_recording && (
            <button disabled={busy} onClick={() => requestPermission("screen")}>
              Request
            </button>
          )}
        </div>
      </div>
      <div style={row}>
        <div style={label}>
          <span>Accessibility</span>
          <span style={hint}>Needed for input control and the accessibility tree.</span>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <strong>{permissions?.accessibility ? "Granted" : "Missing"}</strong>
          {!permissions?.accessibility && (
            <button disabled={busy} onClick={() => requestPermission("accessibility")}>
              Request
            </button>
          )}
        </div>
      </div>

      <h2 style={h2}>Safety</h2>
      <div style={row}>
        <div style={label}>
          <span>Kill switch</span>
          <span style={hint}>Rejects every action while enabled.</span>
        </div>
        <Toggle
          checked={settings.kill_switch}
          onChange={async (next) => {
            const result = await api.setKillSwitch(ctx, next);
            setSettings({ ...settings, kill_switch: result.kill_switch });
          }}
        />
      </div>
      <div style={row}>
        <div style={label}>
          <span>Ask before acting</span>
          <span style={hint}>Show a native confirmation dialog for clicks, typing and shortcuts.</span>
        </div>
        <select
          value={settings.approval_mode}
          onChange={(e) =>
            patch({ approval_mode: e.target.value as Settings["approval_mode"] })
          }
        >
          <option value="ask">Ask</option>
          <option value="never">Never ask</option>
        </select>
      </div>
      <div style={row}>
        <div style={label}>
          <span>Rate limit</span>
          <span style={hint}>Maximum actions per rolling minute (0 = unlimited).</span>
        </div>
        <input
          type="number"
          min={0}
          max={600}
          value={settings.max_actions_per_minute}
          style={{ width: 90 }}
          onChange={(e) =>
            patch({ max_actions_per_minute: Number(e.target.value) || 0 })
          }
        />
      </div>
      <div style={row}>
        <div style={label}>
          <span>Audit log</span>
          <span style={hint}>Record every tool call in the plugin data directory.</span>
        </div>
        <Toggle
          checked={settings.audit_enabled}
          onChange={(next) => patch({ audit_enabled: next })}
        />
      </div>
      <div style={row}>
        <div style={label}>
          <span>Redact typed text</span>
          <span style={hint}>Store typed text and clipboard writes as [redacted] in the audit log.</span>
        </div>
        <Toggle
          checked={settings.redact_typed_text}
          onChange={(next) => patch({ redact_typed_text: next })}
        />
      </div>

      <h2 style={h2}>Blocked apps</h2>
      <p style={hint}>
        Matching apps or window titles are refused before any action. Case-insensitive
        substrings.
      </p>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", margin: "8px 0" }}>
        {settings.blocked_apps.length === 0 && <span style={hint}>None</span>}
        {settings.blocked_apps.map((app) => (
          <span key={app} style={chip}>
            {app}
            <button
              style={{ border: "none", background: "none", cursor: "pointer" }}
              onClick={() =>
                patch({ blocked_apps: settings.blocked_apps.filter((a) => a !== app) })
              }
            >
              ×
            </button>
          </span>
        ))}
      </div>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const value = blockedDraft.trim();
          if (!value) return;
          patch({ blocked_apps: [...settings.blocked_apps, value] });
          setBlockedDraft("");
        }}
        style={{ display: "flex", gap: 8 }}
      >
        <input
          value={blockedDraft}
          placeholder="e.g. 1Password"
          onChange={(e) => setBlockedDraft(e.target.value)}
          style={{ flex: 1 }}
        />
        <button type="submit" disabled={busy}>
          Block
        </button>
      </form>

      <h2 style={h2}>Recent activity</h2>
      <div style={{ display: "flex", gap: 8, marginBottom: 8 }}>
        <button onClick={refreshAudit}>Refresh</button>
        <button
          onClick={async () => {
            await api.auditClear(ctx);
            setEntries([]);
          }}
        >
          Clear
        </button>
      </div>
      <div style={{ maxHeight: 260, overflow: "auto", fontSize: 12 }}>
        {entries.length === 0 && <p style={hint}>No entries yet.</p>}
        {entries
          .slice()
          .reverse()
          .map((entry, i) => (
            <div
              key={`${entry.ts ?? ""}-${i}`}
              style={{
                padding: "6px 0",
                borderBottom: "1px solid rgba(127,127,127,0.12)",
              }}
            >
              <code>{entry.tool}</code>{" "}
              <span style={{ opacity: 0.7 }}>{entry.outcome}</span>
              {entry.error ? (
                <span style={{ color: "crimson" }}> — {entry.error}</span>
              ) : null}
              <div style={{ opacity: 0.5 }}>{entry.ts}</div>
            </div>
          ))}
      </div>

      {error && <p style={{ color: "crimson", marginTop: 12 }}>{error}</p>}
    </div>
  );
}
