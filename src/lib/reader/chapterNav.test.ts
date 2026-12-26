import { describe, expect, it } from "vitest";
import { aheadToDownload, missingBetween, neighbour, type SkipRules } from "./chapterNav";

const ch = (id: number, chapterNumber: number, read = false) => ({ id, chapterNumber, read });
const none: SkipRules = { skipRead: false, skipFiltered: false, skipDuplicates: false };

describe("neighbour", () => {
  const order = [ch(1, 1, true), ch(2, 2), ch(3, 2), ch(4, 3, true), ch(5, 4)];

  it("steps to the plain neighbour with no rules", () => {
    expect(neighbour(order, 2, 1, none)?.id).toBe(3);
    expect(neighbour(order, 2, -1, none)?.id).toBe(1);
    expect(neighbour(order, 5, 1, none)).toBeNull();
    expect(neighbour(order, 1, -1, none)).toBeNull();
    expect(neighbour(order, 99, 1, none)).toBeNull();
  });

  it("skips read chapters", () => {
    expect(neighbour(order, 3, 1, { ...none, skipRead: true })?.id).toBe(5);
  });

  it("skips another release of the same chapter number", () => {
    expect(neighbour(order, 2, 1, { ...none, skipDuplicates: true })?.id).toBe(4);
    expect(neighbour(order, 3, -1, { ...none, skipDuplicates: true })?.id).toBe(1);
    // Chapters without a number are never duplicates of each other.
    const unnumbered = [ch(1, -1), ch(2, -1)];
    expect(neighbour(unnumbered, 1, 1, { ...none, skipDuplicates: true })?.id).toBe(2);
  });

  it("skips chapters the title's filters hide", () => {
    expect(neighbour(order, 2, 1, { ...none, skipFiltered: true }, (c) => c.id === 3)?.id).toBe(4);
  });

  it("falls back to the plain neighbour when every later chapter is skipped", () => {
    const allRead = [ch(1, 1, true), ch(2, 2, true), ch(3, 3, true)];
    expect(neighbour(allRead, 1, 1, { ...none, skipRead: true })?.id).toBe(2);
  });
});

describe("missingBetween", () => {
  it("counts whole chapters skipped over", () => {
    expect(missingBetween({ chapterNumber: 3 }, { chapterNumber: 4 })).toBe(0);
    expect(missingBetween({ chapterNumber: 3 }, { chapterNumber: 7 })).toBe(3);
    expect(missingBetween({ chapterNumber: 7 }, { chapterNumber: 3 })).toBe(3);
    expect(missingBetween({ chapterNumber: 3 }, { chapterNumber: 3.5 })).toBe(0);
    expect(missingBetween({ chapterNumber: -1 }, { chapterNumber: 9 })).toBe(0);
  });
});

describe("aheadToDownload", () => {
  const order = [ch(1, 1), ch(2, 2, true), ch(3, 3), ch(4, 4), ch(5, 5)];
  it("takes the next unread chapters that still need downloading", () => {
    expect(aheadToDownload(order, 1, 2, () => false)).toEqual([3, 4]);
    expect(aheadToDownload(order, 1, 2, (id) => id === 3)).toEqual([4]);
    expect(aheadToDownload(order, 5, 3, () => false)).toEqual([]);
    expect(aheadToDownload(order, 1, 0, () => false)).toEqual([]);
  });
});
