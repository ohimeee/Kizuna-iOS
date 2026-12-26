// In-chapter text search for the novel reader. Port of the Android reader's search
// (NovelReaderScreen.kt, modelled on LNReader's reader searchbar): matches are found in the
// *rendered* text of each paragraph (paragraphText), so offsets line up with what is drawn.

/** Below this length a query matches so much that highlighting it is noise. */
export const MIN_SEARCH_LENGTH = 3;
/** Cap on hits; the counter shows "+" when reached. */
export const MAX_SEARCH_MATCHES = 500;
export const SEARCH_DEBOUNCE_MS = 300;

export type SearchMatch = { paragraph: number; offset: number; length: number };

const SPECIAL_CHARACTER = /[^\p{L}\p{N}\s]/u;

/** Punctuation-only queries (`"`, `—`) are allowed even when shorter than the minimum. */
export function isSearchable(query: string): boolean {
  return query.length >= MIN_SEARCH_LENGTH || (query.length > 0 && SPECIAL_CHARACTER.test(query));
}

function escapeRegex(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Case-insensitive hits, overlapping ones included (like Kotlin's indexOf(offset + 1)). */
export function findMatches(paragraphs: string[], query: string): SearchMatch[] {
  const out: SearchMatch[] = [];
  if (!query) return out;
  const re = new RegExp(escapeRegex(query), "giu");
  for (let p = 0; p < paragraphs.length; p++) {
    const text = paragraphs[p];
    re.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(text))) {
      out.push({ paragraph: p, offset: m.index, length: m[0].length });
      if (out.length >= MAX_SEARCH_MATCHES) return out;
      re.lastIndex = m.index + 1;
    }
  }
  return out;
}

export type Highlight = { start: number; end: number; active: boolean };

/** Highlights for one paragraph: every hit in it, with `activeOffset` marked as the current one. */
export function paragraphHighlights(matches: SearchMatch[], paragraph: number, activeOffset: number | null): Highlight[] {
  const out: Highlight[] = [];
  for (const m of matches) {
    if (m.paragraph === paragraph) out.push({ start: m.offset, end: m.offset + m.length, active: m.offset === activeOffset });
  }
  return out;
}
