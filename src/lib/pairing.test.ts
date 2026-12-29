import { describe, expect, it } from "vitest";
import { codeDigits, pairingReason, spacedCode } from "./pairing";

describe("pairing", () => {
  it("reads a code however it was typed", () => {
    expect(codeDigits(" 123 456 ")).toBe("123456");
    expect(codeDigits("12a3-4567")).toBe("123456");
    expect(codeDigits("")).toBe("");
  });

  it("writes a code in two groups, also half typed", () => {
    expect(spacedCode("012345")).toBe("012 345");
    expect(spacedCode("012")).toBe("012");
  });

  it("has words for the errors of the pairing only", () => {
    expect(pairingReason("pair:wrong-code")).toBe("pair.wrongCode");
    expect(pairingReason("database lock poisoned")).toBeNull();
  });
});
