import { expect, it } from "vitest";
import { inOrder } from "./inOrder";

it("a call waits for the one before, also when that one fails", async () => {
  const done: string[] = [];
  const call = (name: string, ms: number, fails = false) => () =>
    new Promise<string>((resolve, reject) =>
      setTimeout(() => {
        done.push(name);
        if (fails) reject(new Error(name));
        else resolve(name);
      }, ms)
    );
  const slow = inOrder(call("slow", 20));
  const bad = inOrder(call("bad", 10, true));
  const quick = inOrder(call("quick", 0));
  await expect(bad).rejects.toThrow("bad");
  expect(await slow).toBe("slow");
  expect(await quick).toBe("quick");
  expect(done).toEqual(["slow", "bad", "quick"]);
});
