import { describe, expect, it } from "vitest";
import { itemAt } from "./keepPlace";

describe("itemAt", () => {
  const bottoms = [100, 300, 350, 900];
  const at = (y: number) => itemAt(bottoms.length, (i) => bottoms[i], y);
  it("finds the item under a line", () => {
    expect([at(0), at(99), at(100), at(320), at(600)]).toEqual([0, 0, 1, 2, 3]);
  });
  it("past the end is the last one, before the start the first", () => {
    expect(at(5000)).toBe(3);
    expect(at(-40)).toBe(0);
  });
});
