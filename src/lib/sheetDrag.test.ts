import { describe, expect, it } from "vitest";
import { closesSheet } from "./sheetDrag";

describe("closesSheet", () => {
  it("closes past a quarter of the height", () => {
    expect(closesSheet(90, 400, 0)).toBe(false);
    expect(closesSheet(110, 400, 0)).toBe(true);
  });

  it("closes on a flick down, however short", () => {
    expect(closesSheet(20, 400, 1600)).toBe(true);
  });

  it("stays when the finger was moving back up, or never moved the sheet", () => {
    expect(closesSheet(200, 400, -500)).toBe(false);
    expect(closesSheet(0, 400, 2000)).toBe(false);
  });
});
