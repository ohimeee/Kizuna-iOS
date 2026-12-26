import { describe, expect, it } from "vitest";
import { bySeries, groupQueue, moveGroup, moveSeriesToTop, moveToBottom, moveToTop, reversed } from "./queueOrder";

const q = [
  { chapterId: 1, novelId: 10, novelTitle: "Zeta" },
  { chapterId: 2, novelId: 20, novelTitle: "alpha" },
  { chapterId: 3, novelId: 10, novelTitle: "Zeta" },
  { chapterId: 4, novelId: 20, novelTitle: "alpha" },
];

describe("queue by title", () => {
  const item = (chapterId: number, novelId: number) => ({ chapterId, novelId, chapterName: `c${chapterId}`, novelTitle: `t${novelId}` });
  // Title 1 is downloading chapter 1 with more to come, title 3 its last one.
  const groups = groupQueue([item(1, 1), item(9, 3)], [item(5, 2), item(2, 1), item(6, 2), item(3, 1)]);
  it("groups chapters under their title in download order", () => {
    expect(groups.map((g) => [g.title, g.active.map((q) => q.chapterId), g.queued.map((q) => q.chapterId)])).toEqual([
      ["t3", [9], []],
      ["t2", [], [5, 6]],
      ["t1", [1], [2, 3]],
    ]);
  });
  it("moves a whole title", () => {
    expect(moveGroup(groups, 2, 0)).toEqual([2, 3, 5, 6]);
    expect(moveGroup(groups, 0, 2)).toEqual([5, 6, 2, 3]);
  });
});

describe("queue order", () => {
  it("moves one chapter to either end", () => {
    expect(moveToTop(q, 3)).toEqual([3, 1, 2, 4]);
    expect(moveToBottom(q, 1)).toEqual([2, 3, 4, 1]);
  });
  it("moves a whole series to the top, keeping its order", () => {
    expect(moveSeriesToTop(q, 4)).toEqual([2, 4, 1, 3]);
  });
  it("reverses and groups by series A-Z", () => {
    expect(reversed(q)).toEqual([4, 3, 2, 1]);
    expect(bySeries(q)).toEqual([2, 4, 1, 3]);
  });
});
