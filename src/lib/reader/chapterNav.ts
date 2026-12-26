// Next / previous chapter for the readers, like Mihon's "skip" options: chapters already read,
// chapters hidden by the title's chapter-list filters, and duplicates (another release of the
// same chapter number, e.g. from a second group) can be passed over. The transition card also
// warns when chapter numbers jump (chapters missing between this one and the next).

export interface SkipRules {
  skipRead: boolean;
  skipFiltered: boolean;
  skipDuplicates: boolean;
}

type Row = { id: number; read: boolean; chapterNumber: number };

/** The chapter to go to from `currentId`, stepping `dir` (+1 next, -1 previous) through `order`
 *  (reading order). `hidden` says which chapters the title's filters hide. When the rules pass
 *  over every remaining chapter, the plain neighbour is used, so re-reading never dead-ends. */
export function neighbour<T extends Row>(
  order: T[],
  currentId: number,
  dir: 1 | -1,
  rules: SkipRules,
  hidden: (c: T) => boolean = () => false,
): T | null {
  const i = order.findIndex((c) => c.id === currentId);
  if (i < 0) return null;
  const plain = order[i + dir] ?? null;
  const cur = order[i];
  for (let j = i + dir; j >= 0 && j < order.length; j += dir) {
    const c = order[j];
    if (rules.skipRead && c.read) continue;
    if (rules.skipFiltered && hidden(c)) continue;
    if (rules.skipDuplicates && cur.chapterNumber >= 0 && c.chapterNumber === cur.chapterNumber) continue;
    return c;
  }
  return plain;
}

/** How many whole chapters are missing between `from` and `to` (by chapter number; 0 when either
 *  has no number or they're in order). */
export function missingBetween(from: { chapterNumber: number }, to: { chapterNumber: number }): number {
  if (from.chapterNumber < 0 || to.chapterNumber < 0) return 0;
  const a = Math.floor(Math.min(from.chapterNumber, to.chapterNumber));
  const b = Math.floor(Math.max(from.chapterNumber, to.chapterNumber));
  return Math.max(0, b - a - 1);
}

/** "Download ahead while reading": the next `n` unread chapters after `currentId` in reading
 *  order that aren't downloaded, queued or locked. */
export function aheadToDownload<T extends Row & { locked?: boolean }>(
  order: T[],
  currentId: number,
  n: number,
  have: (id: number) => boolean,
): number[] {
  const i = order.findIndex((c) => c.id === currentId);
  if (i < 0 || n <= 0) return [];
  return order
    .slice(i + 1)
    .filter((c) => !c.read && !c.locked)
    .slice(0, n)
    .filter((c) => !have(c.id))
    .map((c) => c.id);
}
