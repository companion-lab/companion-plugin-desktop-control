import type { PluginContext } from "@companion-lab/plugin";
import type {
  AuditEntry,
  DisplayInfo,
  MouseActionResult,
  OcrImageResult,
  PermissionStatus,
  Settings,
} from "./types";

export const api = {
  getSettings: (ctx: PluginContext) =>
    ctx.backend.call<Settings>("desktop-control.get_settings"),
  setSettings: (ctx: PluginContext, patch: Partial<Settings>) =>
    ctx.backend.call<Settings>("desktop-control.set_settings", patch),
  setKillSwitch: (ctx: PluginContext, enabled: boolean) =>
    ctx.backend.call<{ kill_switch: boolean }>("desktop-control.kill_switch", {
      enabled,
    }),
  permissions: (ctx: PluginContext) =>
    ctx.backend.call<PermissionStatus>("desktop-control.permission_status"),
  requestScreen: (ctx: PluginContext) =>
    ctx.backend.call<PermissionStatus>("desktop-control.request_screen"),
  requestAccessibility: (ctx: PluginContext) =>
    ctx.backend.call<PermissionStatus>(
      "desktop-control.request_accessibility",
    ),
  ocrImage: (
    ctx: PluginContext,
    payload: {
      image_base64: string;
      query?: string;
      display_id?: number;
    },
  ) => ctx.backend.call<OcrImageResult>("desktop-control.ocr_image", payload),
  listDisplays: (ctx: PluginContext) =>
    ctx.backend.call<{ displays: DisplayInfo[] }>("tool", {
      name: "list_displays",
      args: {},
    }),
  moveMouse: (
    ctx: PluginContext,
    payload: {
      nx: number;
      ny: number;
      display_id?: number;
      duration_ms?: number;
    },
  ) =>
    ctx.backend.call<MouseActionResult>("tool", {
      name: "mouse_move",
      args: payload,
    }),
  clickMouse: (
    ctx: PluginContext,
    payload: {
      nx: number;
      ny: number;
      display_id?: number;
      clicks?: number;
    },
  ) =>
    ctx.backend.call<MouseActionResult>("tool", {
      name: "mouse_click",
      args: { button: "left", clicks: 1, ...payload },
    }),
  auditTail: (ctx: PluginContext, limit = 50) =>
    ctx.backend.call<{ entries: AuditEntry[] }>(
      "desktop-control.audit_tail",
      { limit },
    ),
  auditClear: (ctx: PluginContext) =>
    ctx.backend.call<{ cleared: boolean }>("desktop-control.audit_clear"),
};
