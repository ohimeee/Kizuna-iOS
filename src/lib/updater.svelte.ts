// In-app updates. Desktop: GitHub Releases through Tauri's updater (latest.json, signed with the
// key in ~/.tauri). Android: the latest ohimeee/Kizuna release's APK for this CPU, downloaded by
// Rust and handed to the system installer (signed with the key the old Kotlin app used, so it installs over it). iOS updates come
// through SideStore instead (iosUpdate.svelte.ts).
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isAndroid, isMobile } from "./platform";
import { isNewer } from "./iosUpdate.svelte";

const ANDROID_REPO = "ohimeee/Kizuna";
const RETURN_CHECK_MS = 12 * 3600_000;

/** What the update dialog shows; both kinds of update fill it. */
export interface UpdateInfo {
  version: string;
  currentVersion: string;
  body?: string;
  date?: string;
}

interface GithubRelease {
  tag_name?: string;
  body?: string;
  published_at?: string;
  assets?: { name: string; browser_download_url: string }[];
}

/** The release APK for this CPU: arm64 phones, x86_64 emulators, else a universal one. */
export function pickApk(assets: { name: string; browser_download_url: string }[], arch: string): string | null {
  const apks = assets.filter((a) => a.name.toLowerCase().endsWith(".apk"));
  const want = arch === "aarch64" ? "arm64" : arch;
  const hit = apks.find((a) => a.name.toLowerCase().includes(want)) ?? apks.find((a) => a.name.toLowerCase().includes("universal"));
  return hit?.browser_download_url ?? null;
}

class UpdaterStore {
  available = $state<UpdateInfo | null>(null);
  checking = $state(false);
  installing = $state(false);
  /** 0..1 while downloading. */
  progress = $state(0);
  lastError = $state<string | null>(null);
  /** Android: the installer needs "Install unknown apps" allowed first; tap Update again after. */
  needsPermission = $state(false);
  dialogOpen = $state(false);
  /** When the last check started (checkOnReturn). */
  private checkedAt = 0;
  private desktopUpdate: Update | null = null;
  private apkUrl: string | null = null;
  private apkPath: string | null = null;

  /** Returns true when an update was found. `quiet` hides errors (startup check). */
  async check(quiet = false): Promise<boolean> {
    if (this.checking || (isMobile && !isAndroid)) return false;
    this.checking = true;
    this.checkedAt = Date.now();
    this.lastError = null;
    try {
      this.available = isAndroid ? await this.checkAndroid() : await this.checkDesktop();
      if (this.available) this.dialogOpen = true;
      return !!this.available;
    } catch (e) {
      // No release published yet, offline, etc.
      if (!quiet) this.lastError = String(e);
      return false;
    } finally {
      this.checking = false;
    }
  }

  /** Android: the app stays running between uses, so the check at startup alone would hardly ever run. */
  checkOnReturn() {
    if (isAndroid && !this.installing && !this.dialogOpen && Date.now() - this.checkedAt >= RETURN_CHECK_MS) void this.check(true);
  }

  private async checkDesktop(): Promise<UpdateInfo | null> {
    this.desktopUpdate = await check();
    return this.desktopUpdate;
  }

  private async checkAndroid(): Promise<UpdateInfo | null> {
    const r = await fetch(`https://api.github.com/repos/${ANDROID_REPO}/releases/latest`);
    if (r.status === 404) return null; // nothing released yet
    if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
    const rel = (await r.json()) as GithubRelease;
    const version = (rel.tag_name ?? "").replace(/^v/, "");
    const currentVersion = await getVersion();
    if (!version || !isNewer(version, currentVersion)) return null;
    const url = pickApk(rel.assets ?? [], await invoke<string>("app_arch"));
    if (!url) return null; // release without an APK for this phone
    if (url !== this.apkUrl) this.apkPath = null;
    this.apkUrl = url;
    return { version, currentVersion, body: rel.body, date: rel.published_at };
  }

  async install() {
    if (!this.available || this.installing) return;
    this.installing = true;
    this.lastError = null;
    try {
      if (isAndroid) await this.installAndroid();
      else await this.installDesktop();
    } catch (e) {
      this.lastError = String(e);
    } finally {
      this.installing = false;
    }
  }

  private async installDesktop() {
    if (!this.desktopUpdate) return;
    this.progress = 0;
    let total = 0;
    let done = 0;
    await this.desktopUpdate.downloadAndInstall((ev) => {
      if (ev.event === "Started") total = ev.data.contentLength ?? 0;
      else if (ev.event === "Progress") {
        done += ev.data.chunkLength;
        this.progress = total ? done / total : 0;
      } else if (ev.event === "Finished") this.progress = 1;
    });
    await relaunch();
  }

  private async installAndroid() {
    if (!this.apkUrl) return;
    // Downloaded once: coming back from the "Install unknown apps" setting just installs.
    if (!this.apkPath) {
      this.progress = 0;
      const stop = await listen<{ done: number; total: number }>("android-update-progress", (e) => {
        this.progress = e.payload.total ? e.payload.done / e.payload.total : 0;
      });
      try {
        this.apkPath = await invoke<string>("android_update_download", { url: this.apkUrl });
      } finally {
        stop();
      }
    }
    const status = await invoke<string>("android_update_install", { path: this.apkPath });
    this.needsPermission = status === "permission";
  }
}

export const updater = new UpdaterStore();
