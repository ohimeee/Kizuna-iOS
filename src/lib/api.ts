// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";
import { isAndroid } from "./platform";

/** Bytes as base64, via FileReader (fast for multi-MB files, unlike a char-by-char loop). */
function toBase64(bytes: Uint8Array): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result).slice(String(r.result).indexOf(",") + 1));
    r.onerror = () => reject(r.error);
    r.readAsDataURL(new Blob([bytes as BlobPart]));
  });
}

export interface FilterOption { label: string; value: string }
export interface FilterDef { id: string; name: string; options: FilterOption[] }

export interface SourceInfo {
  id: string;
  pluginId: string;
  name: string;
  lang: string;
  baseUrl: string;
  version: string;
  supportsLatest: boolean;
  filters: FilterDef[];
  iconUrl: string | null;
  file: string;
  kind: "novel" | "manga";
  /** 18+ source: hidden in Browse unless "Show 18+" is on. */
  nsfw?: boolean;
}

export type InstalledSource = Partial<SourceInfo> & { file: string; error: string | null };

export interface IndexEntry {
  id: string;
  name: string;
  lang: string;
  version: string;
  fileUrl: string;
  iconUrl: string | null;
  /** 18+ source: hidden in Browse unless "Show 18+" is on. */
  nsfw?: boolean;
  kind: "novel" | "manga";
  /** The id its titles are stored under. */
  sourceId: string;
}

export interface BrowseItem { id: number; title: string; url: string; cover: string | null; favorite: boolean }
export interface BrowsePage { novels: BrowseItem[]; hasNextPage: boolean }
export type BrowseQuery =
  | { kind: "popular" }
  | { kind: "latest" }
  | { kind: "search"; query: string; filters: Record<string, string> };

export interface Novel {
  id: number;
  sourceId: string;
  url: string;
  title: string;
  cover: string | null;
  author: string | null;
  description: string | null;
  genres: string[];
  status: string | null;
  favorite: boolean;
  initialized: boolean;
  dateAdded: number;
  lastUpdate: number;
  kind: "novel" | "manga";
}

export interface Chapter {
  id: number;
  novelId: number;
  url: string;
  name: string;
  chapterNumber: number;
  dateUpload: number;
  sourceOrder: number;
  read: boolean;
  bookmark: boolean;
  locked: boolean;
  lastParagraph: number;
  progress: number;
  dateFetch: number;
  /** Manga translation group, when the source names one. */
  scanlator?: string | null;
}

/** An automatic backup in the app's backups folder. */
export interface AutoBackup { name: string; date: number; size: number }

/** Edit: the user's own title / cover / notes (null = the source's). */
export interface NovelCustom { title: string | null; cover: string | null; notes: string | null; sourceTitle: string }

export interface NovelView {
  novel: Novel;
  chapters: Chapter[];
  categoryIds: number[];
  source: SourceInfo | null;
  downloaded: number[];
  sourceName: string | null;
  /** The chapter opened most recently; the chapter list scrolls to it. */
  lastReadChapterId: number | null;
}

export interface QueueItem { chapterId: number; novelId: number; chapterName: string; novelTitle: string }
export interface DownloadState { active: QueueItem[]; queue: QueueItem[]; paused: boolean; waitingWifi?: boolean }
export type DownloadProgress =
  | { state: "queued"; chapterId: number }
  | { state: "downloading"; chapterId: number }
  | { state: "progress"; chapterId: number; done: number; total: number }
  | { state: "done"; chapterId: number; novelId: number }
  | { state: "failed"; chapterId: number; error: string }
  | { state: "removed"; chapterId: number };

export interface LibraryItem extends Novel {
  unread: number;
  total: number;
  lastRead: number;
  categoryIds: number[];
  downloaded: number;
  /** Newest chapter's upload date and newest fetch date (ms; 0 = none). */
  latestUpload: number;
  latestFetch: number;
  bookmarked: number;
}
export interface Category { id: number; name: string; sort: number }
export interface HistoryItem { chapter: Chapter; novelTitle: string; novelCover: string | null; lastRead: number; kind: string; sourceId: string }
/** When a title's next chapter is expected (src-tauri/src/schedule.rs). `next` = local midnight in ms. */
export interface ScheduleView { next: number; interval: number; custom: boolean }
export interface UpcomingItem extends ScheduleView { id: number; title: string; cover: string | null; kind: string; sourceId: string }

