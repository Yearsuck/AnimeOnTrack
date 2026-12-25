import { expect, it } from "vitest";
import { toggled } from "./useSelection";

it("a card comes in, and goes out the second time", () => {
  const one = toggled(new Map(), 1, "a");
  const two = toggled(one, 2, "b");
  expect([...two]).toEqual([[1, "a"], [2, "b"]]);
  expect([...toggled(two, 1, "a")]).toEqual([[2, "b"]]);
  expect([...one]).toEqual([[1, "a"]]);
});
