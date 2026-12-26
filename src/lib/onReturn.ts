// Android keeps the app running after Back or Home, for days at times, so a screen can come back
// showing what it loaded long ago (a background library update ran meanwhile, or the day changed).
import { onMount } from "svelte";
import { isAndroid } from "./platform";

/** Runs `refresh` each time the app comes back to the front while this component is mounted, and
 *  after a sync brought in another device's changes. */
export function onReturn(refresh: () => unknown) {
  if (!isAndroid) return;
  onMount(() => {
    const onVisible = () => {
      if (document.visibilityState === "visible") void Promise.resolve(refresh()).catch((e) => console.warn("refresh on return", e));
    };
    // Another device's changes came in through sync (sync.svelte.ts).
    const onSynced = () => void Promise.resolve(refresh()).catch((e) => console.warn("refresh after sync", e));
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("kizuna-synced", onSynced);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("kizuna-synced", onSynced);
    };
  });
}
