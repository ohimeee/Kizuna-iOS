import { describe, expect, it } from "vitest";
import type { LibraryItem } from "./api";
import { filterLibrary, isCompleted, libraryDuplicates, sortLibrary } from "./librarySort";

const item = (id: number, title: string, o: Partial<LibraryItem> = {}): LibraryItem => ({
  id, title, sourceId: "s", url: `/${id}`, cover: null, author: null, description: null, genres: [], status: null,
  favorite: true, initialized: true, dateAdded: 0, lastUpdate: 0, kind: "manga",
  unread: 0, total: 0, lastRead: 0, categoryIds: [], downloaded: 0, latestUpload: 0, latestFetch: 0, bookmarked: 0,
  ...o,
}) as LibraryItem;

const a = item(1, "Alpha", { total: 10, unread: 10, latestUpload: 300, latestFetch: 50, lastUpdate: 7, status: "Ongoing" });
const b = item(2, "beta", { total: 5, unread: 2, bookmarked: 1, latestUpload: 100, latestFetch: 90, lastUpdate: 9, status: "Completed" });
const c = item(3, "Gamma 2", { total: 3, unread: 3, lastRead: 5, latestUpload: 200, latestFetch: 10, lastUpdate: 8, status: "Publishing finished" });
const d = item(4, "Gamma 10", { total: 0, unread: 0 });
const all = [a, b, c, d];
const titles = (l: LibraryItem[]) => l.map((i) => i.title);

describe("sortLibrary", () => {
  it("sorts titles case-insensitively with numbers in order", () => {
    expect(titles(sortLibrary(all, "title", false))).toEqual(["Alpha", "beta", "Gamma 2", "Gamma 10"]);
    expect(titles(sortLibrary(all, "title", true))).toEqual(["Gamma 10", "Gamma 2", "beta", "Alpha"]);
  });
  it("puts the newest first for the date sorts", () => {
    expect(titles(sortLibrary(all, "latestChapter", false))).toEqual(["Alpha", "Gamma 2", "beta", "Gamma 10"]);
    expect(titles(sortLibrary(all, "chapterFetch", false))).toEqual(["beta", "Alpha", "Gamma 2", "Gamma 10"]);
    expect(titles(sortLibrary(all, "lastUpdate", false))).toEqual(["beta", "Gamma 2", "Alpha", "Gamma 10"]);
  });
  it("shuffles the same way for one seed and differently for another", () => {
    const many = Array.from({ length: 30 }, (_, i) => item(i + 1, `T${i}`));
    const one = titles(sortLibrary(many, "random", false, 1));
    expect(titles(sortLibrary(many, "random", true, 1))).toEqual(one); // no direction
    expect(titles(sortLibrary(many, "random", false, 2))).not.toEqual(one);
    expect([...one].sort()).toEqual(titles(many).sort());
  });
});

describe("filterLibrary", () => {
  it("keeps only what each filter asks for", () => {
    expect(titles(filterLibrary(all, { started: true }))).toEqual(["beta", "Gamma 2"]);
    expect(titles(filterLibrary(all, { bookmarked: true }))).toEqual(["beta"]);
    expect(titles(filterLibrary(all, { completed: true }))).toEqual(["beta", "Gamma 2"]);
    expect(titles(filterLibrary(all, { unread: true, completed: true }))).toEqual(["beta", "Gamma 2"]);
    expect(filterLibrary(all, {})).toHaveLength(4);
  });
  it("reads the completed statuses sources use", () => {
    expect(isCompleted("COMPLETED")).toBe(true);
    expect(isCompleted("Ongoing")).toBe(false);
    expect(isCompleted(null)).toBe(false);
  });
});

describe("libraryDuplicates", () => {
  it("matches the same title of the same kind, ignoring case and spacing", () => {
    const list = [item(1, "Solo  Leveling"), item(2, "solo leveling", { kind: "novel" }), item(3, "Solo Leveling 2"), item(4, "SOLO LEVELING", { favorite: false })];
    expect(libraryDuplicates(list, { id: 9, title: " solo leveling", kind: "manga" }).map((i) => i.id)).toEqual([1]);
    expect(libraryDuplicates(list, { id: 1, title: "Solo Leveling", kind: "manga" })).toEqual([]);
  });
});
