// A title's chapter list options (details page sheet), like Mihon's: filters that are off, "only"
// or "exclude", a sort, and whether rows show the source's name or "Chapter N". Saved per title;
// "Set as default" makes them the choice for titles that have none of their own.

export type TriState = "off" | "only" | "exclude";
export type ChapterSort = "source" | "number" | "upload";

export interface ChapterPrefs {
  unread: TriState;
  downloaded: TriState;
  bookmarked: TriState;
  sort: ChapterSort;
  /** Newest first. */
  desc: boolean;
  display: "name" | "number";
}

export const DEFAULT_CHAPTER_PREFS: ChapterPrefs = {
  unread: "off",
  downloaded: "off",
  bookmarked: "off",
  sort: "source",
  desc: false,
  display: "name",
};

export const nextTri = (t: TriState): TriState => (t === "off" ? "only" : t === "only" ? "exclude" : "off");

type Row = { id: number; read: boolean; bookmark: boolean; chapterNumber: number; dateUpload: number };

const passes = (t: TriState, has: boolean) => t === "off" || (t === "only" ? has : !has);

/** Whether the filters hide one chapter (the readers' "skip filtered chapters"). */
export function hiddenByPrefs(c: { id: number; read: boolean; bookmark: boolean }, p: ChapterPrefs, downloaded: ReadonlySet<number>): boolean {
  return !(passes(p.unread, !c.read) && passes(p.bookmarked, c.bookmark) && passes(p.downloaded, downloaded.has(c.id)));
}

/** The prefs in force for a title: its own, else the saved default. */
export function prefsFor(bySeries: Record<string, ChapterPrefs>, fallback: Partial<ChapterPrefs>, novelId: number): ChapterPrefs {
  return bySeries[String(novelId)] || { ...DEFAULT_CHAPTER_PREFS, ...fallback };
}

/** The rows to show. `chapters` comes in reading order (source order, oldest first). */
export function applyChapterPrefs<T extends Row>(chapters: T[], p: ChapterPrefs, downloaded: ReadonlySet<number>): T[] {
  let list = chapters.filter(
    (c) => passes(p.unread, !c.read) && passes(p.bookmarked, c.bookmark) && passes(p.downloaded, downloaded.has(c.id)),
  );
  if (p.sort === "number") {
    // Chapters without a number keep their place relative to each other (stable sort).
    list = [...list].sort((a, b) => (a.chapterNumber >= 0 && b.chapterNumber >= 0 ? a.chapterNumber - b.chapterNumber : 0));
  } else if (p.sort === "upload") {
    list = [...list].sort((a, b) => (a.dateUpload > 0 && b.dateUpload > 0 ? a.dateUpload - b.dateUpload : 0));
  }
  return p.desc ? [...list].reverse() : list;
}

/** "Chapter 12" / "Chapter 12.5" for the number display; the name when there's no number. */
export function chapterLabel(c: { name: string; chapterNumber: number }, display: ChapterPrefs["display"]): string {
  if (display !== "number" || c.chapterNumber < 0) return c.name;
  return `Chapter ${Number.isInteger(c.chapterNumber) ? c.chapterNumber : +c.chapterNumber.toFixed(2)}`;
}

export const anyFilter = (p: ChapterPrefs) => p.unread !== "off" || p.downloaded !== "off" || p.bookmarked !== "off";
