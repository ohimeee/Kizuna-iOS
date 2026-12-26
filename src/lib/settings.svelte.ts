// App + reader settings, persisted in the SQLite settings table. Defaults mirror the Android
// app's preferences (NovelReaderPreferences.kt) so the reader feels the same out of the box.
import { api } from "./api";
import { isAndroid, isIOS } from "./platform";
import type { TapInvert, TapLayout } from "./reader/tapZones";
import { DEFAULT_CHAPTER_PREFS, type ChapterPrefs } from "./chapterPrefs";

export type ReaderTheme = "follow" | "light" | "sepia" | "mint" | "gray" | "black" | "custom";
export type TextAlign = "left" | "center" | "justify" | "right";
export type ReaderFont = "original" | "serif" | "sans" | "mono" | "lora" | "nunito" | "literata" | "bitter" | "atkinson" | "dyslexic" | `custom:${string}`;
export type ThemeMode = "system" | "light" | "dark";
export type MangaMode = "webtoon" | "paged-ltr" | "paged-rtl" | "paged-vertical";

export type LibrarySort =
  | "title" | "lastRead" | "unread" | "dateAdded" | "totalChapters"
  | "latestChapter" | "chapterFetch" | "lastUpdate" | "random";

export const defaults = {
  // App
  appTheme: "kizuna",
  themeMode: "system" as ThemeMode,
  pureBlack: false,
  libraryColumns: 0, // 0 = auto by width
  /** Library layout: Mihon's compact / comfortable / cover-only grids, or a list. */
  libraryDisplay: "compact" as "compact" | "comfortable" | "cover" | "list",
  /** Date format (format.ts DATE_FORMATS; "" = system), clock ("" / "12" / "24"), and
   *  "Today" / "Yesterday" instead of recent dates. */
  dateFormat: "" as string,
  timeFormat: "" as string,
  relativeTimestamps: true,
  librarySort: "title" as LibrarySort,
  librarySortDesc: false,
  /** Each library category keeps its own sort (libraryCategorySorts, keyed by category id). */
  libraryPerCategorySort: false,
  libraryCategorySorts: {} as Record<string, { sort: LibrarySort; desc: boolean }>,
  /** Category for titles added to the library: -2 = always ask, -1 = none (Default), else an id. */
  defaultCategory: -2,
  /** Chapter list options per title (details page sheet) and the "Set as default" choice. */
  chapterPrefsBySeries: {} as Record<string, ChapterPrefs>,
  chapterPrefsDefault: { ...DEFAULT_CHAPTER_PREFS } as ChapterPrefs,
  /** Readers' next / previous chapter passes over chapters already read, chapters the title's
   *  chapter-list filters hide, and other releases of the same chapter number. */
  readerSkipRead: false,
  readerSkipFiltered: true,
  readerSkipDuplicates: false,
  libraryUnreadOnly: false,
  /** Library filters (Mihon's started / bookmarked / completed), each "only these" when on. */
  libraryStartedOnly: false,
  libraryBookmarkedOnly: false,
  libraryCompletedOnly: false,
  /** The "Random" sort's order; picking Random again draws a new one. */
  librarySeed: 1,
  /** Updates tab filters, each "only these" when on. */
  updatesUnreadOnly: false,
  updatesDownloadedOnly: false,
  updatesStartedOnly: false,
  updatesBookmarkedOnly: false,
  /** More → Downloaded only (Android): the library shows only titles with downloaded chapters. */
  libraryDownloadedOnly: false,
  showUnreadBadge: true,
  /** Mint badge with the number of downloaded chapters. */
  showDownloadBadge: true,
  /** A play button on library covers that opens the next unread chapter (Mihon's, off by default). */
  showContinueButton: false,
  /** The first-run onboarding was finished or skipped. */
  onboarded: false,
  libraryKind: "all" as "all" | "novel" | "manga",
  /** Check the library for new chapters every N hours (0 = off): Android in the background, others
   *  while the app is open (autoLibraryUpdate.svelte.ts). */
  libraryUpdateHours: 24,
  /** Android: the background update waits for Wi-Fi / for the phone to be charging. */
  updateOnlyWifi: false,
  updateOnlyCharging: false,
  /** Every update also refreshes covers and details (slower; off like Mihon's default). */
  updateRefreshDetails: false,
  /** Library updates leave out completed titles, titles with unread chapters, unstarted titles. */
  updateSkipCompleted: false,
  updateSkipUnread: false,
  updateSkipUnstarted: false,
  /** Skip titles whose next chapter isn't expected yet (Mihon's "Predict next release time"). */
  updateSkipNotDue: false,
  /** Days between checks the user set for a title (title id -> days); the rest are estimated. */
  fetchIntervalBySeries: {} as Record<string, number>,
  /** Categories whose titles sit out a full library update. */
  updateExcludeCategories: [] as number[],
  /** Download new chapters found by a library update (Android: also in the background). */
  autoDownloadNew: false,
  /** Only titles in these categories (empty = all). */
  autoDownloadCategories: [] as number[],
  /** Download ahead while reading: the next N unread chapters of a library title (0 = off). */
  downloadAhead: 0,
  /** Delete a chapter's download once it's read (readers: when you leave it); bookmarks stay. */
  deleteAfterRead: false,
  /** Android: downloads wait while the phone is on mobile data. */
  downloadOnlyWifi: false,
  /** Chapters from this many sources download at once (one chapter per source), and this many
   *  pages of a manga chapter at once. 1..5. */
  // Android starts at the fastest, like Mihon; iPhone, which only downloads while the app is open,
  // in between (downloads.rs `parallel_setting` has the same defaults).
  downloadParallelSources: isAndroid ? 5 : isIOS ? 3 : 1,
  downloadParallelPages: isAndroid ? 5 : isIOS ? 3 : 1,
  /** Save each downloaded manga chapter as one .cbz file instead of a folder of images. */
  downloadAsCbz: isAndroid, // on by default like Mihon; downloads.rs has the same default

  /** Automatic backups (More -> Data): every N hours (0 = off), keeping the newest few. */
  autoBackupHours: 24, // daily; android_bg.rs has the same default
  autoBackupKeep: 5,
  /** A count of unread updates on the Updates tab. */
  showUpdatesBadge: true,
  /** Android: App lock (fingerprint / screen lock) and how long the app may sit in the
   *  background before it locks again (minutes; 0 = every time). */
  appLock: false,
  appLockAfter: 1,
  /** Android: block screenshots / screen recording and blank the app in Recents. */
  secureScreen: false,
  /** Android: the background update's notification gives counts only, no titles. */
  hideNotificationContent: false,
  /** More -> Data and storage: info lines (page changes, background job summaries) in the app
   *  log too, not just errors (src-tauri/src/applog.rs reads it as well). */
  verboseLogging: false,

  /** Browse: sources pinned to the top of the list (novel source ids and manga source ids). */
  pinnedSources: [] as string[],
  /** Sources removed from Browse's "Sources to install" list. */
  dismissedSources: [] as string[],
  /** Browse: leave titles already in the library out of source listings. */
  browseHideInLibrary: false,
  /** DNS over HTTPS provider ("" = the system's DNS); src-tauri/src/doh.rs. */
  dohProvider: "" as "" | "cloudflare" | "google" | "adguard",

  // Manga
  mangaRepos: [] as string[],
  mangaShowNsfw: false,
  /** Languages of sources and extensions to show; null = Mihon's default (all, English, device). */
  mangaLanguages: null as string[] | null,
  /** The default reading mode; a series picked in the reader keeps its own (mangaModeBySeries). */
  mangaReaderMode: "webtoon" as MangaMode,
  /** Per-series reading mode by novel id (Mihon's per-series viewer). */
  mangaModeBySeries: {} as Record<string, MangaMode>,
  /** Scanlators hidden from a title's chapter list, by novel id. */
  excludedScanlators: {} as Record<string, string[]>,
  /** "screen", "stretch" and "smart" are paged-only; the webtoon strip shows them as "width".
   *  Smart: a two-page spread (wider than tall) fills the height and pans; other pages fit the screen. */
  mangaFit: "width" as "width" | "height" | "original" | "screen" | "stretch" | "smart",
  /** Paged: hide plain white / black margins around pages. */
  mangaCropBorders: false,
  /** Paged modes: wide pages (spreads) as they are, split into two pages, or rotated to fit. */
  mangaWidePages: "normal" as "normal" | "split" | "rotate",
  /** Paged: which side of a page wider than the screen shows first (auto = the side reading starts from). */
  mangaZoomStart: "auto" as "auto" | "left" | "right" | "center",
  mangaPageGap: false,
  /** Tap zones (Mihon's navigation layouts), per reading style; the defaults are the old fixed ones. */
  mangaTapPaged: "rightLeft" as TapLayout,
  mangaTapWebtoon: "off" as TapLayout,
  mangaTapInvert: "none" as TapInvert,
  /** Manga reader colours: page background, a dimming layer (0-80 %), grayscale, inverted pages. */
  mangaBackground: "black" as "black" | "gray" | "white",
  /** The white space around and between a page's panels: as drawn, or dark (src-tauri panels.rs).
   *  The reader's own choice, never tied to the app's theme. */
  mangaPanels: "light" as "light" | "dark",
  mangaDim: 0,
  mangaGrayscale: false,
  /** E-ink: flash the screen on each paged page turn to clear ghosting (100 ms per colour). */
  mangaFlash: "off" as "off" | "black" | "white" | "whiteblack",
  mangaInvert: false,
  /** Colour filter: a tinted layer over the pages (colour, 0-100 % strength, CSS blend mode). */
  mangaColorFilter: false,
  mangaFilterColor: "#ff9800",
  mangaFilterAlpha: 30,
  mangaFilterBlend: "normal" as "normal" | "multiply" | "screen" | "overlay" | "lighten" | "darken",
  mangaMaxWidth: 900,
  /** Android: the manga reader's orientation lock. */
  mangaOrientation: "free" as "free" | "portrait" | "landscape",
  /** Android: volume keys turn pages in both readers (down = next, like Mihon). */
  volumeKeys: false,
  volumeKeysInverted: false,

  // Reader (NovelReaderPreferences)
  fontSize: 16,
  lineSpacing: 1.4,
  contentPadding: 16,
  readerTheme: "follow" as ReaderTheme,
  /** The "custom" reader theme's colours ("#rrggbb"); empty until it's first picked. */
  readerCustomBg: "",
  readerCustomFg: "",
  textAlign: "left" as TextAlign,
  fontFamily: "original" as ReaderFont,
  /** Desktop only: max width of the text column in px (phones are always full width). */
  columnWidth: 760,
  fullscreen: false,
  /** Incognito: reading saves no history, progress or read marks (like Android). */
  incognito: false,
  showBatteryAndTime: true,
  showVerticalSeekbar: true,
  removeExtraSpacing: false,
  bionicReading: false,
  autoScroll: false,
  autoScrollSpeed: 5,
};

