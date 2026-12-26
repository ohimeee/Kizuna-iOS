import { invoke } from "@tauri-apps/api/core";
import { errorText } from "./api";
import { toast } from "./components/Toasts.svelte";
import { isIOS } from "./platform";
import { settings } from "./settings.svelte";

/** The page of a title (or chapter) on its site. Mihon extensions are asked, since what they store
 *  as `url` can be an ID only they understand; `stored` is for everything else (all of iOS). */
export async function pageAddress(id: number, stored: string, chapter = false): Promise<string> {
  const given = await invoke<string | null>("web_page_address", { id, chapter }).catch(() => null);
  return given || stored;
}

/** What the button that opens a site inside the app is called. */
export const WEB_PAGE_LABEL = isIOS ? "Open in the app" : "Open in WebView";

/** Phones: a title's or chapter's page on its site, inside the app (Android: WebActivity.kt). "Open in browser" leaves the app instead. */
export async function openWebView(url: string): Promise<void> {
  const root = document.documentElement;
  const role = (name: string) => root.style.getPropertyValue(`--${name}`).trim();
  const s = settings.values;
  const page = {
    url,
    dark: root.dataset.dark === "true",
    colours: ["surface-container", "on-surface", "on-surface-variant", "primary"].map(role),
    secure: s.secureScreen,
    lockAfterMinutes: s.appLock ? s.appLockAfter : -1,
  };
  await invoke("web_page_open", { page }).catch((e) => toast(errorText(e)));
}
