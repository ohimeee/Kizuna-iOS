// Library sorting and filtering, kept out of the page so it can be tested.
import type { LibraryItem } from "./api";
import type { LibrarySort } from "./settings.svelte";

export interface LibraryFilters {
  unread?: boolean;
  downloaded?: boolean;
  started?: boolean;
  bookmarked?: boolean;
  completed?: boolean;
}

/** Sources say "Completed", "Finished", "Publishing finished"... */
export const isCompleted = (status: string | null | undefined) => !!status && /complete|finished/i.test(status);

export function filterLibrary(list: LibraryItem[], f: LibraryFilters): LibraryItem[] {
  return list.filter(
    (i) =>
      (!f.unread || i.unread > 0) &&
      (!f.downloaded || i.downloaded > 0) &&
      (!f.started || i.total - i.unread > 0 || i.lastRead > 0) &&
      (!f.bookmarked || i.bookmarked > 0) &&
      (!f.completed || isCompleted(i.status)),
  );
}

/** A stable pseudo-random number per title for one seed (the Random sort). */
function shuffleKey(id: number, seed: number): number {
  let h = (id ^ Math.imul(seed, 0x9e3779b1)) >>> 0;
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b) >>> 0;
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35) >>> 0;
  return (h ^ (h >>> 16)) >>> 0;
}

const compareTitles = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base", numeric: true });

/** The first comparison loads the language's sorting rules (~10 ms on a phone): done while the
 *  library is still on its way. */
export const warmSort = () => void compareTitles("a", "b");

/**
 * Ascending is the natural first click: A-Z, most recent first for dates, most for counts
 * (as before). `desc` flips it. Ties fall back to the title.
 */
export function sortLibrary(list: LibraryItem[], key: LibrarySort, desc: boolean, seed = 1): LibraryItem[] {
  const byTitle = (a: LibraryItem, b: LibraryItem) => compareTitles(a.title, b.title);
  const cmp: Record<LibrarySort, (a: LibraryItem, b: LibraryItem) => number> = {
    title: () => 0,
    lastRead: (a, b) => b.lastRead - a.lastRead,
    unread: (a, b) => b.unread - a.unread,
    totalChapters: (a, b) => b.total - a.total,
    dateAdded: (a, b) => b.dateAdded - a.dateAdded,
    latestChapter: (a, b) => b.latestUpload - a.latestUpload,
    chapterFetch: (a, b) => b.latestFetch - a.latestFetch,
    lastUpdate: (a, b) => b.lastUpdate - a.lastUpdate,
    random: (a, b) => shuffleKey(a.id, seed) - shuffleKey(b.id, seed),
  };
  const sorted = [...list].sort((a, b) => cmp[key](a, b) || byTitle(a, b));
  return desc && key !== "random" ? sorted.reverse() : sorted;
}

/** A title as the duplicate check compares it: case, accents' composed form and spacing ignored. */
const titleKey = (t: string) => t.normalize("NFKC").toLowerCase().replace(/\s+/g, " ").trim();

/** Library entries of the same kind with the same title as `n` (Mihon's "possible duplicate"). */
export function libraryDuplicates(list: LibraryItem[], n: { id: number; title: string; kind: string }): LibraryItem[] {
  const key = titleKey(n.title);
  return key ? list.filter((x) => x.id !== n.id && x.kind === n.kind && x.favorite && titleKey(x.title) === key) : [];
}
