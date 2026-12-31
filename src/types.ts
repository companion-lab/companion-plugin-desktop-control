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

export interface DisplayInfo {
  id: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scale_factor: number;
  primary: boolean;
}

export interface OcrImageMatch {
  text: string;
  bbox_px: [number, number, number, number];
  center_px: [number, number];
  nx: number;
  ny: number;
}

export interface OcrImageResult {
  image_size: [number, number];
  display_id?: number | null;
  matches: OcrImageMatch[];
}

export interface MouseActionResult {
  moved_to?: [number, number] | null;
  at?: [number, number] | null;
  clicked?: string;
  clicks?: number;
  cursor_x?: number | null;
  cursor_y?: number | null;
  frontmost_app?: string;
  frontmost_window?: string;
}

export interface AuditEntry {
  ts?: string;
  tool?: string;
  outcome?: string;
  error?: string;
  args?: unknown;
}
