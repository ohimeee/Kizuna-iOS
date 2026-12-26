// Sync between devices through the user's Google Drive (src-tauri/src/sync). Android and desktop.
import { api, errorText, type SyncOutcome, type SyncStatus } from "./api";
import { hasSync } from "./platform";

/** Other devices' changes came in: pages that show the library, history or chapters reload. */
export const SYNCED_EVENT = "kizuna-synced";

/** Automatic syncs (open, return, after reading) no closer together than this. */
const AUTO_GAP_MS = 60_000;

class Sync {
  status = $state<SyncStatus | null>(null);
  running = $state(false);
  /** The last sync's error, shown on the Sync page (automatic syncs never toast). */
  error = $state<string | null>(null);
  last = $state<SyncOutcome | null>(null);
  private lastAuto = 0;
  private soonTimer: ReturnType<typeof setTimeout> | undefined;

  async refresh() {
    this.status = await api.syncStatus().catch(() => null);
    return this.status;
  }

  /** Runs a sync now (the Sync page's button). Throws its error. */
  async now(): Promise<SyncOutcome | null> {
    return this.run(() => api.syncNow());
  }

  async signIn(): Promise<SyncOutcome | null> {
    return this.run(() => api.syncSignIn());
  }

  async signOut() {
    await api.syncSignOut();
    this.error = null;
    this.last = null;
    await this.refresh();
  }

  /** On app open and return, and after a chapter: quietly, when signed in, not too often. */
  auto() {
    if (!hasSync || this.running || Date.now() - this.lastAuto < AUTO_GAP_MS) return;
    this.lastAuto = Date.now();
    void this.run(() => api.syncNow()).catch(() => {});
  }

  /** A few seconds from now (after leaving a chapter: its position is saved by then). */
  soon(ms = 4000) {
    if (!hasSync) return;
    clearTimeout(this.soonTimer);
    this.soonTimer = setTimeout(() => {
      this.lastAuto = 0;
      this.auto();
    }, ms);
  }

  private async run(f: () => Promise<SyncOutcome | null>): Promise<SyncOutcome | null> {
    if (this.running) return null;
    this.running = true;
    try {
      const out = await f();
      this.error = null;
      if (out) {
        this.last = out;
        const m = out.merged;
        if (m.categories + m.titles + m.chapters > 0) window.dispatchEvent(new Event(SYNCED_EVENT));
      }
      return out;
    } catch (e) {
      this.error = errorText(e);
      throw e;
    } finally {
      this.running = false;
      void this.refresh();
    }
  }
}

export const sync = new Sync();
