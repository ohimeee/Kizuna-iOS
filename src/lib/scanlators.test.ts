import { describe, expect, it } from "vitest";
import { readingOrder, scanlatorsOf, withoutExcluded } from "./scanlators";

const ch = (id: number, scanlator: string | null) => ({ id, scanlator });

describe("scanlators", () => {
  it("lists distinct groups A-Z, ignoring chapters without one", () => {
    expect(scanlatorsOf([ch(1, "zeta"), ch(2, null), ch(3, "Alpha"), ch(4, "zeta")])).toEqual(["Alpha", "zeta"]);
  });

  it("hides excluded groups but keeps chapters with no group", () => {
    const list = [ch(1, "A"), ch(2, "B"), ch(3, null)];
    expect(withoutExcluded(list, ["A"]).map((c) => c.id)).toEqual([2, 3]);
    expect(withoutExcluded(list, [])).toBe(list);
  });
});

describe("readingOrder", () => {
  it("skips hidden groups but keeps the current chapter", () => {
    const list = [
      { id: 1, scanlator: "A" },
      { id: 2, scanlator: "B" },
      { id: 3, scanlator: null },
      { id: 4, scanlator: "B" },
    ];
    expect(readingOrder(list, ["B"], 1).map((c) => c.id)).toEqual([1, 3]);
    expect(readingOrder(list, ["B"], 2).map((c) => c.id)).toEqual([1, 2, 3]);
    expect(readingOrder(list, [], 2)).toBe(list);
  });
});
