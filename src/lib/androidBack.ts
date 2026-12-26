// Android's back button / back gesture. Without a handler the WebView went back through its own
// history or closed the app outright, even with a dialog open. Order here: close the open dialog,
// else go back a page, else from another tab go to Library, else leave the app.
import { onBackButtonPress, exit } from "@tauri-apps/api/app";
import { goto } from "$app/navigation";

/** Leaves the app but keeps it in the background, as the Home button does (MainActivity), so opening
 *  it again is instant. It used to quit, which made every open a full start. */
function leaveApp() {
  const bridge = (window as Window & { KizunaStart?: { leave?(): void } }).KizunaStart;
  if (bridge?.leave) bridge.leave();
  else void exit(0);
}

const TAB_ROOTS = ["/", "/library", "/updates", "/history", "/browse", "/more"];
/** More's phone sections that live under Settings (the rest hang off the More menu itself). */
const SETTINGS_SECTIONS = new Set(["appearance", "library", "downloads", "browse", "security"]);

/** Where back leads when there's no earlier page of the app to return to (opened from a link). */
function parentOf(path: string, search: string): string {
  const section = new URLSearchParams(search).get("section");
  if (path === "/more" && section) return SETTINGS_SECTIONS.has(section) ? "/more?section=settings" : "/more";
  if (path.startsWith("/more/")) return "/more";
  if (path.startsWith("/updates/")) return "/updates";
  if (path.startsWith("/browse/manga/")) return "/browse?kind=manga";
  if (path.startsWith("/browse/")) return "/browse";
  return "/library";
}

/** The app's one back: every on-screen back arrow and Android's back button/gesture use it.
 *  Returns to the previous page, or up to the parent page when this one was opened directly. */
export function goBack() {
  const index = (history.state as Record<string, unknown> | null)?.["sveltekit:history"];
  if (typeof index === "number" && index > 0) history.back();
  else void goto(parentOf(location.pathname, location.search), { replaceState: true });
}

export function handleAndroidBack() {
  if (!/Android/.test(navigator.userAgent)) return;
  onBackButtonPress(() => {
    // App lock up: back leaves the app instead of reaching anything behind the lock.
    if (document.querySelector('[aria-label="Kizuna is locked"]')) return leaveApp();
    // Dialogs (Dialog.svelte and friends) and selections (library, chapter list: data-selecting)
    // close on Escape, as on desktop.
    if (document.querySelector('[role="dialog"][aria-modal="true"], [data-selecting]')) {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      return;
    }
    // A small menu (three dots on the library and title pages) closes first, like a tap beside it.
    const menu = document.querySelector<HTMLElement>(".menu-scrim");
    if (menu && !location.pathname.startsWith("/manga-reader/")) return menu.click();
    const path = location.pathname;
    // More's phone sections (/more?section=settings, then ?section=appearance) are pages of their
    // own: back goes up one level, not straight to Library.
    const inSection = new URLSearchParams(location.search).has("section");
    // The readers' Escape is their full back (closes search and panels first), same as their arrow.
    if (path.startsWith("/reader/") || path.startsWith("/manga-reader/")) {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    } else if (!TAB_ROOTS.includes(path) || inSection) goBack();
    else if (path !== "/library" && path !== "/") goto("/library");
    else leaveApp();
  }).catch((e) => console.warn("back button handler", e));
}
