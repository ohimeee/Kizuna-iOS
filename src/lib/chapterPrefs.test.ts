import { describe, expect, it } from "vitest";
import { applyChapterPrefs, chapterLabel, DEFAULT_CHAPTER_PREFS as D, nextTri } from "./chapterPrefs";

const ch = (id: number, o: Partial<{ read: boolean; bookmark: boolean; chapterNumber: number; dateUpload: number }> = {}) => ({
  id,
  name: `c${id}`,
  read: false,
  bookmark: false,
  chapterNumber: id,
  dateUpload: id * 10,
  ...o,
});

describe("applyChapterPrefs", () => {
  const list = [ch(1, { read: true }), ch(2, { bookmark: true }), ch(3), ch(4, { read: true, bookmark: true })];
  const ids = (l: { id: number }[]) => l.map((c) => c.id);
  it("filters only / exclude", () => {
    expect(ids(applyChapterPrefs(list, { ...D, unread: "only" }, new Set()))).toEqual([2, 3]);
    expect(ids(applyChapterPrefs(list, { ...D, unread: "exclude" }, new Set()))).toEqual([1, 4]);
    expect(ids(applyChapterPrefs(list, { ...D, bookmarked: "only", unread: "only" }, new Set()))).toEqual([2]);
    expect(ids(applyChapterPrefs(list, { ...D, downloaded: "only" }, new Set([3])))).toEqual([3]);
    expect(ids(applyChapterPrefs(list, { ...D, downloaded: "exclude" }, new Set([3])))).toEqual([1, 2, 4]);
  });
  it("sorts by number and upload date, keeping unnumbered rows in place", () => {
    const l = [ch(1, { chapterNumber: 3 }), ch(2, { chapterNumber: 1 }), ch(3, { chapterNumber: 2, dateUpload: 5 })];
    expect(ids(applyChapterPrefs(l, { ...D, sort: "number" }, new Set()))).toEqual([2, 3, 1]);
    expect(ids(applyChapterPrefs(l, { ...D, sort: "upload" }, new Set()))).toEqual([3, 1, 2]);
    expect(ids(applyChapterPrefs(l, { ...D, desc: true }, new Set()))).toEqual([3, 2, 1]);
  });
});

describe("chapterLabel", () => {
  it("shows the number when asked and known", () => {
    expect(chapterLabel({ name: "The Fall", chapterNumber: 12 }, "number")).toBe("Chapter 12");
    expect(chapterLabel({ name: "Extra", chapterNumber: 12.5 }, "number")).toBe("Chapter 12.5");
    expect(chapterLabel({ name: "Prologue", chapterNumber: -1 }, "number")).toBe("Prologue");
    expect(chapterLabel({ name: "The Fall", chapterNumber: 12 }, "name")).toBe("The Fall");
  });
  it("cycles tri-states", () => {
    expect([nextTri("off"), nextTri("only"), nextTri("exclude")]).toEqual(["only", "exclude", "off"]);
  });
});
