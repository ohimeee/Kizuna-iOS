// Manga: Mihon extensions run by the extension host (see src-tauri/src/manga).
import { invoke } from "@tauri-apps/api/core";
import { retryFailedCovers } from "./coverRetry.svelte";
import type { BrowsePage } from "./api";

export interface RepoSource { id: string; name: string; lang: string; baseUrl: string | null }
export interface RepoExtension {
  name: string;
  pkg: string;
  apkUrl: string;
  jarUrl?: string | null;
  lang: string;
  code: number;
  version: string;
  nsfw: boolean;
  sources: RepoSource[];
  repo: string;
  /** The repo's signing key (v2 repos); an APK signed with it is trusted on install. */
  signingKey?: string | null;
  iconUrl: string;
}
export interface InstalledSource { id: string; name: string; lang: string; supportsLatest: boolean; baseUrl: string | null; pkgName: string }
export interface InstalledExtension {
  pkgName: string;
  name: string;
  versionName: string;
  versionCode: number;
  lang: string;
  nsfw: boolean;
  signatureHash: string | null;
  sources: InstalledSource[];
  /** false: kept but not loaded, its signing key isn't trusted yet (Android). */
  trusted?: boolean;
  /** Why it couldn't be loaded (Android), e.g. an unsupported extension library version. */
  error?: string | null;
}
export interface CachedSource { name: string; lang: string; pkgName: string; supportsLatest: boolean; baseUrl: string | null }
export interface MangaEngineStatus {
  installed: boolean;
  running: boolean;
  java: string;
  jar: string;
  /** Installed download's version; null when not installed or on dev overrides. */
  version: number | null;
  /** Version this app ships with. */
  latest: number;
  downloadSize: number;
  /** Running from KIZUNA_JAVA / KIZUNA_EXT_HOST_JAR. */
  dev: boolean;
}
export interface MangaPageRef {
  index: number;
  image: string | null;
  pageUrl: string;
  /** Downloaded copy (`<chapter id>/<file>`), served from the downloads folder. */
  local?: string | null;
}

export const mangaApi = {
  status: () => invoke<MangaEngineStatus>("manga_engine_status"),
  engineInstall: () => invoke<MangaEngineStatus>("manga_engine_install"),
  engineRemove: () => invoke<MangaEngineStatus>("manga_engine_remove"),
  repoList: (repos: string[]) => invoke<{ extensions: RepoExtension[]; errors: string[] }>("manga_repo_list", { repos }),
  extensions: () => invoke<InstalledExtension[]>("manga_extensions"),
  /** Trusts an installed extension's signing key and loads it (and any other with that key). */
  trust: (pkg: string) => invoke<InstalledExtension[]>("manga_extension_trust", { pkg }),
  install: (entry: RepoExtension) =>
    invoke<InstalledExtension>("manga_extension_install", { entry }).then((r) => {
      retryFailedCovers();
      return r;
    }),
  uninstall: (pkg: string) => invoke<void>("manga_extension_uninstall", { pkg }),
  sourcesCached: () => invoke<Record<string, CachedSource>>("manga_sources_cached"),
  browse: (sourceId: string, kind: "popular" | "latest" | "search", page: number, query?: string) =>
    invoke<BrowsePage>("manga_browse", { sourceId, kind, page, query }),
  /** `fresh`: not the saved list (kept for a week), for when its pages won't load. */
  pages: (chapterId: number, fresh = false) => invoke<MangaPageRef[]>("manga_pages", { chapterId, fresh }),
  /** Android's local source (id "0"): its folder's name, null when none is chosen. */
  localFolder: () => invoke<string | null>("local_folder_get"),
  /** Opens the system folder picker; the chosen folder's name, null when cancelled. */
  pickLocalFolder: () => invoke<string | null>("local_folder_pick"),
};

/**
 * Which installed manga sources the chosen languages show (default English). An extension such
 * as MangaDex has a source per language; an "all languages" source shows when "all" is chosen, or
 * when its extension has no source in a chosen language (sites that only come as one source).
 */
export function mangaSourceFilter(cached: Record<string, CachedSource>, languages: string[] | null): (s: CachedSource) => boolean {
  const langs = new Set(languages ?? ["en"]);
  const langOk = (lang: string) => langs.has(lang.toLowerCase());
  const pkgsWithLang = new Set(Object.values(cached).filter((s) => langOk(s.lang)).map((s) => s.pkgName));
  return (s) => langOk(s.lang) || (s.lang.toLowerCase() === "all" && !pkgsWithLang.has(s.pkgName));
}

/** Mihon's id for the local source (Android: manga from a folder on the phone). */
export const LOCAL_SOURCE_ID = "0";

/** The kimg route: on Windows and Android, custom schemes are reached as http://<scheme>.localhost/. */
const KIMG = /Windows|Android/.test(typeof navigator === "undefined" ? "" : navigator.userAgent) ? "http://kimg.localhost/i" : "kimg://localhost/i";

/** Image URL that the extension host fetches with the source's own headers. */
export function mangaImage(sourceId: string, url: string | null | undefined): string | null {
  if (!url) return null;
  return `${KIMG}?s=${encodeURIComponent(sourceId)}&u=${encodeURIComponent(url)}`;
}

/** A manga cover: the image route's thumbnail (covers are often far bigger than a grid tile). */
export function mangaCover(sourceId: string, url: string | null | undefined): string | null {
  const src = mangaImage(sourceId, url);
  return src && `${src}&t=1`;
}

/** A cover from the image route's thumbnails, in either spelling of the route: those are fetched
 *  through the app (CoverCard), the ones on screen first. */
export const isRoutedCover = (url: string | null) => !!url && /^(http:\/\/kimg\.localhost|kimg:\/\/localhost)\/i\?s=.*&t=1$/.test(url);

/** A reader page whose image URL the source resolves from the page URL. */
export function mangaPageImage(sourceId: string, page: MangaPageRef): string {
  if (page.local) return `${KIMG}?l=${encodeURIComponent(page.local)}`;
  if (!page.image) return `${KIMG}?s=${encodeURIComponent(sourceId)}&p=${encodeURIComponent(page.pageUrl)}`;
  // The page URL goes along too: some sources need it to fetch the image (MangaDex).
  const src = mangaImage(sourceId, page.image)!;
  return page.pageUrl && page.pageUrl !== page.image ? `${src}&p=${encodeURIComponent(page.pageUrl)}` : src;
}

/** The same page with the white space between its panels turned dark (reader setting "Panel background"). */
export const darkPanels = (pageUrl: string) => `${pageUrl}&d=1`;

/** Cover src for a library/browse item of either kind. */
export function coverSrc(kind: string | undefined, sourceId: string, cover: string | null): string | null {
  // A cover the user set (Edit / "Set as cover"): a file in the app's covers folder.
  if (cover?.startsWith("kizuna-cover:")) return `${KIMG}?c=${encodeURIComponent(cover.slice(13))}`;
  return kind === "manga" ? mangaCover(sourceId, cover) : cover;
}

/** Semver-ish "is a newer than b". */
export function newerVersion(a: string, b: string): boolean {
  const pa = a.split(".").map(Number), pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d) return d > 0;
  }
  return false;
}