export interface UpdateItem { chapter: Chapter; novelTitle: string; novelCover: string | null; kind: string; sourceId: string; downloaded: boolean }

/** Reader route for a chapter of either kind. */
export const readerHref = (kind: string | undefined, chapterId: number) =>
  kind === "manga" ? `/manga-reader/${chapterId}` : `/reader/${chapterId}`;
export interface UpdateFailure {
  title: string;
  sourceId: string;
  sourceName: string | null;
  kind: "down" | "noAnswer" | "offline" | "notInstalled" | "check" | "other";
}
export interface LibraryUpdateResult { newChapters: number; checked: number; errors: string[]; failures: UpdateFailure[]; downloads: number; skipped: number }
/** A source the library's titles need that isn't installed. */
export interface MissingSource { id: string; name: string; kind: "novel" | "manga"; titles: number }

/** Toast text after a library update. */
export function updateSummary(r: LibraryUpdateResult): string {
  const found = r.newChapters ? `${r.newChapters} new chapter${r.newChapters === 1 ? "" : "s"}${r.downloads ? `, ${r.downloads} downloading` : ""}` : "No new chapters";
  return r.skipped ? `${found} (${r.skipped} skipped by your update rules)` : found;
}
export interface BackupCreateResult {
  entries: number;
  chapters: number;
  categories: number;
  /** Entries left out (sources without a numeric id). */
  skipped: number;
  /** False when the user backed out of the phone's "Save to…" picker. */
  saved: boolean;
}

export interface BackupImportResult {
  novels: number;
  manga: number;
  chapters: number;
  history: number;
  categoriesCreated: number;
  missingSources: { name: string; kind: "novel" | "manga"; entries: number }[];
  /** Extension repo URLs from the backup. */
  repos: string[];
}

/** Sync between devices (src-tauri/src/sync). */
export interface SyncStatus { available: boolean; enabled: boolean; lastSync: number | null }
export interface SyncOutcome {
  read: number;
  devices: number;
  merged: { categories: number; titles: number; chapters: number };
  uploaded: boolean;
}

