import { api } from "$lib/api";

/**
 * Novel chapter text, shared by opening a chapter and fetching the next one ahead, so a chapter
 * that was fetched in the background (or is still being fetched) shows without a second request.
 * Failures aren't kept: the next try asks the site again.
 */
const MAX = 4;
const cache = new Map<number, Promise<string>>();

export function chapterText(id: number): Promise<string> {
  const hit = cache.get(id);
  if (hit) {
    // Most recently used goes last, so the oldest is the one dropped.
    cache.delete(id);
    cache.set(id, hit);
    return hit;
  }
  const p = api.chapterContent(id);
  cache.set(id, p);
  p.catch(() => {
    if (cache.get(id) === p) cache.delete(id);
  });
  while (cache.size > MAX) cache.delete(cache.keys().next().value!);
  return p;
}

/** Starts fetching a chapter's text without waiting for it (errors are dropped). */
export function prefetchChapterText(id: number) {
  chapterText(id).catch(() => {});
}