export type Settings = typeof defaults;

export const READER_LIMITS = {
  fontSize: [10, 32],
  lineSpacing: [1.0, 2.6],
  contentPadding: [0, 32],
  autoScrollSpeed: [1, 10],
  columnWidth: [480, 1400],
} as const;

/** Same colors as Android's NovelReaderTheme enum. */
export const READER_THEMES: Record<Exclude<ReaderTheme, "follow" | "custom">, { bg: string; fg: string }> = {
  light: { bg: "#ffffff", fg: "#1a1a1a" },
  sepia: { bg: "#f4ecd8", fg: "#5b4636" },
  mint: { bg: "#e0ede4", fg: "#203a2c" },
  gray: { bg: "#2b2b2b", fg: "#e0e0e0" },
  black: { bg: "#000000", fg: "#d0d0d0" },
};

/** The page and text colours to read with. */
export function readerColours(v: Pick<Settings, "readerTheme" | "readerCustomBg" | "readerCustomFg">): { bg: string; fg: string } {
  if (v.readerTheme === "follow") return { bg: "var(--background)", fg: "var(--on-background)" };
  if (v.readerTheme !== "custom") return READER_THEMES[v.readerTheme];
  return { bg: v.readerCustomBg || READER_THEMES.sepia.bg, fg: v.readerCustomFg || READER_THEMES.sepia.fg };
}

class SettingsStore {
  values = $state<Settings>({ ...defaults });
  loaded = $state(false);

  async load() {
    const stored = await api.settingsGet();
    const merged: Record<string, unknown> = { ...defaults };
    for (const [k, v] of Object.entries(stored)) {
      if (k in defaults && v !== null && typeof v === typeof (defaults as Record<string, unknown>)[k]) merged[k] = v;
    }
    this.values = merged as Settings;
    this.loaded = true;
  }

  set<K extends keyof Settings>(key: K, value: Settings[K]) {
    this.values[key] = value;
    api.settingsSet(key, value).catch((e) => console.error("saving setting", key, e));
  }
}

export const settings = new SettingsStore();
