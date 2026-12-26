// What the readers ask of the phone: keep the screen on, and (Android) turn pages with the volume
// keys. Android's WebView has no Screen Wake Lock API and never sees the volume keys, so there
// the Kotlin plugin does both; elsewhere the page asks for a wake lock itself.
import { invoke } from "@tauri-apps/api/core";
import { isAndroid } from "$lib/platform";
import { api } from "$lib/api";

type WakeLock = { release: () => Promise<void> };

/** Keeps the screen on until the returned function is called. */
export function keepScreenOn(): () => void {
  if (isAndroid) {
    invoke("keep_screen_on", { on: true }).catch(() => {});
    return () => void invoke("keep_screen_on", { on: false }).catch(() => {});
  }
  let lock: WakeLock | null = null;
  let done = false;
  const nav = navigator as Navigator & { wakeLock?: { request: (t: "screen") => Promise<WakeLock> } };
  nav.wakeLock?.request("screen").then((l) => {
    if (done) l.release().catch(() => {});
    else lock = l;
  }).catch(() => {});
  return () => {
    done = true;
    lock?.release().catch(() => {});
  };
}

/**
 * Android: while active, the volume keys call `onTurn(+1)` for down (next) and `onTurn(-1)` for
 * up, swapped when `inverted`. Returns the function that gives the keys back to the volume.
 */
export function volumeKeys(onTurn: (delta: 1 | -1) => void, inverted: boolean): () => void {
  if (!isAndroid) return () => {};
  const listener = (e: Event) => {
    const down = (e as CustomEvent<string>).detail === "down";
    onTurn(down !== inverted ? 1 : -1);
  };
  window.addEventListener("kizuna-volume-key", listener);
  invoke("volume_keys", { on: true }).catch(() => {});
  return () => {
    window.removeEventListener("kizuna-volume-key", listener);
    invoke("volume_keys", { on: false }).catch(() => {});
  };
}

export type Orientation = "free" | "portrait" | "landscape";

/** Android: locks the screen to portrait or landscape; "free" unlocks it. */
export function setOrientation(mode: Orientation): void {
  if (isAndroid) invoke("screen_orientation", { mode }).catch(() => {});
}

/** Window event (detail: chapter ids) after "Delete after reading" removed downloads. */
export const DOWNLOADS_DELETED = "kizuna-downloads-deleted";

/**
 * "Delete after reading": when the reader leaves a chapter (another chapter or the reader
 * closes), its download goes if it was read. A moment's wait lets the last progress save land.
 */
export function deleteWhenLeft(chapterId: number, enabled: boolean): () => void {
  return () => {
    if (!enabled) return;
    setTimeout(async () => {
      const gone = await api.downloadsDeleteRead([chapterId]).catch(() => 0);
      // The details page behind the reader already loaded; tell it the download went.
      if (gone) window.dispatchEvent(new CustomEvent(DOWNLOADS_DELETED, { detail: [chapterId] }));
    }, 1000);
  };
}
