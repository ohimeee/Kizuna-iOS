// Pinned sources (Browse): pinned ones are listed first, under their own header, like Mihon.
import { settings } from "./settings.svelte";

/** Splits a source list into pinned and the rest, each keeping the list's order. */
export function splitPinned<T extends { id: string }>(list: T[], pinned: readonly string[]): { pinned: T[]; rest: T[] } {
  if (!pinned.length) return { pinned: [], rest: list };
  const set = new Set(pinned);
  return { pinned: list.filter((s) => set.has(s.id)), rest: list.filter((s) => !set.has(s.id)) };
}

export function isPinned(id: string): boolean {
  return settings.values.pinnedSources.includes(id);
}

export function togglePin(id: string) {
  const list = settings.values.pinnedSources;
  settings.set("pinnedSources", list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);
}
