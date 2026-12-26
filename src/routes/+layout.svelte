<script lang="ts">
  import "../app.css";
  import { page } from "$app/state";
  import NavRail from "$lib/components/NavRail.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Toasts, { toast } from "$lib/components/Toasts.svelte";
  import { autoLibraryUpdate } from "$lib/autoLibraryUpdate.svelte";
  import ErrorLog from "$lib/components/ErrorLog.svelte";
  import { installAppLog, log } from "$lib/applog";
  import { isAndroid, isIOS, isIPad, isMobile } from "$lib/platform";
  import { api, errorText } from "$lib/api";
  import { invoke } from "@tauri-apps/api/core";
  import { swipeBack } from "$lib/swipeBack";
  import * as haptics from "$lib/haptics";
  import { settings } from "$lib/settings.svelte";
  import { downloads } from "$lib/downloads.svelte";
  import UpdateDialog from "$lib/components/UpdateDialog.svelte";
  import IosUpdateDialog from "$lib/components/IosUpdateDialog.svelte";
  import { iosUpdate } from "$lib/iosUpdate.svelte";
  import Onboarding from "$lib/components/Onboarding.svelte";
  import BackupProgressDialog from "$lib/components/BackupProgressDialog.svelte";
  import BackupImportDialog from "$lib/components/BackupImportDialog.svelte";
  import LegacyImportDialog from "$lib/components/LegacyImportDialog.svelte";
  import { legacyImport } from "$lib/legacyImport.svelte";
  import { onboarding } from "$lib/onboarding.svelte";
  import { updater } from "$lib/updater.svelte";
  import { applyTheme } from "$lib/theme/apply";
  import { onMount, tick, untrack } from "svelte";
  import { afterNavigate, goto, onNavigate, preloadCode } from "$app/navigation";
  import { sync } from "$lib/sync.svelte";
  import { navState } from "$lib/scrollRestore";
  import { updatesBadge } from "$lib/updatesBadge.svelte";
  import { appLock } from "$lib/appLock.svelte";
  import AppLock from "$lib/components/AppLock.svelte";
  import { startUsageTracking } from "$lib/usage.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { handleAndroidBack } from "$lib/androidBack";
  import { firstScreen } from "$lib/firstScreen";

  let { children } = $props();

  onMount(() => {
    api.logBreadcrumb("layout mounted");
    startUsageTracking();
    handleAndroidBack();
    // The window starts hidden (tauri.conf.json) so it never flashes white; the splash in
    // app.html is already painted by now, so show it.
    getCurrentWindow()
      .show()
      .then(() => api.logBreadcrumb("window shown"))
      .catch((e) => api.logBreadcrumb(`window show failed: ${e}`));
    const shownAt = performance.now();
    settings.load().then(async () => {
      api.logBreadcrumb("settings loaded");
      appLock.start();
      // Updated from the old Kotlin Kizuna: move its library in first (it skips onboarding).
      legacyImport.run().then((moved) => { if (!moved) onboarding.checkFirstRun(); });
      await tick();
      if (isMobile) {
        // The splash is up from the tap: fade it as soon as the library has its titles
        // (no minimum, 2026-12-10), capped in case the app starts on another screen.
        await Promise.race([firstScreen, new Promise((r) => setTimeout(r, 800))]);
      } else {
        // Startup is quicker than a blink, so hold the splash long enough to be seen (asked
        // 2026-11-26: ~0.8 s). The app keeps loading underneath; nothing waits on this.
        const SPLASH_MIN_MS = 800;
        await new Promise((r) => setTimeout(r, Math.max(0, SPLASH_MIN_MS - (performance.now() - shownAt))));
      }
      // Android: MainActivity keeps the system splash up until this is set, then fades it out.
      (window as Window & { __kizunaReady?: boolean }).__kizunaReady = true;
      (window as Window & { KizunaStart?: { ready(): void } }).KizunaStart?.ready();
      if (isAndroid) {
        // Background library update (LibraryWorker); keeps an existing schedule's timing.
        const v = settings.values;
        api.scheduleLibraryUpdates(v.libraryUpdateHours, v.updateOnlyWifi, v.updateOnlyCharging).catch(() => {});
        api.scheduleBackups(v.autoBackupHours).catch(() => {});
        // Notifications open a screen through this (MainActivity.openPendingRoute).
        (window as Window & { __kizunaNavigate?: (r: string) => void }).__kizunaNavigate = (r) => goto(r);
      }
      const splash = document.getElementById("splash");
      if (splash) {
        splash.classList.add("hide");
        setTimeout(() => splash.remove(), 300);
      }
    });
    downloads.start();
    // Quiet update check shortly after start (skipped in dev builds).
    if (!import.meta.env.DEV) setTimeout(() => updater.check(true), 4000);
    // iPhone/iPad: a newer release in SideStore (at most every 12 hours).
    if (!import.meta.env.DEV) setTimeout(() => iosUpdate.check(), 5000);
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => applyTheme(settings.values.appTheme, settings.values.themeMode, settings.values.pureBlack);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  });

  $effect(() => {
    applyTheme(settings.values.appTheme, settings.values.themeMode, settings.values.pureBlack);
  });
  // Phones: native UI (status bar text/icons, the verification sheet, pickers) follows the same
  // Light/Dark choice; "system" leaves it to the phone.
  $effect(() => {
    if (!isMobile || !settings.loaded) return;
    const mode = settings.values.themeMode;
    untrack(() => api.appearanceSet(mode).catch(() => {}));
  });

  // The Updates tab's unread count: after each navigation and when the app comes back to the front.
  installAppLog();
  afterNavigate((nav) => {
    updatesBadge.refresh();
    // Sync: leaving a chapter (its position and read mark are saved by then).
    if (/^\/(manga-)?reader\//.test(nav.from?.url?.pathname ?? "") && !/^\/(manga-)?reader\//.test(nav.to?.url?.pathname ?? "")) sync.soon();
    log("info", `page ${nav.to?.url.pathname ?? "?"}${nav.to?.url.search ?? ""}`);
  });
  // Phones: load the readers' code once the app has started and the phone is idle, so the first
  // chapter opened from anywhere (title page, History, Updates) doesn't wait for it. Android reads
  // manga in its own reader, so only iOS needs that page. A few seconds in, so it never competes
  // with drawing the library.
  onMount(() => {
    if (!isMobile) return;
    const preload = () => {
      for (const page of isIOS ? ["/reader/0", "/manga-reader/0"] : ["/reader/0"]) preloadCode(page).catch(() => {});
    };
    const timer = setTimeout(() => {
      if ("requestIdleCallback" in window) requestIdleCallback(preload, { timeout: 2000 });
      else preload();
    }, 3000);
    return () => clearTimeout(timer);
  });

  // Phones: holding a link or cover started Chromium's drag-and-drop, which floats a grey box with
  // the link's text and URL (http://tauri.localhost/...) under the finger. Nothing here is dragged.
  onMount(() => {
    if (!isMobile) return;
    const noDrag = (e: DragEvent) => e.preventDefault();
    // WebKit only applies :active (the pressed tints, vite.config.js) where a touch listener sees the touch.
    const press = () => {};
    document.addEventListener("dragstart", noDrag);
    document.addEventListener("touchstart", press, { passive: true });
    return () => {
      document.removeEventListener("dragstart", noDrag);
      document.removeEventListener("touchstart", press);
    };
  });

  // Desktop and iPhone: automatic library updates while the app is open (Android's run in the background).
  onMount(() => (isAndroid ? undefined : autoLibraryUpdate.start((text) => toast(`Library update: ${text}`))));

  onMount(() => {
    const autoBackup = () => {
      const v = settings.values;
      if (settings.loaded && v.autoBackupHours > 0)
        api.backupAutoRun(v.autoBackupHours, v.autoBackupKeep).catch((e) => toast(`Automatic backup failed: ${errorText(e)}`, undefined, 9000));
    };
    // Settings load asynchronously: give them a moment before the first check.
    const first = setTimeout(autoBackup, 15000);
    // Sync once the start has settled.
    const firstSync = setTimeout(() => sync.auto(), 5000);
    const onVisible = () => {
      if (document.visibilityState !== "visible") return appLock.onHidden();
      appLock.onVisible();
      updatesBadge.refresh();
      autoBackup();
      sync.auto();
      // Not over a chapter being read: the next return elsewhere asks.
      if (!import.meta.env.DEV && !/^\/(manga-)?reader\//.test(location.pathname)) updater.checkOnReturn();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      clearTimeout(first);
      clearTimeout(firstSync);
      document.removeEventListener("visibilitychange", onVisible);
    };
  });

  // Android: More -> Secure screen (FLAG_SECURE on the activity window).
  $effect(() => {
    if (!isAndroid || !settings.loaded) return;
    const on = settings.values.secureScreen;
    untrack(() => invoke("secure_screen", { on }).catch(() => {}));
  });

  // Swipe back from the left edge on phones, except on the tab roots (nothing to go back to).
  const TAB_ROOTS = ["/", "/library", "/updates", "/history", "/browse", "/more"];
  const canSwipeBack = $derived(isMobile && !TAB_ROOTS.includes(page.url.pathname));

  // Page transitions on phones (View Transitions: iOS 18+; older iOS just switches pages).
  // Forward slides the new page in from the right, back slides it out; switching tabs
  // crossfades. Skipped after an edge swipe (the page already followed the finger), for
  // chapter switches inside a reader, and with Reduce Motion.
  let skipTransition = false;
  const isReader = (p: string) => p.startsWith("/reader") || p.startsWith("/manga-reader");
  onNavigate((nav) => {
    const fromPath = nav.from?.url?.pathname ?? "";
    navState.fromChapterId = isReader(fromPath) && nav.from?.params?.chapterId ? Number(nav.from.params.chapterId) : null;
    const skip = skipTransition;
    skipTransition = false;
    const doc = document as Document & { startViewTransition?: (cb: () => Promise<void>) => unknown };
    // Not on Android: its WebView shows every transition snapshot black for its first frame or two
    // (seen frame by frame in screen recordings of tab switches and back navigation), and no CSS
    // hid it. Switching instantly, as Android apps' tabs do, beats a black flash each time.
    if (!isMobile || isAndroid || skip || !doc.startViewTransition || !nav.from || !nav.to) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const from = nav.from.url.pathname;
    const to = nav.to.url.pathname;
    // The startup redirect (/ -> /library) runs under the splash: a transition there froze a
    // snapshot of the splash and showed it again after the splash had faded (Android).
    if (from === "/") return;
    if (isReader(from) && isReader(to)) return;
    if (from === to && nav.from.url.search === nav.to.url.search) return;
    const tabSwitch = TAB_ROOTS.includes(from) && TAB_ROOTS.includes(to);
    document.documentElement.dataset.nav = tabSwitch ? "fade" : nav.type === "popstate" && (nav.delta ?? -1) < 0 ? "back" : "forward";
    return new Promise<void>((resolve) => {
      doc.startViewTransition!(async () => {
        resolve();
        await nav.complete;
      });
    });
  });
  function swipedBack() {
    haptics.impact("soft");
    skipTransition = true;
    history.back();
  }

  // The reader is full-window, no rail.
  const immersive = $derived(page.url.pathname.startsWith("/reader") || page.url.pathname.startsWith("/manga-reader"));
  // Phones: a title or a source takes the whole screen too, without the tab bar. iPads keep their rail.
  const bare = $derived(isMobile && !isIPad && !immersive && /^\/(novel|browse)\/./.test(page.url.pathname));
</script>

{#if settings.loaded}
  <div class="shell" class:immersive>
    {#if settings.values.incognito && !immersive}
      <!-- like Android's banner: never forget nothing is being saved (not in the full-window readers) -->
      <!-- clicking the bar turns it off (tooltip + hover tint are the hint) -->
      <button class="incognito-bar" title="{isMobile ? "Tap" : "Click"} to turn off incognito mode" onclick={() => settings.set("incognito", false)}>
        <span class="inc-msg">
          <Icon name="visibility_off" size={15} />
          <b>Incognito mode</b>
        </span>
      </button>
    {/if}
    {#if settings.values.libraryDownloadedOnly && !immersive}
      <!-- Mihon's second strip: the library only shows titles with downloads. Stacks under incognito. -->
      <button class="incognito-bar downloaded-bar" title="{isMobile ? "Tap" : "Click"} to turn off Downloaded only" onclick={() => settings.set("libraryDownloadedOnly", false)}>
        <span class="inc-msg">
          <Icon name="download" size={15} />
          <b>Downloaded only</b>
        </span>
      </button>
    {/if}
    <div class="app" class:immersive>
      {#if !immersive && !bare}<NavRail />{/if}
      <main class:bare use:swipeBack={{ enabled: canSwipeBack, onBack: swipedBack }}>{@render children()}</main>
    </div>
  </div>
{/if}
{#if settings.loaded && onboarding.open}<Onboarding />{/if}
{#if settings.loaded && appLock.locked}<AppLock />{/if}
<BackupImportDialog />
<BackupProgressDialog />
<LegacyImportDialog />
<Toasts aboveTabs={isMobile && !immersive && !bare} />
<UpdateDialog />
<IosUpdateDialog />
<!-- The on-screen error log is for test builds; published APKs are built with VITE_SHIP=1. -->
{#if isMobile && !import.meta.env.VITE_SHIP}<ErrorLog />{/if}

<style>
  /* Pinned to the viewport (inset: 0) rather than 100dvh: on iOS 17 a height in dvh could stay
     short of the screen after launch, leaving the web view's background showing below the app.
     Safe areas: notch/status bar on top (bottom is handled by the tab bar). The readers draw
     under the status bar and pad their own bars, so they get no top padding here. All insets
     are 0 on desktop. */
  .shell {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    padding-top: var(--safe-top);
    padding-left: var(--safe-left);
    padding-right: var(--safe-right);
    box-sizing: border-box;
  }
  .shell.immersive { padding-top: 0; }
  /* Phones on their side: the pages' own 16px margin counts towards the camera's or notch's gap. */
  :global(html.mobile) .shell:not(.immersive) {
    padding-left: max(0px, var(--safe-left) - 16px);
    padding-right: max(0px, var(--safe-right) - 16px);
  }
  /* iPhone on its side: the readers reach both edges and keep their own bars and text clear of the notch. */
  :global(html.ios) .shell.immersive { padding-left: 0; padding-right: 0; }
  .app {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  /* Phones: the rail becomes a bottom tab bar (NavRail.svelte), like the Android app. */
  @media (max-width: 600px) {
    .app { flex-direction: column-reverse; }
    main { height: auto; flex: 1; min-height: 0; }
  }
  .incognito-bar {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 14px;
    height: 26px;
    padding: 0 16px;
    width: 100%;
    border: none;
    background: var(--tertiary-container, var(--secondary-container));
    color: var(--on-tertiary-container, var(--on-secondary-container));
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .incognito-bar:hover { background: color-mix(in srgb, currentColor 10%, var(--tertiary-container, var(--secondary-container))); }
  .downloaded-bar { background: var(--primary); color: var(--on-primary); }
  .downloaded-bar:hover { background: color-mix(in srgb, currentColor 10%, var(--primary)); }
  .inc-msg { display: inline-flex; align-items: center; gap: 8px; min-width: 0; }
  .inc-msg b { font-weight: 600; white-space: nowrap; }
  main {
    flex: 1;
    min-width: 0;
    height: 100%;
    background: var(--background);
    view-transition-name: page;
  }

  main.bare { box-sizing: border-box; padding-bottom: var(--safe-bottom); }

  /* Page transitions (phones): only the page area moves; the tab bar and the rest stay put. */
  /* The root isn't captured at all: the tab bar and status strip stay live instead of being
     swapped for a snapshot. */
  :global(:root) { view-transition-name: none; }
  /* A tap during the slide reaches the page instead of being swallowed by the snapshots. */
  :global(::view-transition) { pointer-events: none; }
  :global(::view-transition-old(page)),
  :global(::view-transition-new(page)) {
    animation-duration: 260ms;
    animation-timing-function: cubic-bezier(0.2, 0, 0, 1);
    animation-fill-mode: both;
  }
  :global(html[data-nav="forward"]::view-transition-old(page)) { animation-name: vt-out-left; }
  :global(html[data-nav="forward"]::view-transition-new(page)) { animation-name: vt-in-right; }
  :global(html[data-nav="back"]::view-transition-old(page)) { animation-name: vt-out-right; z-index: 1; }
  :global(html[data-nav="back"]::view-transition-new(page)) { animation-name: vt-in-left; }
  :global(html[data-nav="fade"]::view-transition-old(page)) { animation: vt-fade-out 150ms ease both; }
  :global(html[data-nav="fade"]::view-transition-new(page)) { animation: vt-fade-in 150ms ease both; }
  @keyframes -global-vt-in-right { from { transform: translateX(100%); } }
  @keyframes -global-vt-out-left { to { transform: translateX(-25%); opacity: 0.6; } }
  @keyframes -global-vt-in-left { from { transform: translateX(-25%); opacity: 0.6; } }
  @keyframes -global-vt-out-right { to { transform: translateX(100%); } }
  @keyframes -global-vt-fade-out { to { opacity: 0; } }
  @keyframes -global-vt-fade-in { from { opacity: 0; } }
</style>
