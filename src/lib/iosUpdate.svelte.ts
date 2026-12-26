// iPhone/iPad update notice. Sideloaded apps can't update themselves: a new version is installed
// from SideStore (the Kizuna source lists each GitHub release). So at startup Kizuna asks GitHub
// for the latest iOS release and, when it's newer, shows how to update in SideStore.
import { getVersion } from "@tauri-apps/api/app";
import { isIOS } from "./platform";

const REPO = "ohimeee/Kizuna-iOS";
const CHECKED_KEY = "kizuna.iosUpdate.checkedAt";
const LATER_KEY = "kizuna.iosUpdate.later"; // "<version>|<ms>": "Later" for that version
const CHECK_EVERY_MS = 12 * 60 * 60 * 1000;
const LATER_FOR_MS = 3 * 24 * 60 * 60 * 1000;

export interface IosRelease {
  version: string;
  currentVersion: string;
  notes: string;
  date: string | null;
  url: string;
}

/** a > b for dotted versions ("0.1.10" > "0.1.9"); non-numeric parts count as 0. */
export function isNewer(a: string, b: string): boolean {
  const pa = a.split(".").map((x) => parseInt(x, 10) || 0);
  const pb = b.split(".").map((x) => parseInt(x, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d) return d > 0;
  }
  return false;
}

class IosUpdate {
  available = $state<IosRelease | null>(null);
  dialogOpen = $state(false);

  /** Startup check, at most every 12 hours; `force` (More → Check for updates) always asks. */
  async check(force = false): Promise<boolean> {
    // SideStore updates are iOS-only; Android gets its own updater.
    if (!isIOS) return false;
    const now = Date.now();
    if (!force && now - Number(localStorage.getItem(CHECKED_KEY) ?? 0) < CHECK_EVERY_MS) return false;
    try {
      const r = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`);
      if (!r.ok) return false;
      const rel = (await r.json()) as { tag_name?: string; body?: string; published_at?: string; html_url?: string };
      localStorage.setItem(CHECKED_KEY, String(now));
      const version = (rel.tag_name ?? "").replace(/^v/, "");
      const currentVersion = await getVersion();
      if (!version || !isNewer(version, currentVersion)) return false;
      this.available = {
        version,
        currentVersion,
        notes: rel.body ?? "",
        date: rel.published_at ?? null,
        url: rel.html_url ?? `https://github.com/${REPO}/releases/latest`,
      };
      const [laterVersion, laterAt] = (localStorage.getItem(LATER_KEY) ?? "").split("|");
      const snoozed = !force && laterVersion === version && now - Number(laterAt) < LATER_FOR_MS;
      if (!snoozed) this.dialogOpen = true;
      return true;
    } catch {
      return false; // offline: try again next launch
    }
  }

  /** "Later": don't show this version again for a few days. */
  later() {
    if (this.available) localStorage.setItem(LATER_KEY, `${this.available.version}|${Date.now()}`);
    this.dialogOpen = false;
  }
}

export const iosUpdate = new IosUpdate();
