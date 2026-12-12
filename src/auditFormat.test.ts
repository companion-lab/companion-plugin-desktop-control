import { describe, expect, it } from "vitest";
import { auditLine } from "./auditFormat";

describe("auditLine", () => {
  it("formats successful entries", () => {
    expect(auditLine({ tool: "screenshot", outcome: "ok" })).toBe(
      "screenshot (ok)",
    );
  });

  it("includes the error when present", () => {
    expect(
      auditLine({ tool: "mouse_click", outcome: "error", error: "blocked" }),
    ).toBe("mouse_click (error): blocked");
  });

  it("falls back for malformed entries", () => {
    expect(auditLine({})).toBe("unknown (?)");
  });
});
