// Live download status, fed by the Rust worker's `download-progress` events.
import { listen } from "@tauri-apps/api/event";
import { api, type DownloadProgress, type QueueItem } from "./api";
import { isAndroid, isIOS } from "./platform";

/** How long after coming back a failure still counts as caused by the suspension. */
const RESUME_GRACE_MS = 20_000;

export type ChapterDl = "queued" | "downloading" | "failed";

class DownloadsStore {
  /** Per-chapter transient state (downloaded chapters are tracked by the screens). */
  status = $state<Record<number, ChapterDl>>({});
  errors = $state<Record<number, string>>({});
  /** 0..1 while a chapter downloads page by page (manga); absent = unknown. */
  progress = $state<Record<number, number>>({});
  /** Chapters downloading now (one per source, up to "Parallel source downloads"). */
  active = $state<QueueItem[]>([]);
  queue = $state<QueueItem[]>([]);
  paused = $state(false);
  /** "Download only on Wi-Fi" is holding the queue (the phone is on mobile data). */
  waitingWifi = $state(false);
  /** Bumps when a chapter finishes, with its novel id, so open screens can mark it. */
  lastDone = $state<{ chapterId: number; novelId: number } | null>(null);
  private started = false;

  async start() {
    if (this.started) return;
    this.started = true;
    await this.refresh();
    await listen<DownloadProgress>("download-progress", (e) => this.apply(e.payload));
    await listen<boolean>("download-waiting", (e) => (this.waitingWifi = e.payload));
    // Android: the notification's Pause button.
    if (isAndroid) await listen<boolean>("download-paused", (e) => (this.paused = e.payload));
    // Android keeps downloading in the background (a foreground service with a notification);
    // iOS suspends the app, so the queue pauses there instead (below).
    if (isIOS) document.addEventListener("visibilitychange", () => this.onVisibility());
  }

  // iOS suspends apps in the background, so downloads only run while Kizuna is open: the
  // queue pauses when it's hidden and resumes on return (only if it was running, so a pause
  // the user chose stays). The chapter cut off by the suspension is queued again, not failed.
  private autoPaused = false;
  private interrupted = new Set<number>();
  private resumedAt = 0;

  private onVisibility() {
    if (document.visibilityState === "hidden") {
      this.interrupted = new Set(this.active.map((a) => a.chapterId));
      if (!this.paused && this.count) {
        this.autoPaused = true;
        this.paused = true;
        api.downloadsSetPaused(true).catch(console.error);
      }
    } else {
      this.resumedAt = Date.now();
      if (this.autoPaused) {
        this.autoPaused = false;
        this.paused = false;
        // Read it again after: an answer asked for before this would show the queue as paused.
        api.downloadsSetPaused(false).then(() => this.refresh()).catch(console.error);
      }
    }
  }

  /** The Pause / Resume button. A pause picked here stays when the app is left and opened again. */
  async togglePause() {
    this.autoPaused = false;
    await api.downloadsSetPaused(!this.paused);
    await this.refresh();
  }

  /** A failure of the chapter that was downloading when the app was hidden: queue it again. */
  private requeueIfInterrupted(chapterId: number): boolean {
    if (!this.interrupted.has(chapterId)) return false;
    if (document.visibilityState !== "hidden" && Date.now() - this.resumedAt > RESUME_GRACE_MS) return false;
    this.interrupted.delete(chapterId);
    api.downloadsEnqueue([chapterId]).catch(console.error);
    return true;
  }

  async refresh() {
    const s = await api.downloadsState();
    this.active = s.active;
    this.queue = s.queue;
    this.paused = s.paused;
    this.waitingWifi = !!s.waitingWifi;
    const status: Record<number, ChapterDl> = {};
    for (const q of s.queue) status[q.chapterId] = "queued";
    for (const a of s.active) status[a.chapterId] = "downloading";
    this.status = status;
  }

  private apply(p: DownloadProgress) {
    switch (p.state) {
      case "queued":
        this.status[p.chapterId] = "queued";
        delete this.errors[p.chapterId];
        break;
      case "downloading":
        this.status[p.chapterId] = "downloading";
        break;
      case "progress":
        this.status[p.chapterId] = "downloading";
        this.progress[p.chapterId] = p.total ? p.done / p.total : 0;
        return; // frequent; the queue doesn't change
      case "done":
        delete this.status[p.chapterId];
        delete this.progress[p.chapterId];
        this.lastDone = { chapterId: p.chapterId, novelId: p.novelId };
        break;
      case "failed":
        if (this.requeueIfInterrupted(p.chapterId)) break;
        this.status[p.chapterId] = "failed";
        delete this.progress[p.chapterId];
        this.errors[p.chapterId] = p.error;
        break;
      case "removed":
        delete this.status[p.chapterId];
        delete this.progress[p.chapterId];
        break;
    }
    // The queue list itself is cheap to re-read.
    this.refreshQueueSoon();
  }

  private timer: ReturnType<typeof setTimeout> | undefined;
  private refreshQueueSoon() {
    clearTimeout(this.timer);
    this.timer = setTimeout(async () => {
      const s = await api.downloadsState();
      this.active = s.active;
      this.queue = s.queue;
      this.paused = s.paused;
    }, 150);
  }

  get count() {
    return this.queue.length + this.active.length;
  }
}

export const downloads = new DownloadsStore();
