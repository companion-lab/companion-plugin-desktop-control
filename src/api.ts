import type { PluginContext } from "@companion-lab/plugin";
import type { AuditEntry, PermissionStatus, Settings } from "./types";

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
  auditTail: (ctx: PluginContext, limit = 50) =>
    ctx.backend.call<{ entries: AuditEntry[] }>(
      "desktop-control.audit_tail",
      { limit },
    ),
  auditClear: (ctx: PluginContext) =>
    ctx.backend.call<{ cleared: boolean }>("desktop-control.audit_clear"),
};
