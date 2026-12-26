import { describe, expect, it } from "vitest";
import { chapterTrail } from "./nativeReader";
import type { SkipRules } from "./chapterNav";

const ch = (id: number, chapterNumber: number, read = false) => ({ id, chapterNumber, read });
const none: SkipRules = { skipRead: false, skipFiltered: false, skipDuplicates: false };
const ids = (t: { trail: { id: number }[] }) => t.trail.map((c) => c.id);

describe("chapterTrail", () => {
  const order = [ch(1, 1, true), ch(2, 2), ch(3, 2), ch(4, 3, true), ch(5, 4)];

  it("is the whole order with no rules", () => {
    const t = chapterTrail(order, 3, none, () => false);
    expect(ids(t)).toEqual([1, 2, 3, 4, 5]);
    expect(t.start).toBe(2);
  });

  it("leaves out what next and previous would skip", () => {
    expect(ids(chapterTrail(order, 2, { ...none, skipDuplicates: true }, () => false))).toEqual([1, 2, 4, 5]);
    expect(ids(chapterTrail(order, 1, { ...none, skipFiltered: true }, (c) => c.id === 2))).toEqual([1, 3, 4, 5]);
    const t = chapterTrail(order, 3, { ...none, skipRead: true }, () => false);
    // Nothing unread before 2, so the plain neighbour (1) is used, as `neighbour` does.
    expect(ids(t)).toEqual([1, 2, 3, 5]);
    expect(t.start).toBe(2);
  });

  it("handles the ends and an unknown chapter", () => {
    expect(chapterTrail(order, 1, none, () => false).start).toBe(0);
    expect(ids(chapterTrail([ch(9, 1)], 9, none, () => false))).toEqual([9]);
    expect(ids(chapterTrail(order, 99, none, () => false))).toEqual([]);
  });
});
