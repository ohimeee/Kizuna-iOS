// Fake Tauri backend for previewing the UI in a plain browser (Playwright WebKit with an iPhone
// profile: `npm run preview:ios`). Only loaded when VITE_MOCK_IPC is set; never in real builds.
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Chapter, LibraryItem, NovelView } from "$lib/api";

const day = 86_400_000;
const now = Date.now();

// Covers are inline SVGs so the preview works offline.
const cover = (hue: number, label: string) =>
  `data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 300"><rect width="200" height="300" fill="hsl(${hue} 55% 55%)"/><text x="100" y="160" font-size="28" text-anchor="middle" fill="white" font-family="sans-serif">${label}</text></svg>`,
  )}`;

const titles = [
  "Lord of the Mysteries",
  "Omniscient Reader",
  "The Beginning After the End",
  "Shadow Slave",
  "Reverend Insanity",
  "Solo Leveling",
  "Release That Witch",
  "Overgeared",
  "Trash of the Count's Family",
];

const library: LibraryItem[] = titles.map((title, i) => ({
  id: i + 1,
  sourceId: "royalroad",
  url: `/novel/${i + 1}`,
  title,
  cover: cover((i * 40) % 360, title.split(" ")[0]),
  author: "Author",
  description: "A preview novel used by the mock backend.",
  genres: ["Fantasy", "Action"],
  status: "Ongoing",
  favorite: true,
  initialized: true,
  dateAdded: now - i * day,
  lastUpdate: now - i * day,
  kind: i % 4 === 3 ? "manga" : "novel",
  unread: (i * 7) % 23,
  total: 120 + i * 10,
  lastRead: now - i * 3_600_000,
  categoryIds: [],
  downloaded: i % 3 === 0 ? 10 : 0,
  latestUpload: Date.now() - i * 3_600_000,
  latestFetch: Date.now() - i * 1_800_000,
  bookmarked: i % 4 === 0 ? 1 : 0,
}));

// Preview scripts can preset settings (e.g. the manga reading mode) with window.__mockSettings.
const settings: Record<string, unknown> = {
  onboarded: true,
  ...((globalThis as { __mockSettings?: Record<string, unknown> }).__mockSettings ?? {}),
};

const sources = ["Royal Road", "Scribble Hub", "Novel Updates", "Wattpad", "MangaDex", "WEBTOON"].map((name, i) => ({
  id: name.toLowerCase().replace(/\W+/g, ""),
  pluginId: name.toLowerCase().replace(/\W+/g, ""),
  name,
  lang: "en",
  baseUrl: "https://example.com",
  version: "1.0." + i,
  supportsLatest: true,
  filters: [],
  iconUrl: null,
  file: `${name}.js`,
  kind: i >= 4 ? "manga" : "novel",
  error: null,
}));

// Chapter ids are novelId * 1000 + n.
const chapters = (novelId: number): Chapter[] =>
  Array.from({ length: 40 }, (_, i) => ({
    id: novelId * 1000 + i + 1,
    novelId,
    url: `/c/${i + 1}`,
    name: `Chapter ${i + 1}: ${["The Beginning", "Crimson Moon", "A Quiet Town", "Old Friends", "The Gate"][i % 5]}`,
    chapterNumber: i + 1,
    dateUpload: now - (40 - i) * day,
    sourceOrder: i,
    read: i < 12,
    bookmark: i === 3,
    locked: false,
    lastParagraph: 0,
    progress: i < 12 ? 1 : 0,
    dateFetch: now,
  }));

const novelView = (id: number): NovelView => {
  const novel = library.find((n) => n.id === id) ?? library[0];
  return { novel, chapters: chapters(novel.id), categoryIds: [], source: null, downloaded: [], sourceName: "Royal Road", lastReadChapterId: novel.id * 1000 + 21 };
};

const paragraphs = Array.from(
  { length: 30 },
  (_, i) =>
    `<p>${i === 0 ? "Klein woke to the sound of rain against the window. " : ""}The lamp flickered as the wind found its way through the gaps in the old frame, and for a moment the room seemed to lean toward the dark. He counted his breaths, one, two, three, and waited for the feeling to pass. Paragraph ${i + 1}.</p>`,
).join("");

const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
  settings_get: () => settings,
  settings_set: (a) => {
    settings[a.key as string] = a.value;
  },
  library_list: () => library,
  novel_get: (a) => novelView(a.id as number),
  novel_refresh: (a) => novelView(a.id as number),
  novel_migrate: () => ({ read: 12, bookmarks: 1, history: 3 }),
  open_url: (a) => (String(a.url).includes("example.com") ? 1 : null),
  image_cache_size: () => 23_400_000,
  image_cache_clear: () => null,
  database_clear_unlisted: () => 42,
  chapter_get: (a) => {
    const id = a.id as number;
    return chapters(Math.floor(id / 1000)).find((c) => c.id === id);
  },
  chapter_content: () => paragraphs,
  categories_list: () => [],
  history_list: () => [],
  updates_list: () => [],
  sources_installed: () => sources,
  sources_index: () => [
    { id: "mangadex", name: "MangaDex", lang: "en", version: "1.1.0", fileUrl: "", iconUrl: null, kind: "manga" },
    { id: "mangabat", name: "Mangabat", lang: "en", version: "1.0.0", fileUrl: "", iconUrl: null, kind: "manga", nsfw: true },
    { id: "mangadistrict", name: "Manga District", lang: "en", version: "1.2.0", fileUrl: "", iconUrl: null, kind: "manga", nsfw: true },
    { id: "webtoons", name: "WEBTOON", lang: "en", version: "1.0.0", fileUrl: "", iconUrl: null, kind: "manga" },
  ],
  source_browse: () => ({
    novels: library.map((n) => ({ id: n.id, title: n.title, url: n.url, cover: n.cover, favorite: n.id % 2 === 0 })),
    hasNextPage: false,
  }),
  downloads_state: () => ({ active: [], queue: [], paused: false }),
  downloads_size: () => 0,
  downloads_location: () => ({ path: "/preview/downloads", isDefault: true }),
  library_stats: () => ({
    novels: library.filter((n) => n.kind === "novel").length,
    manga: library.filter((n) => n.kind === "manga").length,
    chaptersRead: 342,
    unread: 87,
    downloaded: 30,
    bookmarked: 4,
    finished: 2,
    // a few chapters on most of the last 120 days
    activity: Array.from({ length: 400 }, (_, i) => now - Math.floor((i * 7919) % 120) * day - (i % 5) * 3_600_000),
    topTitles: library.slice(0, 5).map((n, i) => ({ id: n.id, title: n.title, cover: n.cover, kind: n.kind, read: 90 - i * 15 })),
    topSources: [{ sourceId: "royalroad", kind: "novel", titles: 6 }, { sourceId: "scribblehub", kind: "novel", titles: 3 }],
    topGenres: [{ name: "Fantasy", titles: 9 }, { name: "Action", titles: 7 }, { name: "Romance", titles: 2 }],
  }),
  usage_get: () => {
    const days = Array.from({ length: 14 }, (_, i) => {
      const d = new Date(now - (13 - i) * day);
      const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      return { day: key, novel: ((i * 37) % 60) * 60, manga: ((i * 13) % 20) * 60, other: 300 + i * 30 };
    });
    return { days, total: 90 * 3600, firstDay: days[0].day };
  },
  usage_add: () => null,
  manga_sources_cached: () => ({}),
  manga_engine_status: () => ({ installed: true, running: true, java: "", jar: "", version: 1, latest: 1, downloadSize: 0, dev: false }),
  manga_repo_list: () => ({ extensions: [], errors: [] }),
  manga_extensions: () => [
    { pkgName: "eu.kanade.tachiyomi.extension.en.aquamanga", name: "Aqua Manga", versionName: "1.6.81", versionCode: 81, lang: "en", nsfw: false,
      signatureHash: "9add655a78e96c4ec7a53ef89dccb557cb5d767489fac5e785d671a5a75d4da2", trusted: true, error: null,
      sources: [{ id: "1", name: "Aqua Manga", lang: "en", supportsLatest: true, baseUrl: "https://aquamanga.org", pkgName: "x" }] },
    { pkgName: "eu.kanade.tachiyomi.extension.en.mangakatana", name: "MangaKatana (EN)", versionName: "1.5.3", versionCode: 3, lang: "en", nsfw: false,
      signatureHash: "7f3c1b90e2d4a6c8b0e1f2a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7", trusted: false, error: null, sources: [] },
    { pkgName: "eu.kanade.tachiyomi.extension.en.oldsite", name: "Old Site", versionName: "1.3.12", versionCode: 12, lang: "en", nsfw: false,
      signatureHash: null, trusted: true, error: "Extension lib 1.3 is not supported (only 1.4 to 1.6)", sources: [] },
  ],
  // kimg:// URLs don't load in a plain browser; preview scripts swap them for placeholders
  manga_pages: () => Array.from({ length: 8 }, (_, i) => ({ index: i, image: null, pageUrl: `/p/${i}`, local: null })),
  manga_page_save: () => "Photos",
  manga_page_share: () => null,
  updates_unread_count: () => 12,
  sources_missing: () => [],
  reader_fonts_list: () => [],
  reader_font_read: () => fetch("/fonts/lora.ttf").then((r) => r.arrayBuffer()),
  backup_create: () => ({ entries: 9, chapters: 900, categories: 1, skipped: 0, saved: true }),
  cover_load: () => null,
  web_page_address: () => null,
  web_page_open: () => null,
  log_size: () => 2048,
  log_write: () => null,
  novel_schedule: () => null,
  backup_auto_run: () => null,
  backup_schedule: () => null,
  backup_auto_list: () => [{ name: "kizuna_auto_1796600000000.tachibk", date: 1796600000000, size: 48213 }, { name: "kizuna_auto_1796000000000.tachibk", date: 1796000000000, size: 47100 }],
  novel_custom_get: () => ({ title: null, cover: null, notes: "Picked up from the forum thread.", sourceTitle: "Shadow Slave" }),
  novel_custom_set: () => null,
  novel_cover_set_bytes: () => null,
  novel_cover_set_page: () => null,
  novel_cover_reset: () => null,
  chapters_set_bookmark: () => null,
  chapter_save_progress: () => null,
  now_ms: () => Date.now(),
  "plugin:window|show": () => null,
  status_bar_set_hidden: () => null,
  "plugin:app|version": () => "0.4.3",
};

/** For the test scripts (scripts/test-ios-ui.mjs), set on `window` before the page loads:
 *  `__mockAnswers` replaces or adds answers by command (a function gets the arguments), every call
 *  is kept in `__mockCalls`, and `__mockEmit(event, payload)` sends an event as the app would. */
interface MockHooks {
  __mockHang?: string[];
  __mockAnswers?: Record<string, unknown>;
  __mockCalls?: { cmd: string; args: Record<string, unknown> }[];
  __mockEmit?: typeof emit;
}
const hooks = globalThis as MockHooks;

export function installMockTauri() {
  hooks.__mockCalls = [];
  hooks.__mockEmit = emit;
  mockWindows("main");
  mockIPC((cmd, args) => {
    // Preview scripts can hold a command forever (globalThis.__mockHang = ["cmd"]) to show loading states.
    if (hooks.__mockHang?.includes(cmd)) return new Promise(() => {});
    if (!cmd.startsWith("plugin:event|")) hooks.__mockCalls?.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    if (hooks.__mockAnswers && cmd in hooks.__mockAnswers) {
      const a = hooks.__mockAnswers[cmd];
      return typeof a === "function" ? a(args ?? {}) : a;
    }
    const h = handlers[cmd];
    if (h) return h((args ?? {}) as Record<string, unknown>);
    console.warn("[mock] unhandled command", cmd, args);
    return null;
  }, { shouldMockEvents: true });
}
