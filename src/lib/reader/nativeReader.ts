// Android's native manga reader (ReaderActivity; src-tauri/src/native_reader.rs). The chapter order
// is worked out here, with the web reader's own next / previous rules, and handed over as a list.
import { invoke } from "@tauri-apps/api/core";
import { api, type Chapter } from "$lib/api";
import { missingBetween, neighbour, type SkipRules } from "./chapterNav";
import { relativeDay } from "$lib/format";
import { webUrl } from "$lib/webUrl";
import { dayKey } from "$lib/stats";
import type { settings } from "$lib/settings.svelte";

type Settings = typeof settings.values;
export type NativeMode = Settings["mangaReaderMode"];

/** The settings the reader uses; it saves changes to them under the same names. */
const READER_SETTINGS = [
  "mangaReaderMode", "mangaModeBySeries", "mangaFit", "mangaZoomStart", "mangaWidePages", "mangaCropBorders",
  "mangaTapWebtoon", "mangaTapPaged", "mangaTapInvert", "mangaBackground", "mangaPageGap", "mangaMaxWidth",
  "mangaDim", "mangaGrayscale", "mangaInvert", "mangaFlash", "mangaColorFilter", "mangaFilterColor",
  "mangaFilterAlpha", "mangaFilterBlend", "mangaOrientation", "volumeKeys", "volumeKeysInverted",
  "readerSkipRead", "readerSkipFiltered", "readerSkipDuplicates",
] as const satisfies readonly (keyof Settings)[];

type Row = { id: number; read: boolean; chapterNumber: number };

/** The chapters reached from `currentId` by going next and previous over and over, in order, and
 *  where the current one is among them. */
export function chapterTrail<T extends Row>(order: T[], currentId: number, rules: SkipRules, hidden: (c: T) => boolean): { trail: T[]; start: number } {
  const current = order.find((c) => c.id === currentId);
  if (!current) return { trail: [], start: 0 };
  // Each way looks only at what's left that way, so a long title doesn't search it all every step.
  const walk = (list: T[], dir: 1 | -1) => {
    const out: T[] = [];
    let rest = list;
    for (;;) {
      const at = dir > 0 ? rest[0] : rest[rest.length - 1];
      const n = at && neighbour(rest, at.id, dir, rules, hidden);
      if (!n) return out;
      out.push(n);
      const i = rest.indexOf(n);
      rest = dir > 0 ? rest.slice(i) : rest.slice(0, i + 1);
    }
  };
  const i = order.indexOf(current);
  const before = walk(order.slice(0, i + 1), -1).reverse();
  return { trail: [...before, current, ...walk(order.slice(i), 1)], start: before.length };
}

export function nativeSession(
  title: string,
  chapter: Chapter,
  order: Chapter[],
  rules: SkipRules,
  hidden: (c: Chapter) => boolean,
  s: Settings,
  mode: NativeMode,
  { baseUrl, favorite }: { baseUrl: string | null; favorite: boolean },
) {
  const { trail, start } = chapterTrail(order, chapter.id, rules, hidden);
  const list = trail.length ? trail : [chapter];
  return {
    title,
    novelId: chapter.novelId,
    start,
    chapters: list.map((c, i) => ({ id: c.id, name: c.name, missing: list[i + 1] ? missingBetween(c, list[i + 1]) : 0 })),
    /** Every chapter in reading order, for the chapter list (`chapters` leaves out the skipped ones). */
    all: order.map((c) => ({
      id: c.id, name: c.name, url: webUrl(c.url, baseUrl), read: c.read, bookmark: c.bookmark, locked: !!c.locked,
      date: c.dateUpload ? relativeDay(c.dateUpload) : "",
    })),
    downloadAhead: favorite ? s.downloadAhead : 0,
    incognito: s.incognito,
    secure: s.secureScreen,
    /** Minutes in the background before the app lock applies; -1 = app lock off. */
    lockAfterMinutes: s.appLock ? s.appLockAfter : -1,
    mode,
    settings: Object.fromEntries(READER_SETTINGS.map((k) => [k, s[k]])),
  };
}

export interface NativeReaderResult {
  /** "reopen": a change there needs the chapter order worked out again. */
  reason: "back" | "locked" | "cleared" | "reopen";
  /** The chapter that was open last, or the one to open. */
  chapterId: number;
  /** Every chapter opened. */
  visited: number[];
  /** Reading time, for the statistics. */
  seconds: number;
}

const THEME_ROLES = [
  "primary", "on-primary", "primary-container", "on-primary-container", "inverse-primary", "secondary-container",
  "on-secondary-container", "surface", "on-surface", "on-surface-variant", "surface-container", "surface-container-high",
  "surface-container-highest", "outline", "outline-variant",
];

/** Opens the native reader; resolves when it closes. */
export async function openNativeReader(session: ReturnType<typeof nativeSession>): Promise<NativeReaderResult> {
  // The theme as applyTheme() wrote it, so the reader's bars and sheets match the app.
  const root = document.documentElement;
  const theme = Object.fromEntries(THEME_ROLES.map((r) => [r, root.style.getPropertyValue(`--${r}`).trim()]));
  const result = await invoke<NativeReaderResult>("native_reader_open", { session: { ...session, theme, dark: root.dataset.dark === "true" } });
  // usage.svelte.ts only counts while the page is in front.
  if (!session.incognito && result.seconds > 0) api.usageAdd(dayKey(new Date()), 0, result.seconds, 0).catch(() => {});
  return result;
}