export const api = {
  syncStatus: () => invoke<SyncStatus>("sync_status"),
  syncSignIn: () => invoke<SyncOutcome>("sync_sign_in"),
  syncNow: () => invoke<SyncOutcome | null>("sync_now"),
  syncSignOut: () => invoke<void>("sync_sign_out"),
  sourcesMissing: () => invoke<MissingSource[]>("sources_missing"),
  sourcesInstalled: () => invoke<InstalledSource[]>("sources_installed"),
  /** The backup file's bytes go as the raw request body. */
  // Android's IPC can't carry a raw binary body (it arrived as JSON and the import refused it),
  // so the file goes as base64 there.
  backupImport: async (bytes: Uint8Array) =>
    invoke<BackupImportResult>("backup_import", isAndroid ? { base64: await toBase64(bytes) } : bytes),
  backupCreate: (path?: string) => invoke<BackupCreateResult>("backup_create", { path: path ?? null }),
  backupAutoRun: (hours: number, keep: number, force = false) => invoke<string | null>("backup_auto_run", { hours, keep, force }),
  backupAutoList: () => invoke<AutoBackup[]>("backup_auto_list"),
  backupAutoRead: async (name: string) => new Uint8Array(await invoke<ArrayBuffer>("backup_auto_read", { name })),
  backupAutoSave: (name: string, path?: string) => invoke<boolean>("backup_auto_save", { name, path: path ?? null }),
  backupFileName: () => invoke<string>("backup_file_name"),
  /** CSV of the library (title, author, source, categories…); false when the save was cancelled. */
  libraryExport: (path?: string) => invoke<boolean>("library_export", { path: path ?? null }),
  libraryExportFileName: () => invoke<string>("library_export_file_name"),
  sourcesIndex: (url?: string) => invoke<IndexEntry[]>("sources_index", { url }),
  sourceInstall: (entry: IndexEntry) => invoke<SourceInfo>("source_install", { entry }),
  sourceUninstall: (sourceId: string) => invoke<void>("source_uninstall", { sourceId }),
  sourceBrowse: (sourceId: string, query: BrowseQuery, page: number) =>
    invoke<BrowsePage>("source_browse", { sourceId, query, page }),
  /** The title a site link points at, through the installed source on that site; null when none is. */
  openUrl: (url: string) => invoke<number | null>("open_url", { url }),

  novelGet: (id: number) => invoke<NovelView>("novel_get", { id }),
  novelCustomGet: (id: number) => invoke<NovelCustom>("novel_custom_get", { id }),
  novelCustomSet: (id: number, title: string, notes: string) => invoke<void>("novel_custom_set", { id, title, notes }),
  readerFontsList: () => invoke<string[]>("reader_fonts_list"),
  readerFontAdd: async (name: string, bytes: ArrayBuffer) => invoke<string>("reader_font_add", { name, data: await toBase64(new Uint8Array(bytes)) }),
  readerFontRead: (file: string) => invoke<ArrayBuffer>("reader_font_read", { file }),
  readerFontRemove: (file: string) => invoke<void>("reader_font_remove", { file }),
  novelCoverSetBytes: (id: number, bytes: Uint8Array) => invoke<void>("novel_cover_set_bytes", { id, bytes: Array.from(bytes) }),
  novelCoverSetPage: (id: number, uri: string) => invoke<void>("novel_cover_set_page", { id, uri }),
  novelCoverReset: (id: number) => invoke<void>("novel_cover_reset", { id }),
  novelRefresh: (id: number, details = true, chapters = true, first = false) =>
    invoke<NovelView>("novel_refresh", { id, details, chapters, first }),
  novelSetFavorite: (id: number, favorite: boolean, categoryIds?: number[]) =>
    invoke<void>("novel_set_favorite", { id, favorite, categoryIds }),
  novelSetCategories: (id: number, categoryIds: number[]) =>
    invoke<void>("novel_set_categories", { id, categoryIds }),

  chapterGet: (id: number) => invoke<Chapter>("chapter_get", { id }),
  chapterContent: (chapterId: number) => invoke<string>("chapter_content", { chapterId }),
  chapterSaveProgress: (chapterId: number, paragraph: number, percent: number, markRead: boolean) =>
    invoke<void>("chapter_save_progress", { chapterId, paragraph, percent, markRead }),
  chaptersSetRead: (ids: number[], read: boolean) => invoke<void>("chapters_set_read", { ids, read }),
  chaptersSetBookmark: (ids: number[], bookmark: boolean) => invoke<void>("chapters_set_bookmark", { ids, bookmark }),

  libraryList: () => invoke<LibraryItem[]>("library_list"),
  /** Whole library, or one category (-1 = titles without a category). */
  libraryUpdate: (category?: number) => invoke<LibraryUpdateResult>("library_update", { category: category ?? null }),
  /** Forgets titles that aren't in the library (keeps downloads; with keepRead, read ones). */
  databaseClearUnlisted: (keepRead: boolean) => invoke<number>("database_clear_unlisted", { keepRead }),
  imageCacheSize: () => invoke<number>("image_cache_size"),
  /** Android: fetches a manga cover into the image cache (CoverCard). */
  coverLoad: (sourceId: string, url: string) => invoke<void>("cover_load", { sourceId, url }),
  imageCacheClear: () => invoke<void>("image_cache_clear"),
  /** Moves (removeOld) or copies a library title to another source's entry `to`. */
  novelMigrate: (from: number, to: number, o: { chapters: boolean; categories: boolean; removeOld: boolean; deleteDownloads: boolean }) =>
    invoke<{ read: number; bookmarks: number; history: number }>("novel_migrate", { from, to, ...o }),
  /** Android: background update every `hours` (0 = off), optionally only on Wi-Fi / while charging. */
  scheduleLibraryUpdates: (hours: number, wifiOnly = false, charging = false) =>
    invoke<void>("library_schedule_updates", { hours, wifiOnly, charging }),
  /** Android: background automatic backups for an interval of `hours` (0 = off). */
  scheduleBackups: (hours: number) => invoke<void>("backup_schedule", { hours }),
  categoriesList: () => invoke<Category[]>("categories_list"),
  categoryCreate: (name: string) => invoke<Category>("category_create", { name }),
  categoryRename: (id: number, name: string) => invoke<void>("category_rename", { id, name }),
  categoryDelete: (id: number) => invoke<void>("category_delete", { id }),
  categoriesReorder: (ids: number[]) => invoke<void>("categories_reorder", { ids }),

  historyList: () => invoke<HistoryItem[]>("history_list"),
  historyRemove: (novelId: number) => invoke<void>("history_remove", { novelId }),
  historyClear: () => invoke<void>("history_clear"),
  libraryStats: (sinceMs: number) => invoke<LibraryStats>("library_stats", { sinceMs }),
  usageAdd: (day: string, novel: number, manga: number, other: number) => invoke<void>("usage_add", { day, novel, manga, other }),
  usageGet: (sinceDay: string) => invoke<Usage>("usage_get", { sinceDay }),
  updatesList: () => invoke<UpdateItem[]>("updates_list"),
  libraryUpcoming: () => invoke<UpcomingItem[]>("library_upcoming"),
  novelSchedule: (id: number) => invoke<ScheduleView | null>("novel_schedule", { id }),

  downloadsEnqueue: (chapterIds: number[]) => invoke<void>("downloads_enqueue", { chapterIds }),
  downloadsCancel: (chapterIds: number[]) => invoke<void>("downloads_cancel", { chapterIds }),
  downloadsReorder: (chapterIds: number[]) => invoke<void>("downloads_reorder", { chapterIds }),
  /** [forgotten, found]: marks of missing files dropped, files on disk matched to chapters. */
  downloadsReindex: () => invoke<[number, number]>("downloads_reindex"),
  downloadsClear: () => invoke<void>("downloads_clear"),
  downloadsSetPaused: (paused: boolean) => invoke<void>("downloads_set_paused", { paused }),
  downloadsState: () => invoke<DownloadState>("downloads_state"),
  downloadsDelete: (novelId: number, chapterIds: number[]) => invoke<void>("downloads_delete", { novelId, chapterIds }),
  downloadsDeleteNovel: (novelId: number) => invoke<void>("downloads_delete_novel", { novelId }),
  /** "Delete after reading": drops the downloads of those chapters that are read and not bookmarked. */
  downloadsDeleteRead: (ids: number[]) => invoke<number>("downloads_delete_read", { ids }),
  downloadsSize: () => invoke<number>("downloads_size"),

  /** iOS reader immersive mode; no-op elsewhere. */
  statusBarSetHidden: (hidden: boolean) => invoke<void>("status_bar_set_hidden", { hidden }),
  appearanceSet: (style: "light" | "dark" | "system") => invoke<void>("appearance_set", { style }),
  shareLink: (url: string, title?: string) => invoke<void>("share_link", { url, title: title ?? null }),
  /** A startup step in the system log (iOS: visible in Appetize's Debug Logs). */
  logBreadcrumb: (msg: string) => invoke<void>("log_breadcrumb", { msg }).catch(() => {}),
  /** The app log (src-tauri/src/applog.rs). */
  logRead: () => invoke<string>("log_read"),
  logSize: () => invoke<number>("log_size"),
  logClear: () => invoke<void>("log_clear"),
  /** Android: the log as a text file through the share sheet, `header` on top. */
  logShare: (header: string) => invoke<void>("log_share", { header }),
  settingsGet: () => invoke<Record<string, unknown>>("settings_get"),
  settingsSet: (key: string, value: unknown) => invoke<void>("settings_set", { key, value }),
};

/** Error text from a failed command (commands reject with a plain string). */
export function errorText(e: unknown): string {
  const raw = typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
  // "popularNovels() failed: Error: Couldn't reach x: timed out\n    at popularNovels (x.js:1:2)"
  // → "Couldn't reach x: timed out". Plugin script errors keep their text.
  return raw
    // Rust may put its own context first ("chapters: chapterList() failed: ...").
    .replace(/^(?:[\w ]+: )*?\w+\(\) failed: (?:Error: )?/, "")
    .replace(/\s+at [\s\S]*$/, "")
    .trim();
}

export interface LibraryStats {
  novels: number;
  manga: number;
  chaptersRead: number;
  unread: number;
  downloaded: number;
  bookmarked: number;
  finished: number;
  /** last-read times (ms) of chapters read since the requested start */
  activity: number[];
  topTitles: { id: number; title: string; cover: string | null; kind: string; read: number }[];
  topSources: { sourceId: string; kind: string; titles: number }[];
  topGenres: { name: string; titles: number }[];
}
export interface UsageDay { day: string; novel: number; manga: number; other: number }
export interface Usage { days: UsageDay[]; total: number; firstDay: string | null }
