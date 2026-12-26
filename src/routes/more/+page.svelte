<script lang="ts">
  import { sync } from "$lib/sync.svelte";
  import { goBack } from "$lib/androidBack";
  import { getVersion } from "@tauri-apps/api/app";
  import { api, errorText, type AutoBackup, type Category } from "$lib/api";
  import { formatDate, formatTime } from "$lib/format";
  import { appLock } from "$lib/appLock.svelte";
  import { iosUpdate } from "$lib/iosUpdate.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ThemePicker from "$lib/components/ThemePicker.svelte";
  import { DATE_FORMATS, formatDateWith } from "$lib/format";
  import { settings } from "$lib/settings.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { downloads } from "$lib/downloads.svelte";
  import { backupImport } from "$lib/backupImport.svelte";
  import { backupCreate, libraryExport } from "$lib/backupCreate.svelte";
  import { downloadLocation } from "$lib/downloadLocation.svelte";
  import { onboarding } from "$lib/onboarding.svelte";
  import { updater } from "$lib/updater.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { mangaEngine } from "$lib/mangaEngine.svelte";
  import { hasSync, isAndroid, isMobile, isIOS } from "$lib/platform";
  import Dialog from "$lib/components/Dialog.svelte";
  import Select from "$lib/components/Select.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { renderReleaseNotes } from "$lib/releaseNotes";
  import FeedbackDialog from "$lib/components/FeedbackDialog.svelte";
  import { page } from "$app/state";
  import StatsSummary from "$lib/components/StatsSummary.svelte";
  import { loadStats } from "$lib/statsView";
  import { duration } from "$lib/stats";

  // Release notes, issues and links: the iOS build lives in its own repo.
  // Android's releases (and its updater) live in ohimeee/Kizuna, where the old Kotlin app lived.
  const REPO_NAME = isAndroid ? "ohimeee/Kizuna" : isMobile ? "ohimeee/Kizuna-iOS" : "ohimeee/Kizuna-Desktop";
  const REPO = `https://github.com/${REPO_NAME}`;
  const ANDROID = "https://github.com/ohimeee/Kizuna";
  const KOFI = "https://ko-fi.com/kizunaorg";
  const SITE = "https://kizunaorg.github.io";

  /** "iOS 18.2" / "iPadOS 18.2" from the user agent ("CPU iPhone OS 18_2 like Mac OS X"). */
  function iosVersion() {
    const m = navigator.userAgent.match(/OS (\d+)_(\d+)(?:_(\d+))? like Mac OS X/);
    const os = /iPad|Macintosh/.test(navigator.userAgent) ? "iPadOS" : "iOS";
    return m ? `${os} ${m[1]}.${m[2]}${m[3] ? `.${m[3]}` : ""}` : os;
  }

  function androidVersion() {
    const m = navigator.userAgent.match(/Android ([\d.]+)/);
    return m ? `Android ${m[1]}` : "Android";
  }

  /** "Windows 11 (build 26300)": Windows 11 still reports NT 10.0, so ask for the platform version. */
  async function windowsVersion(): Promise<string> {
    const uaData = (navigator as unknown as { userAgentData?: { getHighEntropyValues(h: string[]): Promise<{ platformVersion?: string }> } }).userAgentData;
    try {
      const v = (await uaData?.getHighEntropyValues(["platformVersion"]))?.platformVersion;
      if (v) return parseInt(v, 10) >= 13 ? "Windows 11" : "Windows 10";
    } catch { /* fall through */ }
    return /Windows NT 10/.test(navigator.userAgent) ? "Windows 10 or 11" : "Windows";
  }

  // Report a problem / suggest an idea: an in-app form (FeedbackDialog) that sends via GitHub.
  // Categories for the Library page ("Leave out these categories") and Downloads ("Only these
  // categories"): loaded whenever one of those shows.
  let categories = $state<Category[]>([]);
  $effect(() => {
    if (shows("library") || shows("downloads")) untrack(() => api.categoriesList().then((c) => (categories = c)).catch(() => {}));
  });

  const UPDATE_INTERVALS: [number, string][] = [[0, "Off"], [6, "Every 6 hours"], [12, "Every 12 hours"], [24, "Daily"], [48, "Every 2 days"], [168, "Weekly"]];
  async function setUpdateHours(hours: number) {
    settings.set("libraryUpdateHours", hours);
    await reschedule();
  }
  async function setUpdateRule(key: "updateOnlyWifi" | "updateOnlyCharging", on: boolean) {
    settings.set(key, on);
    await reschedule();
  }
  async function reschedule() {
    const v = settings.values;
    await api.scheduleLibraryUpdates(v.libraryUpdateHours, v.updateOnlyWifi, v.updateOnlyCharging).catch((e) => toast(`Couldn't change automatic updates: ${e}`));
  }
  const SKIP_RULES: ["updateSkipCompleted" | "updateSkipUnread" | "updateSkipUnstarted" | "updateSkipNotDue", string][] = [
    ["updateSkipCompleted", "Completed"],
    ["updateSkipUnread", "With unread chapters"],
    ["updateSkipUnstarted", "Not started"],
    // The day a new chapter is predicted from past releases (Updates → Upcoming shows it).
    ["updateSkipNotDue", "Not expected to update yet"],
  ];

  // Android: battery optimisation can stop background updates; offer to turn it off for us.
  let batteryOptimized = $state(false);
  async function checkBattery() {
    if (isAndroid) batteryOptimized = await invoke<boolean>("battery_optimized").catch(() => false);
  }
  onMount(() => {
    checkBattery();
    // Coming back from the system dialog: see what was picked.
    const onVisible = () => document.visibilityState === "visible" && checkBattery();
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  });

  let clearingCookies = $state(false);
  async function clearCookies() {
    clearingCookies = true;
    try {
      await invoke("cookies_clear");
      toast("Cookies cleared");
    } catch (e) {
      toast(`Couldn't clear cookies: ${e}`);
    } finally {
      clearingCookies = false;
    }
  }

  let reindexing = $state(false);
  async function reindexDownloads() {
    reindexing = true;
    try {
      const [forgotten, found] = await api.downloadsReindex();
      const parts = [found && `found ${found} on disk`, forgotten && `removed ${forgotten} missing`].filter(Boolean);
      toast(parts.length ? `Downloads reindexed: ${parts.join(", ")}` : "Downloads are already up to date");
    } catch (e) {
      toast(`Couldn't reindex: ${e}`);
    } finally {
      reindexing = false;
    }
  }

  // Image cache, Clear database, per-series reset (More -> Data and storage).
  let cacheBytes = $state<number | null>(null);
  $effect(() => {
    if (shows("data")) untrack(() => api.imageCacheSize().then((b) => (cacheBytes = b)).catch(() => {}));
  });
  const sizeText = (b: number) => (b < 1048576 ? `${Math.max(0, Math.round(b / 1024))} KB` : `${(b / 1048576).toFixed(b < 10485760 ? 1 : 0)} MB`);
  async function clearImageCache() {
    await api.imageCacheClear().catch((e) => toast(`Couldn't clear the cache: ${e}`));
    cacheBytes = await api.imageCacheSize().catch(() => 0);
    toast("Image cache cleared");
  }
  let clearDbOpen = $state(false);

  // Logs (More -> Data and storage): src-tauri/src/applog.rs.
  let logBytes = $state<number | null>(null);
  $effect(() => {
    if (shows("data")) untrack(() => api.logSize().then((b) => (logBytes = b)).catch(() => {}));
  });
  async function shareLogs() {
    try {
      if (isAndroid) {
        await api.logShare(await envLine());
      } else {
        await navigator.clipboard.writeText(`${await envLine()}\n\n${await api.logRead()}`);
        toast("Logs copied");
      }
    } catch (e) {
      toast(`Couldn't share the logs: ${errorText(e)}`);
    }
  }
  async function clearLogs() {
    await api.logClear().catch(() => {});
    logBytes = 0;
    toast("Logs cleared");
  }

  /** App lock: turning it on needs a screen lock on the phone and one successful unlock. */
  async function toggleAppLock(e: Event) {
    const box = e.target as HTMLInputElement;
    const on = box.checked;
    box.checked = settings.values.appLock; // until confirmed
    if (!on) {
      if (await appLock.authenticate()) settings.set("appLock", false);
      return;
    }
    if (!(await invoke<boolean>("app_lock_available").catch(() => false))) {
      toast("Set a screen lock (PIN, pattern or password) in Android settings first");
      return;
    }
    if (await appLock.authenticate()) settings.set("appLock", true);
  }

  // Automatic backups: the list (Save elsewhere / Restore).
  let autoOpen = $state(false);
  let autoList = $state<AutoBackup[]>([]);
  async function openAutoBackups() {
    autoList = await api.backupAutoList().catch(() => []);
    autoOpen = true;
  }
  async function backupNow() {
    try {
      await api.backupAutoRun(settings.values.autoBackupHours, settings.values.autoBackupKeep, true);
      toast("Backup made");
    } catch (e) {
      toast(`Couldn't back up: ${errorText(e)}`);
    }
    autoList = await api.backupAutoList().catch(() => []);
  }
  async function saveAuto(b: AutoBackup) {
    try {
      let path: string | undefined;
      if (!isAndroid) {
        const { save } = await import("@tauri-apps/plugin-dialog");
        const chosen = await save({ defaultPath: b.name, filters: [{ name: "Kizuna backup", extensions: ["tachibk"] }] });
        if (!chosen) return;
        path = chosen;
      }
      if (await api.backupAutoSave(b.name, path)) toast("Backup saved");
    } catch (e) {
      toast(`Couldn't save: ${errorText(e)}`);
    }
  }
  async function restoreAuto(b: AutoBackup) {
    autoOpen = false;
    try {
      await backupImport.runBytes(await api.backupAutoRead(b.name));
    } catch (e) {
      toast(`Couldn't restore: ${errorText(e)}`);
    }
  }
  let clearDbKeepRead = $state(true);
  async function clearDatabase() {
    clearDbOpen = false;
    try {
      const n = await api.databaseClearUnlisted(clearDbKeepRead);
      toast(n ? `Removed ${n} title${n === 1 ? "" : "s"} that weren't in your library` : "Nothing to clear");
    } catch (e) {
      toast(`Couldn't clear: ${e}`);
    }
  }
  function resetSeriesSettings() {
    settings.set("mangaModeBySeries", {});
    settings.set("excludedScanlators", {});
    toast("Per-series reader modes and hidden groups reset");
  }

  let feedbackOpen = $state(false);
  let feedbackKind = $state<"bug" | "idea">("bug");
  let env = $state("");
  async function envLine() {
    return isAndroid
      ? `Kizuna for Android ${version} · ${androidVersion()}`
      : isMobile
        ? `Kizuna for iOS ${version} · ${iosVersion()}`
        : `Kizuna Desktop ${version} · ${await windowsVersion()}`;
  }
  async function openIssue(kind: "bug" | "idea") {
    env = await envLine();
    feedbackKind = kind;
    feedbackOpen = true;
  }

  // What's new: this version's release notes from GitHub, in the same format as the update dialog.
  let whatsNewOpen = $state(false);
  let whatsNew = $state<{ html: string } | { error: string } | null>(null);
  async function showWhatsNew() {
    whatsNewOpen = true;
    if (whatsNew && "html" in whatsNew) return;
    whatsNew = null;
    try {
      const r = await fetch(`https://api.github.com/repos/${REPO_NAME}/releases/tags/v${version}`);
      if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
      const body = ((await r.json()) as { body?: string }).body ?? "";
      whatsNew = { html: renderReleaseNotes(body) || "<p>No notes for this version.</p>" };
    } catch {
      whatsNew = { error: "Couldn't load the notes. Check your internet connection, or read them on GitHub." };
    }
  }

  // iPhone/iPad: updates come from SideStore; this only says whether a newer release is out.
  let iosChecking = $state(false);
  async function checkIosUpdates() {
    iosChecking = true;
    const found = await iosUpdate.check(true);
    iosChecking = false;
    if (!found) toast("You're on the latest version");
  }

  async function checkUpdates() {
    const found = await updater.check();
    if (!found) toast(updater.lastError ? "Couldn't check for updates" : "You're on the latest version");
  }
  import { onMount, untrack } from "svelte";

  let version = $state("");
  onMount(async () => (version = await getVersion()));
  onMount(() => { if (hasSync) void sync.refresh(); });
  onMount(() => {
    if (!isMobile) {
      mangaEngine.refresh();
      downloadLocation.refresh();
    }
  });

  const mb = (bytes: number) => `${Math.round(bytes / 1048576)} MB`;
  const engine = $derived(mangaEngine.status);

  // Phones get Android's More screen: a menu (logo, toggles, rows) whose entries open one part
  // of this page at a time (/more?section=...). Desktop and iPad keep the single wide page.
  let width = $state(typeof window === "undefined" ? 1024 : window.innerWidth);
  // Android keeps its menu when turned sideways too.
  const phone = $derived(isAndroid || (isMobile && width <= 600));
  type Section = "settings" | "appearance" | "library" | "downloads" | "browse" | "security" | "data" | "about" | "help";
  const SECTION_TITLES: Record<Section, string> = {
    settings: "Settings",
    appearance: "Appearance",
    library: "Library",
    downloads: "Downloads",
    browse: "Browse",
    security: "Security and privacy",
    data: "Data and storage",
    about: "About",
    help: "Help",
  };
  /** Phones: Settings is a list of these pages, as on Android (key, icon, title, what's inside).
   *  Data and storage isn't here: the More menu has its own row for it. */
  const SETTINGS_PAGES: [Section, string, string, string][] = [
    ["appearance", "palette", "Appearance", "Theme, dates and times"],
    ["library", "local_library", "Library", "Categories and automatic updates"],
    ["downloads", "download", "Downloads", "Automatic downloads, Wi-Fi, deleting read chapters"],
    ["browse", "explore", "Browse", "Source listings"],
    ...(isAndroid ? ([["security", "lock", "Security and privacy", "App lock, secure screen, notifications"]] as [Section, string, string, string][]) : []),
  ];
  const section = $derived(page.url.searchParams.get("section") as Section | null);

  /** Desktop's sidebar: the page's sections (id, icon, label), in page order. */
  const SIDE: [string, string, string][] = [
    ["stats", "query_stats", "Overview"],
    ["appearance", "palette", "Appearance"],
    ["library", "local_library", "Library"],
    ["downloads", "download", "Downloads"],
    ["browse", "explore", "Browse"],
    ["data", "storage", "Data and storage"],
    ["manga", "auto_stories", "Manga"],
    ["about", "info", "About"],
    ["help", "help", "Help & support"],
  ];
  let activeSide = $state("stats");
  let scrollEl = $state<HTMLElement>();
  function jumpTo(id: string) {
    activeSide = id;
    document.getElementById(`sec-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" });
  }
  // Marks the section at the top of the page while scrolling.
  function onScroll() {
    if (phone || !scrollEl) return;
    const top = scrollEl.getBoundingClientRect().top + 80;
    let current = SIDE[0][0];
    for (const [id] of SIDE) {
      const el = document.getElementById(`sec-${id}`);
      if (el && el.getBoundingClientRect().top <= top) current = id;
    }
    // At the very bottom the last sections can't reach the top: mark the last one.
    if (scrollEl.scrollTop + scrollEl.clientHeight >= scrollEl.scrollHeight - 4) current = SIDE[SIDE.length - 1][0];
    activeSide = current;
  }
  /** Whether a block of the wide page shows: always on desktop, only its section on phones. */
  const shows = (s: Section) => !phone || section === s;
  const queueText = $derived(
    downloads.count ? `${downloads.paused ? "Paused" : "Downloading"} · ${downloads.count} remaining` : "",
  );

  // Subtitle of the phone menu's Statistics row, like "340 chapters read · 1h 20m today".
  let statsText = $state("");
  $effect(() => {
    if (!phone || section) return;
    untrack(() =>
      loadStats()
        .then((v) => {
          const today = v.today.novel + v.today.manga + v.today.other;
          const n = v.lib.chaptersRead;
          statsText = `${n.toLocaleString()} ${n === 1 ? "chapter" : "chapters"} read · ${duration(today)} today`;
        })
        .catch(() => {}),
    );
  });

  let removeDialog = $state(false);
  function removeEngine() {
    removeDialog = false;
    mangaEngine.remove();
  }

</script>

<svelte:window bind:innerWidth={width} />

<div class="screen">
  {#if phone && section}
    <header class="top-bar">
      <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
      <h1>{SECTION_TITLES[section] ?? "More"}</h1>
    </header>
  {:else if !phone}
    <header class="top-bar"><h1>More</h1></header>
  {/if}
  <div class="scroll" bind:this={scrollEl} onscroll={onScroll}>
    <div class="content" class:phone class:wide={!phone}>
      {#if !phone}
        <!-- Desktop: the sections of this one long page, kept in view; the current one is marked. -->
        <nav class="side" aria-label="More sections">
          {#each SIDE as [id, icon, label] (id)}
            <button class="side-item" class:on={activeSide === id} onclick={() => jumpTo(id)}>
              <Icon name={icon} size={20} /><span>{label}</span>
            </button>
          {/each}
        </nav>
      {/if}
      {#if phone && !section}
        <!-- Android's More: logo, toggles, then rows -->
        <div class="hero"><img src="/logo.png" alt="Kizuna" /></div>
        <section class="menu">
          <label class="row link toggle">
            <Icon name="cloud_off" />
            <span class="two-line"><span>Downloaded only</span><span class="body-small muted">Filters all entries in your library</span></span>
            <input type="checkbox" checked={settings.values.libraryDownloadedOnly} onchange={(e) => settings.set("libraryDownloadedOnly", (e.target as HTMLInputElement).checked)} />
            <span class="switch"></span>
          </label>
          <label class="row link toggle">
            <Icon name="eyeglasses" />
            <span class="two-line"><span>Incognito mode</span><span class="body-small muted">Pauses reading history</span></span>
            <input type="checkbox" checked={settings.values.incognito} onchange={(e) => settings.set("incognito", (e.target as HTMLInputElement).checked)} />
            <span class="switch"></span>
          </label>
        </section>
        <section class="menu">
          <a class="row link" href="/more/downloads">
            <Icon name="download" />
            <span class="two-line"><span>Download queue</span>{#if queueText}<span class="body-small muted">{queueText}</span>{/if}</span>
          </a>
          <a class="row link" href="/more/categories"><Icon name="label" /><span>Categories</span></a>
          <a class="row link" href="/more/stats">
            <Icon name="query_stats" />
            <span class="two-line"><span>Statistics</span>{#if statsText}<span class="body-small muted">{statsText}</span>{/if}</span>
          </a>
          {#if hasSync}
          <a class="row link" href="/more/sync">
            <Icon name="sync" />
            <span class="two-line"><span>Sync</span><span class="body-small muted">{sync.status?.enabled ? "On, through Google Drive" : "Between your devices"}</span></span>
          </a>
          {/if}
          <a class="row link" href="/more?section=data"><Icon name="storage" /><span>Data and storage</span></a>
        </section>
        <section class="menu">
          <a class="row link" href="/more?section=settings"><Icon name="settings" /><span>Settings</span></a>
          <button class="row link btn-row" onclick={() => openUrl(KOFI)}><Icon name="volunteer_activism" /><span>Support Us</span></button>
          {#if isAndroid}
          <button class="row link btn-row" disabled={updater.checking} onclick={checkUpdates}>
            <Icon name="update" /><span>{updater.checking ? "Checking…" : "Check for updates"}</span>
          </button>
          {/if}
          <a class="row link" href="/more?section=about"><Icon name="info" /><span>About</span></a>
          <a class="row link" href="/more?section=help"><Icon name="help" /><span>Help</span></a>
        </section>
      {/if}
      {#if !phone}
      <section>
        <label class="row link toggle">
          <Icon name="visibility_off" />
          <span class="two-line"><span>Incognito mode</span><span class="body-small muted">Pauses reading history: what you read isn't saved to History, progress or read marks</span></span>
          <input type="checkbox" checked={settings.values.incognito} onchange={(e) => settings.set("incognito", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
      </section>

      <section id="sec-stats">
        <h2 class="label-large">Your stats</h2>
        <StatsSummary />
      </section>
      {/if}
      {#if phone && section === "settings"}
      <section class="menu">
        {#each SETTINGS_PAGES as [key, icon, label, sub] (key)}
          <a class="row link" href="/more?section={key}">
            <Icon name={icon} />
            <span class="two-line"><span>{label}</span><span class="body-small muted">{sub}</span></span>
          </a>
        {/each}
      </section>
      {/if}

      {#if shows("appearance")}
      <section id="sec-appearance">
        {#if !phone}<h2 class="label-large">Appearance</h2>{/if}
        <h3 class="group label-medium">Theme</h3>
        <ThemePicker />
        <h3 class="group label-medium">Dates and times</h3>
        <Select variant="row" icon="schedule" title="Date format" value={settings.values.dateFormat as string}
          options={DATE_FORMATS.map((f) => [f as string, `${f ? f : "Default"} (${formatDateWith(Date.now(), f)})`] as const)}
          onchange={(v) => settings.set("dateFormat", v)} />
        <Select variant="row" icon="schedule" title="Time format" value={settings.values.timeFormat as string}
          options={[["", "Follow language"], ["12", "12-hour"], ["24", "24-hour"]]}
          onchange={(v) => settings.set("timeFormat", v)} />
        <label class="row link toggle">
          <Icon name="history" />
          <span class="two-line"><span>Relative timestamps</span><span class="body-small muted">"Today" instead of "{formatDateWith(Date.now(), settings.values.dateFormat)}"</span></span>
          <input type="checkbox" checked={settings.values.relativeTimestamps} onchange={(e) => settings.set("relativeTimestamps", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        <h3 class="group label-medium">Tabs</h3>
        <label class="row link toggle">
          <Icon name="release_alert" />
          <span class="two-line"><span>Unread count on Updates</span><span class="body-small muted">A badge on the Updates tab</span></span>
          <input type="checkbox" checked={settings.values.showUpdatesBadge} onchange={(e) => settings.set("showUpdatesBadge", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
      </section>
      {/if}

      {#if shows("library")}
      <section id="sec-library">
        {#if !phone}<h2 class="label-large">Library</h2>{/if}
        <h3 class="group label-medium">Categories</h3>
        <a class="row link" href="/more/categories"><Icon name="label" /><span>Edit categories</span></a>
        {#if !phone && hasSync}
        <h3 class="group label-medium">Sync</h3>
        <a class="row link" href="/more/sync">
          <Icon name="sync" />
          <span class="two-line"><span>Sync between devices</span><span class="body-small muted">{sync.status?.enabled ? "On, through Google Drive" : "Library, progress and history, through your Google Drive"}</span></span>
        </a>
        {/if}
        {#if !isIOS}
        <h3 class="group label-medium">Automatic updates</h3>
        <Select variant="row" icon="refresh" title="Check for new chapters" description={isAndroid ? "Checks your library for new chapters, also while the app is closed" : "Checks your library for new chapters while Kizuna is open"}
          value={settings.values.libraryUpdateHours} options={UPDATE_INTERVALS} onchange={setUpdateHours} />
        {/if}
        {#if isAndroid}
        {#if settings.values.libraryUpdateHours > 0}
          <div class="auto-cats">
            <span class="body-small muted">Only run when:</span>
            <div class="chips">
              <button class="chip" class:on={settings.values.updateOnlyWifi} onclick={() => setUpdateRule("updateOnlyWifi", !settings.values.updateOnlyWifi)}>
                {#if settings.values.updateOnlyWifi}<Icon name="check" size={16} />{/if}On Wi-Fi
              </button>
              <button class="chip" class:on={settings.values.updateOnlyCharging} onclick={() => setUpdateRule("updateOnlyCharging", !settings.values.updateOnlyCharging)}>
                {#if settings.values.updateOnlyCharging}<Icon name="check" size={16} />{/if}Charging
              </button>
            </div>
          </div>
        {/if}
        {#if batteryOptimized && (settings.values.libraryUpdateHours > 0 || settings.values.autoDownloadNew)}
          <button class="row link btn-row" onclick={() => invoke("battery_allow")}>
            <Icon name="battery_alert" />
            <span class="two-line"><span>Allow background updates</span><span class="body-small muted">Battery optimisation can stop updates while the app is closed. Tap to turn it off for Kizuna.</span></span>
          </button>
        {/if}
        {/if}
        <h3 class="group label-medium">What an update checks</h3>
        <div class="auto-cats">
          <span class="body-small muted">Skip titles that are:</span>
          <div class="chips">
            {#each SKIP_RULES as [key, label] (key)}
              {@const on = settings.values[key]}
              <button class="chip" class:on onclick={() => settings.set(key, !on)}>{#if on}<Icon name="check" size={16} />{/if}{label}</button>
            {/each}
          </div>
        </div>
        {#if categories.length}
          <div class="auto-cats">
            <span class="body-small muted">Leave out these categories:</span>
            <div class="chips">
              {#each categories as c (c.id)}
                {@const on = settings.values.updateExcludeCategories.includes(c.id)}
                <button class="chip" class:on onclick={() => settings.set("updateExcludeCategories", on ? settings.values.updateExcludeCategories.filter((x) => x !== c.id) : [...settings.values.updateExcludeCategories, c.id])}>
                  {#if on}<Icon name="close" size={16} />{/if}{c.name}
                </button>
              {/each}
            </div>
          </div>
        {/if}
        <label class="row link toggle">
          <Icon name="refresh" />
          <span class="two-line"><span>Refresh covers and details</span><span class="body-small muted">Updates also fetch each title's cover, description and status (slower)</span></span>
          <input type="checkbox" checked={settings.values.updateRefreshDetails} onchange={(e) => settings.set("updateRefreshDetails", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
      </section>
      {/if}

      {#if shows("downloads")}
      <section id="sec-downloads">
        {#if !phone}<h2 class="label-large">Downloads</h2>{/if}
        <h3 class="group label-medium">Automatic downloads</h3>
        <label class="row link toggle">
          <Icon name="download" />
          <span class="two-line"><span>Download new chapters</span><span class="body-small muted">When an update finds new chapters, download them{isAndroid ? ", also while the app is closed" : ""}</span></span>
          <input type="checkbox" checked={settings.values.autoDownloadNew} onchange={(e) => settings.set("autoDownloadNew", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        {#if settings.values.autoDownloadNew && categories.length}
          <div class="auto-cats">
            <span class="body-small muted">{settings.values.autoDownloadCategories.length ? "Only these categories:" : "All categories (or pick some):"}</span>
            <div class="chips">
              {#each categories as c (c.id)}
                {@const on = settings.values.autoDownloadCategories.includes(c.id)}
                <button class="chip" class:on onclick={() => settings.set("autoDownloadCategories", on ? settings.values.autoDownloadCategories.filter((x) => x !== c.id) : [...settings.values.autoDownloadCategories, c.id])}>
                  {#if on}<Icon name="check" size={16} />{/if}{c.name}
                </button>
              {/each}
            </div>
          </div>
        {/if}
        <Select variant="row" icon="download" title="Download ahead while reading" description="Library titles: the next unread chapters"
          value={settings.values.downloadAhead} options={[[0, "Off"], ...[2, 3, 5, 10].map((n) => [n, `Next ${n} chapters`] as const)]}
          onchange={(v) => settings.set("downloadAhead", v)} />
        <h3 class="group label-medium">Network and storage</h3>
        <label class="row link toggle">
          <Icon name="folder_zip" />
          <span class="two-line"><span>Save as CBZ archive</span><span class="body-small muted">New manga downloads become one .cbz file per chapter, readable by other comic apps</span></span>
          <input type="checkbox" checked={settings.values.downloadAsCbz} onchange={(e) => settings.set("downloadAsCbz", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        <Select variant="row" icon="call_split" title="Parallel source downloads" description="Chapters from different sources download at once, one at a time per source"
          value={settings.values.downloadParallelSources} options={[1, 2, 3, 4, 5].map((n) => [n, n === 1 ? "1 source" : `${n} sources`] as const)}
          onchange={(v) => settings.set("downloadParallelSources", v)} />
        <Select variant="row" icon="burst_mode" title="Parallel page downloads" description="Pages of a manga chapter downloaded at once"
          value={settings.values.downloadParallelPages} options={[1, 2, 3, 4, 5].map((n) => [n, n === 1 ? "1 page" : `${n} pages`] as const)}
          onchange={(v) => settings.set("downloadParallelPages", v)} />
        <label class="row link toggle">
          <Icon name="delete" />
          <span class="two-line"><span>Delete after reading</span><span class="body-small muted">Removes a chapter's download once it's read and you leave it; bookmarked chapters stay</span></span>
          <input type="checkbox" checked={settings.values.deleteAfterRead} onchange={(e) => settings.set("deleteAfterRead", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        {#if isAndroid}
          <label class="row link toggle">
            <Icon name="wifi" />
            <span class="two-line"><span>Download only on Wi-Fi</span><span class="body-small muted">Downloads wait while you're on mobile data</span></span>
            <input type="checkbox" checked={settings.values.downloadOnlyWifi} onchange={(e) => settings.set("downloadOnlyWifi", (e.target as HTMLInputElement).checked)} />
            <span class="switch"></span>
          </label>
        {/if}
        <h3 class="group label-medium">Manage</h3>
        <a class="row link" href="/more/downloads">
          <Icon name="download" /><span>Download queue</span>
          {#if downloads.count}<span class="badge">{downloads.count}</span>{/if}
        </a>
        <button class="row link btn-row" disabled={reindexing} onclick={reindexDownloads}>
          <Icon name="manage_search" />
          <span class="two-line"><span>{reindexing ? "Reindexing…" : "Reindex downloads"}</span><span class="body-small muted">Matches the download marks to the files in the downloads folder</span></span>
        </button>
        <!-- iOS keeps downloads inside the app's own storage: no folder picker or Explorer -->
        {#if !isMobile}
        <div class="row location">
          <Icon name="folder" />
          <div class="loc-text">
            <span>Download location</span>
            <span class="body-small muted path" title={downloadLocation.path}>{downloadLocation.path}{downloadLocation.isDefault ? " (default)" : ""}</span>
          </div>
          <div class="loc-actions">
            <button class="btn text" onclick={() => downloadLocation.openFolder()}><Icon name="open_in_new" size={18} />Open</button>
            {#if !downloadLocation.isDefault}
              <button class="btn text" disabled={downloadLocation.moving} onclick={() => downloadLocation.reset()}>Use default</button>
            {/if}
            <button class="btn tonal" disabled={downloadLocation.moving} onclick={() => downloadLocation.choose()}>{downloadLocation.moving ? "Moving…" : "Change…"}</button>
          </div>
        </div>
        {/if}
      </section>
      {/if}

      {#if shows("browse")}
      <section id="sec-browse">
        {#if !phone}<h2 class="label-large">Browse</h2>{/if}
        <label class="row link toggle">
          <Icon name="visibility_off" />
          <span class="two-line"><span>Hide titles already in your library</span><span class="body-small muted">Source listings leave out what you've added</span></span>
          <input type="checkbox" checked={settings.values.browseHideInLibrary} onchange={(e) => settings.set("browseHideInLibrary", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        <Select variant="row" icon="public" title="DNS over HTTPS" description="Can help when your network blocks a site"
          value={settings.values.dohProvider} options={[["", "Off"], ["cloudflare", "Cloudflare"], ["google", "Google"], ["adguard", "AdGuard"]]}
          onchange={(v) => settings.set("dohProvider", v)} />
      </section>
      {/if}

      {#if shows("security") && isAndroid}
      <section id="sec-security">
        {#if !phone}<h2 class="label-large">Security and privacy</h2>{/if}
        <h3 class="group label-medium">App lock</h3>
        <label class="row link toggle">
          <Icon name="lock" />
          <span class="two-line"><span>App lock</span><span class="body-small muted">Fingerprint, face or your screen lock to open Kizuna</span></span>
          <input type="checkbox" checked={settings.values.appLock} onchange={toggleAppLock} />
          <span class="switch"></span>
        </label>
        {#if settings.values.appLock}
          <Select variant="row" icon="schedule" title="Lock after" value={settings.values.appLockAfter}
            options={[[0, "Every time"], [1, "1 minute away"], [5, "5 minutes away"], [10, "10 minutes away"], [30, "30 minutes away"]]}
            onchange={(v) => settings.set("appLockAfter", v)} />
        {/if}
        <h3 class="group label-medium">Privacy</h3>
        <label class="row link toggle">
          <Icon name="security" />
          <span class="two-line"><span>Secure screen</span><span class="body-small muted">No screenshots, and the app shows blank in recent apps</span></span>
          <input type="checkbox" checked={settings.values.secureScreen} onchange={(e) => settings.set("secureScreen", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        <label class="row link toggle">
          <Icon name="visibility_off" />
          <span class="two-line"><span>Hide notification content</span><span class="body-small muted">Update notifications say how many titles changed, not which</span></span>
          <input type="checkbox" checked={settings.values.hideNotificationContent} onchange={(e) => settings.set("hideNotificationContent", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
      </section>
      {/if}

      {#if shows("data")}
      <section id="sec-data">
        {#if !phone}<h2 class="label-large">Data and storage</h2>{/if}
        <h3 class="group label-medium">Backup and restore</h3>
        <button class="row link btn-row" disabled={backupCreate.creating} onclick={() => backupCreate.run()}>
          <Icon name="upload" /><span>{backupCreate.creating ? "Creating backup…" : "Create backup"}</span>
        </button>
        <button class="row link btn-row" disabled={backupImport.importing} onclick={() => backupImport.pick()}>
          <Icon name="settings_backup_restore" /><span>{backupImport.importing ? "Restoring…" : isAndroid ? "Restore backup" : "Import backup from the phone app"}</span>
        </button>
        <Select variant="row" icon="schedule" title="Automatic backups" description="Kept in the app; save one elsewhere to survive an uninstall"
          value={settings.values.autoBackupHours} options={[[0, "Off"], [12, "Every 12 hours"], [24, "Daily"], [48, "Every 2 days"], [168, "Weekly"]]}
          onchange={(v) => {
            settings.set("autoBackupHours", v);
            api.scheduleBackups(v).catch((e) => toast(`Couldn't change automatic backups: ${e}`));
          }} />
        <button class="row link btn-row" onclick={openAutoBackups}>
          <Icon name="history" /><span class="two-line"><span>Saved automatic backups</span><span class="body-small muted">Save one elsewhere, or restore from it</span></span>
        </button>
        <button class="row link btn-row" disabled={libraryExport.exporting} onclick={() => libraryExport.run()}>
          <Icon name="list" />
          <span class="two-line"><span>{libraryExport.exporting ? "Exporting…" : "Export library list"}</span><span class="body-small muted">A CSV of your titles, authors, sources and categories</span></span>
        </button>
        <h3 class="group label-medium">Storage</h3>
        <button class="row link btn-row" onclick={clearImageCache}>
          <Icon name="delete" />
          <span class="two-line"><span>Clear image cache</span><span class="body-small muted">Covers and pages kept for quick loading{cacheBytes !== null ? ` · ${sizeText(cacheBytes)}` : ""}</span></span>
        </button>
        <button class="row link btn-row" onclick={() => (clearDbOpen = true)}>
          <Icon name="storage" />
          <span class="two-line"><span>Clear database</span><span class="body-small muted">Forget titles you browsed but didn't add to your library</span></span>
        </button>
        {#if !isIOS}
          <button class="row link btn-row" disabled={clearingCookies} onclick={clearCookies}>
            <Icon name="cookie" />
            <span class="two-line"><span>Clear cookies</span><span class="body-small muted">Signs you out of sites; can help when a source keeps failing after a check</span></span>
          </button>
        {/if}
        <h3 class="group label-medium">Logs</h3>
        <label class="row link toggle">
          <Icon name="article" />
          <span class="two-line"><span>Verbose logging</span><span class="body-small muted">Also log pages opened and background jobs, not just errors</span></span>
          <input type="checkbox" checked={settings.values.verboseLogging} onchange={(e) => settings.set("verboseLogging", (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        <button class="row link btn-row" onclick={shareLogs}>
          <Icon name="share" />
          <span class="two-line"><span>{isAndroid ? "Share logs" : "Copy logs"}</span><span class="body-small muted">For a bug report. May name titles and sites you opened{logBytes ? ` · ${sizeText(logBytes)}` : ""}</span></span>
        </button>
        <button class="row link btn-row" onclick={clearLogs}>
          <Icon name="delete" /><span>Clear logs</span>
        </button>
        <h3 class="group label-medium">Reset</h3>
        <button class="row link btn-row" onclick={resetSeriesSettings}>
          <Icon name="restart_alt" />
          <span class="two-line"><span>Reset per-series settings</span><span class="body-small muted">Reader modes picked for single series, and hidden scanlator groups</span></span>
        </button>
      </section>
      {/if}

      {#if !isMobile}
      <section id="sec-manga">
        <h2 class="label-large">Manga</h2>
        <div class="row">
          <div class="engine-text">
            <span>Manga engine</span>
            <span class="body-small muted">
              {#if !engine}
                Checking…
              {:else if engine.dev}
                Using the development engine (KIZUNA_JAVA / KIZUNA_EXT_HOST_JAR)
              {:else if mangaEngine.busy === "installing"}
                {mangaEngine.done > 0 && mangaEngine.done >= mangaEngine.total ? "Installing…" : `Downloading… ${mb(mangaEngine.done)} of ${mb(mangaEngine.total)}`}
              {:else if mangaEngine.updateAvailable}
                Update available (version {engine.latest})
              {:else if engine.installed}
                On{engine.version ? ` · version ${engine.version}` : ""}. Add extensions in Browse → Manga.
              {:else}
                Runs Mihon extensions for manga. One-time {mb(engine.downloadSize)} download.
              {/if}
            </span>
          </div>
          {#if engine && !engine.dev}
            {#if mangaEngine.busy === "installing"}
              <div class="spinner small"></div>
            {:else if !engine.installed}
              <button class="btn" onclick={() => mangaEngine.install()}><Icon name="download" size={18} />Enable manga</button>
            {:else}
              <div class="engine-actions">
                {#if mangaEngine.updateAvailable}
                  <button class="btn" onclick={() => mangaEngine.install()}>Update</button>
                {/if}
                <button class="btn text" disabled={!!mangaEngine.busy} onclick={() => (removeDialog = true)}>Remove</button>
              </div>
            {/if}
          {/if}
        </div>
        {#if mangaEngine.busy === "installing"}
          <progress class="engine-progress" max={mangaEngine.total || 1} value={mangaEngine.done}></progress>
        {/if}
        {#if mangaEngine.error}
          <div class="body-small error-text">{mangaEngine.error}</div>
        {/if}
      </section>

      {/if}

      {#if shows("about")}
      <section id="sec-about">
        <h2 class="label-large">About</h2>
        {#if !isIOS}
        <!-- Kizuna's own About card: the mark, the name and what 絆 means, with the version and
             the links that leave the app (the site covers Android and Windows). -->
        <div class="about-card">
          <img src="/logo.png" alt="" />
          <div class="about-name">
            <span class="title-large">Kizuna</span>
            <span class="body-small muted"><span lang="ja">絆</span> means bond · {isAndroid ? "Android" : "Windows"} {version}</span>
          </div>
          <div class="about-pills">
            <button class="pill" onclick={() => openUrl(SITE)}><Icon name="public" size={18} />Website</button>
            <button class="pill" onclick={() => openUrl(REPO)}><Icon name="code" size={18} />GitHub</button>
            <button class="pill" onclick={() => openUrl(KOFI)}><Icon name="favorite" size={18} fill />Ko-fi</button>
          </div>
        </div>
        {:else}
        <div class="row"><span>Kizuna for iOS</span><span class="muted">{version}</span></div>
        {/if}
        <button class="row link btn-row" onclick={showWhatsNew}>
          <Icon name="article" /><span>What's new in {version}</span>
        </button>
        {#if isAndroid}
        <!-- in the More menu itself -->
        {:else if !isIOS}
        <button class="row link btn-row" disabled={updater.checking} onclick={checkUpdates}>
          <Icon name="update" /><span>{updater.checking ? "Checking…" : "Check for updates"}</span>
        </button>
        {:else}
        <button class="row link btn-row" disabled={iosChecking} onclick={checkIosUpdates}>
          <Icon name="update" /><span>{iosChecking ? "Checking…" : "Check for updates"}</span>
        </button>
        {/if}
        <button class="row link btn-row" onclick={() => (onboarding.open = true)}>
          <Icon name="explore" /><span>Onboarding guide</span>
        </button>
        {#if !isIOS}
        <button class="row link btn-row" onclick={() => openUrl(`${SITE}/privacy`)}>
          <Icon name="lock" /><span>Privacy policy</span>
        </button>
        {/if}
      </section>

      {/if}

      {#if shows("help")}
      <section id="sec-help">
        <h2 class="label-large">Help & support</h2>
        {#if !isIOS}
        <button class="row link btn-row" onclick={() => openUrl(`${SITE}/docs/getting-started`)}>
          <Icon name="menu_book" />
          <span class="two-line"><span>User guide</span><span class="body-small muted">Getting started, sources, sync and common problems</span></span>
          <Icon name="open_in_new" size={18} class="ext" />
        </button>
        {/if}
        <button class="row link btn-row" onclick={() => openIssue("bug")}>
          <Icon name="bug_report" />
          <span class="two-line"><span>Report a problem</span><span class="body-small muted">Tell us what went wrong; your app and {isAndroid ? "Android" : isMobile ? "iOS" : "Windows"} version are added for you</span></span>
        </button>
        <button class="row link btn-row" onclick={() => openIssue("idea")}>
          <Icon name="lightbulb" />
          <span class="two-line"><span>Suggest a feature or a source</span><span class="body-small muted">Ideas and sites you'd like to read from</span></span>
        </button>
        <button class="row link btn-row" onclick={() => openUrl(KOFI)}>
          <Icon name="favorite" fill />
          <span class="two-line"><span>Support Kizuna</span><span class="body-small muted">Tip the developer on Ko-fi. Nothing in the app changes or unlocks</span></span>
          <Icon name="open_in_new" size={18} class="ext" />
        </button>
        <button class="row link btn-row" onclick={() => openUrl(REPO)}>
          <Icon name="code" />
          <span class="two-line"><span>{isMobile ? "Kizuna" : "Kizuna Desktop"} on GitHub</span><span class="body-small muted">Source code and releases. A star helps others find it</span></span>
          <Icon name="open_in_new" size={18} class="ext" />
        </button>
        {#if !isAndroid}<button class="row link btn-row" onclick={() => openUrl(ANDROID)}>
          <Icon name="android" />
          <span class="two-line"><span>Kizuna for Android</span><span class="body-small muted">The phone app, with the same sources</span></span>
          <Icon name="open_in_new" size={18} class="ext" />
        </button>{/if}
        <div class="body-small muted note">
          Free and open source under the Apache 2.0 license. Reader fonts Lora, Nunito, Literata, Bitter, Atkinson Hyperlegible and OpenDyslexic are under the SIL Open Font License.
        </div>
      </section>
      {/if}
    </div>
  </div>
</div>


<FeedbackDialog bind:open={feedbackOpen} bind:kind={feedbackKind} {env} repo={REPO} />

<Dialog bind:open={whatsNewOpen} title="What's new in {version}" width={560}>
  {#if !whatsNew}
    <p class="body-medium muted">Loading…</p>
  {:else if "html" in whatsNew}
    <!-- renderReleaseNotes escapes all text before adding its own tags -->
    <div class="notes">{@html whatsNew.html}</div>
  {:else}
    <p class="body-medium">{whatsNew.error}</p>
  {/if}
  {#snippet actions()}
    <button class="btn text" onclick={() => openUrl(`${REPO}/releases/tag/v${version}`)}>View on GitHub</button>
    <button class="btn" onclick={() => (whatsNewOpen = false)}>Close</button>
  {/snippet}
</Dialog>

<Dialog bind:open={autoOpen} title="Automatic backups" width={460}>
  {#if autoList.length === 0}
    <p class="muted">None yet. {settings.values.autoBackupHours ? "The first one is made shortly after the app starts." : "Automatic backups are off."}</p>
  {:else}
    <div class="auto-list">
      {#each autoList as b (b.name)}
        <div class="auto-row">
          <span class="two-line"><span>{formatDate(b.date)} {formatTime(b.date)}</span><span class="body-small muted">{Math.max(1, Math.round(b.size / 1024))} KB</span></span>
          <button class="btn text" onclick={() => saveAuto(b)}>Save</button>
          <button class="btn text" onclick={() => restoreAuto(b)}>Restore</button>
        </div>
      {/each}
    </div>
  {/if}
  <div class="opt-row">Keep the newest
    <span class="push"><Select title="Backups to keep" value={settings.values.autoBackupKeep} options={[2, 3, 5, 10].map((n) => [n, `${n} backups`] as const)}
      onchange={(v) => settings.set("autoBackupKeep", v)} /></span>
  </div>
  {#snippet actions()}
    <button class="btn text" onclick={backupNow}>Back up now</button>
    <button class="btn" onclick={() => (autoOpen = false)}>Done</button>
  {/snippet}
</Dialog>

<Dialog bind:open={clearDbOpen} title="Clear database?">
  <p>Titles that aren't in your library are forgotten. Titles with downloaded chapters always stay.</p>
  <label class="opt-row"><input type="checkbox" bind:checked={clearDbKeepRead} /> Keep titles you've read (their history stays)</label>
  {#snippet actions()}
    <button class="btn text" onclick={() => (clearDbOpen = false)}>Cancel</button>
    <button class="btn" onclick={clearDatabase}>Clear</button>
  {/snippet}
</Dialog>

<Dialog bind:open={removeDialog} title="Remove the manga engine?">
  Your extensions and manga library stay, but manga won't open until you enable the engine again.
  {#snippet actions()}
    <button class="btn text" onclick={() => (removeDialog = false)}>Cancel</button>
    <button class="btn" onclick={removeEngine}>Remove</button>
  {/snippet}
</Dialog>

<style>
  .content { padding: 0 24px 32px; }
  /* Desktop: a sticky list of the sections on the left. */
  .content.wide { display: grid; grid-template-columns: 200px minmax(0, 1fr); column-gap: 32px; align-items: start; }
  .content.wide > :not(.side) { grid-column: 2; }
  .side {
    grid-column: 1; grid-row: 1 / span 40; position: sticky; top: 0;
    display: flex; flex-direction: column; gap: 2px; padding-top: 16px;
  }
  .side-item {
    display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 14px; border: none; border-radius: 20px;
    background: none; color: var(--on-surface-variant); font: inherit; font-size: 14px; font-weight: 500; text-align: left; cursor: pointer;
  }
  .side-item:hover { background: var(--surface-container-high); color: var(--on-surface); }
  .side-item.on { background: var(--secondary-container); color: var(--on-secondary-container); }
  .content.wide section { scroll-margin-top: 8px; }
  @media (max-width: 820px) {
    .content.wide { display: block; }
    .side { display: none; }
  }
  section { margin-bottom: 24px; }
  h2 { color: var(--primary); margin: 16px 0 8px; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 16px; min-height: 52px; }
  .auto-cats { display: flex; flex-direction: column; gap: 8px; padding: 0 0 12px 40px; }
  .auto-cats .chips { display: flex; flex-wrap: wrap; gap: 8px; }
  .auto-cats .chip { display: inline-flex; align-items: center; gap: 4px; height: 32px; padding: 0 12px; border-radius: 8px; border: 1px solid var(--outline); background: none; color: var(--on-surface-variant); font: inherit; font-size: 14px; font-weight: 500; }
  .auto-cats .chip.on { background: var(--secondary-container); border-color: transparent; color: var(--on-secondary-container); }
  .opt-row { display: flex; align-items: center; gap: 10px; padding: 8px 0; }
  /* Subheadings that group a settings page's rows (Mihon's preference categories). */
  .group { margin: 20px 16px 4px; color: var(--primary); }
  section > .group:first-child, section > h2 + .group { margin-top: 4px; }
  .auto-list { display: flex; flex-direction: column; margin-bottom: 8px; }
  .auto-row { display: flex; align-items: center; gap: 4px; min-height: 52px; }
  .auto-row .two-line { flex: 1; display: flex; flex-direction: column; }
  .opt-row .push { margin-left: auto; }
  .link { justify-content: flex-start; padding: 0 8px; border-radius: var(--radius-m); }
  .btn-row { width: 100%; border: none; background: none; text-align: left; }
  .link:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .location { justify-content: flex-start; padding: 0 8px; }
  .loc-text { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; padding: 6px 0; }
  .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .loc-actions { display: flex; gap: 8px; flex: none; }
  .engine-text { display: flex; flex-direction: column; gap: 2px; padding: 6px 0; }
  .engine-actions { display: flex; gap: 8px; }
  .spinner.small { width: 24px; height: 24px; border-width: 3px; }
  .engine-progress { width: 100%; height: 4px; accent-color: var(--primary); }
  .error-text { color: var(--error); }
  .toggle { cursor: pointer; }
  .toggle input { position: absolute; opacity: 0; pointer-events: none; }
  .switch {
    position: relative; width: 52px; height: 32px; flex: none; border-radius: 16px;
    background: var(--surface-container-highest); border: 2px solid var(--outline); transition: background 150ms;
  }
  .switch::after {
    content: ""; position: absolute; top: 6px; left: 6px; width: 16px; height: 16px; border-radius: 50%;
    background: var(--outline); transition: all 150ms var(--ease);
  }
  .toggle input:checked + .switch { background: var(--primary); border-color: var(--primary); }
  .toggle input:checked + .switch::after { left: 22px; top: 2px; width: 24px; height: 24px; background: var(--on-primary); }
  .toggle input:focus-visible + .switch { outline: 2px solid var(--primary); outline-offset: 2px; }
  .two-line { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; padding: 8px 0; }
  .link :global(.ext) { color: var(--on-surface-variant); }
  .link :global(.icon) { flex: none; }
  .note { margin: 8px 8px 0; }
  /* About card: tonal surface with a thin cord-red rule on the left, the way the site ties things. */
  .about-card {
    display: grid; grid-template-columns: auto 1fr; align-items: center; gap: 4px 16px;
    margin: 4px 0 12px; padding: 16px 16px 14px 18px; border-radius: var(--radius-l);
    background: var(--surface-container); border-left: 3px solid var(--primary);
  }
  .about-card img { width: 56px; height: 56px; grid-row: span 1; }
  .about-name { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .about-pills { grid-column: 1 / -1; display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px; }
  .pill {
    display: inline-flex; align-items: center; gap: 6px; height: 34px; padding: 0 14px 0 10px;
    border: 1px solid var(--outline-variant); border-radius: 17px; background: var(--surface);
    color: var(--on-surface); font: inherit; font-size: 14px; font-weight: 500; cursor: pointer;
  }
  .pill :global(.icon) { color: var(--primary); }
  .pill:hover { background: color-mix(in srgb, var(--primary) 8%, var(--surface)); }
  .pill:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
  .notes {
    max-height: min(56vh, 460px); overflow-y: auto; overscroll-behavior: contain;
    padding: 4px 18px 14px 16px; border-radius: var(--radius-m);
    background: var(--surface-container); color: var(--on-surface-variant); line-height: 1.55;
  }
  .notes :global(h3) { margin: 14px 0 6px; font-size: 0.75rem; font-weight: 700; letter-spacing: 0.06em; text-transform: uppercase; color: var(--primary); }
  .notes :global(p) { margin: 12px 0 0; }
  .notes :global(ul) { margin: 0; padding-left: 20px; }
  .notes :global(li) { margin: 6px 0; }
  .notes :global(li::marker) { color: var(--primary); }
  .notes :global(strong) { color: var(--on-surface); font-weight: 600; }
  .notes :global(code) { padding: 1px 5px; border-radius: 4px; font-size: 0.9em; background: var(--surface-container-highest); color: var(--on-surface); }
  /* Phones: Android's More (logo, then groups split by dividers, rows with leading icons). */
  .hero {
    display: grid;
    place-items: center;
    padding: 28px 0 24px;
  }
  .hero img {
    width: 72px;
    height: 72px;
  }
  .content.phone section {
    margin: 0;
  }
  .content.phone .menu {
    padding: 4px 0;
    border-top: 1px solid var(--outline-variant);
  }
  .content.phone .menu .row {
    min-height: 56px;
    gap: 20px;
  }
</style>
