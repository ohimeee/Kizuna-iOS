import { describe, expect, it } from "vitest";
import { contrast, hexToHsv, hsvToHex, isHex } from "./colour";

describe("colour", () => {
  it("converts both ways", () => {
    for (const hex of ["#000000", "#ffffff", "#f4ecd8", "#5b4636", "#ff0000", "#00ff00", "#0000ff", "#ff00fe", "#2b2b2b"]) {
      expect(hsvToHex(hexToHsv(hex))).toBe(hex);
    }
    expect(hexToHsv("#00ff00")).toEqual({ h: 120, s: 1, v: 1 });
    expect(hsvToHex({ h: 360, s: 1, v: 1 })).toBe("#ff0000"); // the slider's right end
  });

  it("knows a full hex colour", () => {
    expect(isHex("#F4ecd8")).toBe(true);
    expect(isHex("#fff")).toBe(false);
    expect(isHex("")).toBe(false);
  });

  it("measures contrast", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21);
    expect(contrast("#777777", "#777777")).toBe(1);
    expect(contrast("#f4ecd8", "#5b4636")).toBeGreaterThan(4.5);
  });
});
