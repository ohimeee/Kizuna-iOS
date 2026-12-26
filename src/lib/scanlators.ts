// Scanlator (translation group) filter for a title's chapter list, like Mihon's: groups you
// uncheck are hidden from the list and skipped by Continue. Chapters with no group always show.

/** The distinct groups of a chapter list, A-Z. */
export function scanlatorsOf(chapters: { scanlator?: string | null }[]): string[] {
  const set = new Set<string>();
  for (const c of chapters) if (c.scanlator) set.add(c.scanlator);
  return [...set].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" }));
}

/** Chapters left after hiding the `excluded` groups. */
export function withoutExcluded<T extends { scanlator?: string | null }>(chapters: T[], excluded: readonly string[]): T[] {
  if (!excluded.length) return chapters;
  const hide = new Set(excluded);
  return chapters.filter((c) => !c.scanlator || !hide.has(c.scanlator));
}

/** The reader's chapter order: hidden groups are skipped by next / previous, but the chapter
 *  being read always stays in (it may have been opened from History or Updates). */
export function readingOrder<T extends { id: number; scanlator?: string | null }>(chapters: T[], excluded: readonly string[], currentId: number): T[] {
  if (!excluded.length) return chapters;
  const hide = new Set(excluded);
  return chapters.filter((c) => c.id === currentId || !c.scanlator || !hide.has(c.scanlator));
}
