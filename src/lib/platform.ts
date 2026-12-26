// Which shell the UI runs in. iOS/iPadOS WebKit (iPadOS reports a Mac UA, so also check touch).
const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;

export const isIOS =
  /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && typeof navigator !== "undefined" && navigator.maxTouchPoints > 1);

export const isAndroid = /Android/.test(ua);

/** Mobile shells have no self-updater, window fullscreen or manga engine download. */
export const isMobile = isIOS || isAndroid;

// Phones: `html.mobile` hides keyboard and mouse hints (.desktop-only). The touch media query alone
// isn't enough: some Android phones report hover support.
if (isMobile && typeof document !== "undefined") document.documentElement.classList.add("mobile");
// `html.android`: styles only Android gets (vite.config.js's hover rule, landscape).
if (isAndroid && typeof document !== "undefined") document.documentElement.classList.add("android");

/** Manga from Mihon extensions: desktop (the engine) and Android (inside the app). iOS uses JS manga sources. */
export const hasMihon = !isIOS;

/** Sync through Google Drive: Android (Play services) and desktop (browser sign-in). */
export const hasSync = !isIOS;
