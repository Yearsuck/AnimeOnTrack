import { describe, expect, it } from "vitest";
import { BACKUP_ERROR_KEY, formatBackupTime } from "./backupText";

describe("backupText", () => {
  it("shows the date as people read it, not as it is stored", () => {
    const shown = formatBackupTime("2026-12-31T10:00:00+00:00", "es");
    expect(shown).not.toContain("T");
    expect(shown).toContain("2026");
  });

  it("keeps a value it cannot read", () => {
    expect(formatBackupTime("never", "en")).toBe("never");
  });

  it("names the action that failed", () => {
    expect(new Set(Object.values(BACKUP_ERROR_KEY)).size).toBe(Object.keys(BACKUP_ERROR_KEY).length);
  });
});
