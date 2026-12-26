// Desktop and iPhone: automatic library updates while the app is open (Android has a background
// worker, LibraryWorker, that also runs while it's closed). Every few minutes, and when the window
// or app comes back, an update runs if the last one finished more than `libraryUpdateHours` ago.
import { api } from "$lib/api";
import { isIOS } from "$lib/platform";
import { settings } from "$lib/settings.svelte";
import { updatesBadge } from "$lib/updatesBadge.svelte";

const LAST_KEY = "libraryAutoUpdateAt";
const CHECK_EVERY_MS = 10 * 60_000;

let running = false;

export const autoLibraryUpdate = {
  /** Starts the checks; returns a function that stops them. `found` hears of new chapters. */
  start(found: (text: string) => void): () => void {
    const check = async () => {
      const hours = settings.values.libraryUpdateHours;
      if (!settings.loaded || hours <= 0 || running || !navigator.onLine) return;
      // iOS suspends the app in the background: an update there would be cut off. Coming back checks again.
      if (isIOS && document.visibilityState === "hidden") return;
      const last = Number(localStorage.getItem(LAST_KEY) ?? 0);
      // The first run counts from now: turning the app on isn't a reason to update at once.
      if (!last) return void localStorage.setItem(LAST_KEY, String(Date.now()));
      if (Date.now() - last < hours * 3_600_000) return;
      running = true;
      let hidden = false;
      const onHide = () => (hidden ||= document.visibilityState === "hidden");
      document.addEventListener("visibilitychange", onHide);
      try {
        const r = await api.libraryUpdate();
        // iOS: left halfway and nothing could be checked, so it doesn't count as today's update.
        if (isIOS && hidden && r.checked && r.failures.length >= r.checked) return;
        localStorage.setItem(LAST_KEY, String(Date.now()));
        updatesBadge.refresh();
        if (r.newChapters) found(`${r.newChapters} new chapter${r.newChapters === 1 ? "" : "s"}${r.downloads ? `, ${r.downloads} downloading` : ""}`);
      } catch (e) {
        console.warn("automatic library update", e);
      } finally {
        document.removeEventListener("visibilitychange", onHide);
        running = false;
      }
    };
    const first = setTimeout(check, 20_000);
    const timer = setInterval(check, CHECK_EVERY_MS);
    const onVisible = () => document.visibilityState === "visible" && check();
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  },
  /** A manual update also counts, so the automatic one doesn't follow right after it. */
  ran() {
    localStorage.setItem(LAST_KEY, String(Date.now()));
  },
};
