import { describe, expect, it } from "vitest";
import { runCatalogMaintenance, type MaintenanceSteps } from "./catalogMaintenance";

/** Steps that only record the order they ran in; `failing` ones reject. */
function recorder(failing: (keyof MaintenanceSteps)[] = []) {
  const calls: string[] = [];
  const step = (name: keyof MaintenanceSteps) => async () => {
    calls.push(name);
    if (failing.includes(name)) throw new Error(name);
  };
  const steps: MaintenanceSteps = {
    syncCatalog: step("syncCatalog"),
    backfill: step("backfill"),
    link: step("link"),
    refreshStatus: step("refreshStatus"),
    linkViaAnilist: step("linkViaAnilist"),
  };
  return { calls, steps };
}

describe("runCatalogMaintenance", () => {
  it("reloads the lists after each linking step, when the catalog covers reach the series", async () => {
    const { calls, steps } = recorder();
    await runCatalogMaintenance(steps, () => void calls.push("linked"));
    expect(calls).toEqual(["syncCatalog", "backfill", "link", "linked", "refreshStatus", "linkViaAnilist", "linked"]);
  });

  it("still links and reloads when an earlier step fails", async () => {
    const { calls, steps } = recorder(["syncCatalog", "backfill", "link"]);
    await runCatalogMaintenance(steps, () => void calls.push("linked"));
    expect(calls).toEqual(["syncCatalog", "backfill", "link", "linked", "refreshStatus", "linkViaAnilist", "linked"]);
  });
});
