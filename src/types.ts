export type ApprovalMode = "ask" | "never";

export interface Settings {
  approval_mode: ApprovalMode;
  blocked_apps: string[];
  max_actions_per_minute: number;
  kill_switch: boolean;
  audit_enabled: boolean;
  redact_typed_text: boolean;
}

export interface PermissionStatus {
  screen_recording: boolean;
  accessibility: boolean;
}

export interface AuditEntry {
  ts?: string;
  tool?: string;
  outcome?: string;
  error?: string;
  args?: unknown;
}
