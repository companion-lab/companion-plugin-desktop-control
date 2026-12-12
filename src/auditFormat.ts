import type { AuditEntry } from "./types";

/** One-line summary used in the settings activity list. */
export function auditLine(entry: AuditEntry): string {
  const tool = entry.tool ?? "unknown";
  const outcome = entry.outcome ?? "?";
  return entry.error ? `${tool} (${outcome}): ${entry.error}` : `${tool} (${outcome})`;
}
