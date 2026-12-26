// First launch after updating from the old Kotlin Kizuna (same Android app): Rust moves the old
// library, history and settings in (legacy.rs); this applies the settings the UI owns, installs
// the manga extensions the library uses, and shows what moved in <LegacyImportDialog>.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorText, type BackupImportResult } from "./api";
import { mangaApi } from "./manga";
import { isAndroid } from "./platform";
import { defaults, settings } from "./settings.svelte";

export interface LegacyImportResult extends BackupImportResult {
  excludedScanlators: Record<string, string[]>;
  settings: Record<string, unknown>;
  /** [id, name] */
  missingMangaSources: [string, string][];
  novelSourcesInstalled: number;
  storageDir: string | null;
}

export interface LegacyDownloadsResult {
  state: "needsFolder" | "notFound" | "tooBig" | "done";
  moved: number;
  failed: number;
  bytes: number;
  free: number;
  localFolder: string | null;
}

class LegacyImportStore {
  /** "moving" while Rust reads the old app, "extensions" while installing, then "done". */
  phase = $state<"idle" | "moving" | "extensions" | "done" | "failed">("idle");
  result = $state<LegacyImportResult | null>(null);
  error = $state("");
  extensionsInstalled = $state(0);
  /** Manga sources still missing after installing (names from the old app). */
  stillMissing = $state<string[]>([]);
  open = $state(false);
  /** Bumped when the library changed, so open screens reload. */
  version = $state(0);
  /** Moving the old app's downloaded chapters (after the library). */
  downloads = $state<"idle" | "copying" | "failed" | LegacyDownloadsResult["state"]>("idle");
  downloadsResult = $state<LegacyDownloadsResult | null>(null);
  downloadsProgress = $state({ done: 0, total: 0 });
  downloadsError = $state("");

  /** Returns true when there was an old app to move from. */
  async run(): Promise<boolean> {
    if (!isAndroid) return false;
    let r: LegacyImportResult | null;
    try {
      this.phase = "moving";
      // Only opens the dialog if there's something to move (the call returns at once otherwise).
      const pending = invoke<LegacyImportResult | null>("legacy_import");
      const timer = setTimeout(() => (this.open = true), 300);
      r = await pending;
      clearTimeout(timer);
    } catch (e) {
      this.error = errorText(e);
      this.phase = "failed";
      this.open = true;
      return true;
    }
    if (!r) {
      this.phase = "idle";
      this.open = false;
      // The library moved on an earlier launch, but the downloads may still be waiting (the
      // dialog was closed while asking for the folder or for space).
      await this.moveDownloads();
      if (this.downloads !== "idle") this.open = true;
      return false;
    }
    this.open = true;
    this.result = r;
    this.applySettings(r);
    this.version++;
    await this.installExtensions(r);
    this.phase = "done";
    this.version++;
    await this.moveDownloads();
    return true;
  }

  /** Copies the old app's downloads in. `tree`: a folder the user picked; `skip`: give up on them. */
  async moveDownloads(tree: string | null = null, skip = false) {
    this.downloads = "copying";
    this.downloadsProgress = { done: 0, total: 0 };
    const stop = await listen<{ done: number; total: number }>("legacy-downloads-progress", (e) => (this.downloadsProgress = e.payload));
    try {
      const r = await invoke<LegacyDownloadsResult | null>("legacy_downloads", { tree, skip });
      this.downloadsResult = r;
      this.downloads = r?.state ?? "idle";
      if (r?.state === "done") this.version++;
    } catch (e) {
      this.downloadsError = errorText(e);
      this.downloads = "failed";
    } finally {
      stop();
    }
  }

  async pickFolder() {
    let tree: string | null = null;
    try {
      tree = await invoke<string | null>("legacy_folder_pick");
    } catch (e) {
      this.downloadsError = errorText(e);
      this.downloads = "failed";
      return;
    }
    if (tree) await this.moveDownloads(tree);
  }

  private applySettings(r: LegacyImportResult) {
    const d = defaults as Record<string, unknown>;
    for (const [k, v] of Object.entries(r.settings)) {
      if (k in d && v !== null && typeof v === typeof d[k]) settings.set(k as keyof typeof defaults, v as never);
    }
    const known = new Set(settings.values.mangaRepos);
    const fresh = [...new Set(r.repos.map((x) => x.trim()))].filter((x) => x && !known.has(x));
    if (fresh.length) settings.set("mangaRepos", [...settings.values.mangaRepos, ...fresh]);
    if (Object.keys(r.excludedScanlators).length) {
      settings.set("excludedScanlators", { ...settings.values.excludedScanlators, ...r.excludedScanlators });
    }
    settings.set("onboarded", true);
  }

  /** Installs, from the added repos, every extension whose sources the library uses. */
  private async installExtensions(r: LegacyImportResult) {
    const want = new Map(r.missingMangaSources);
    if (!want.size) return;
    this.phase = "extensions";
    try {
      const { extensions } = await mangaApi.repoList(settings.values.mangaRepos);
      const picks = extensions.filter((e) => e.sources.some((s) => want.has(s.id)));
      const seen = new Set<string>();
      for (const e of picks) {
        if (seen.has(e.pkg)) continue;
        seen.add(e.pkg);
        try {
          await mangaApi.install(e);
          this.extensionsInstalled++;
          for (const s of e.sources) want.delete(s.id);
        } catch (err) {
          console.error("installing", e.pkg, err);
        }
      }
    } catch (err) {
      console.error("listing repos", err);
    }
    // Whatever is left, by the old app's source names.
    this.stillMissing = [...new Set(want.values())];
  }
}

export const legacyImport = new LegacyImportStore();
