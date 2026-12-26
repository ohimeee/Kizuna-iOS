<script module lang="ts">
  import { api as chapterApi, type NovelView as View } from "$lib/api";
  // First chapter lists still loading, by title: leaving the page and coming back joins the load.
  const loadingChapters = new Map<number, Promise<View>>();
  function firstChapters(novelId: number): Promise<View> {
    let p = loadingChapters.get(novelId);
    if (!p) {
      p = chapterApi.novelRefresh(novelId, false, true, true).finally(() => loadingChapters.delete(novelId));
      loadingChapters.set(novelId, p);
    }
    return p;
  }
</script>

<script lang="ts">
  import { goBack } from "$lib/androidBack";
  import { longpress } from "$lib/longpress";
  import { pullRefresh } from "$lib/pullRefresh";
  import * as haptics from "$lib/haptics";
  // Novel details. Two panes on a wide window (info | chapters), stacked when narrow.
  // Chapters default to chapter-1-first, like the Android app does for novels.
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { api, errorText, readerHref, type Category, type Chapter, type NovelCustom, type NovelView, type ScheduleView } from "$lib/api";
  import { coverSrc } from "$lib/manga";
  import Dialog from "$lib/components/Dialog.svelte";
  import DownloadCircle from "$lib/components/DownloadCircle.svelte";
  import VirtualList from "$lib/components/VirtualList.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ListSkeleton from "$lib/components/ListSkeleton.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { relativeDay, upcomingDay, daysUntil } from "$lib/format";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { pageAddress } from "$lib/webPage";
  import SiteMenu from "$lib/components/SiteMenu.svelte";
  import { tick, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import type { Snapshot } from "./$types";
  import { navState, restoreScrollTop } from "$lib/scrollRestore";
  import { downloads } from "$lib/downloads.svelte";
  import { settings } from "$lib/settings.svelte";
  import { DOWNLOADS_DELETED } from "$lib/reader/device";
  import { hasMihon, isAndroid, isIOS, isMobile } from "$lib/platform";
  import { webUrl } from "$lib/webUrl";
  import { scanlatorsOf, withoutExcluded } from "$lib/scanlators";
  import { anyFilter, applyChapterPrefs, chapterLabel, DEFAULT_CHAPTER_PREFS, nextTri, type ChapterPrefs } from "$lib/chapterPrefs";
  import { libraryDuplicates } from "$lib/librarySort";

  const id = $derived(Number(page.params.id));
  const tap = isMobile ? "tap" : "click";

  let view = $state<NovelView | null>(null);
  // Android local source (files on the phone): no website, nothing to download
  const isLocal = $derived(view?.novel.kind === "manga" && view?.novel.sourceId === "0");
  /** The title's page on the source's site (manga plugins store site paths). */
  const siteUrl = $derived(view ? webUrl(view.novel.url, view.source?.baseUrl) : "");
  async function share() {
    if (!view) return;
    const { id, title } = view.novel;
    const page = isAndroid ? await pageAddress(id, siteUrl) : siteUrl;
    api.shareLink(page, title).catch((e) => toast(errorText(e)));
  }
  let error = $state<string | null>(null);
  let refreshing = $state(false);
  /** How far the stacked (phone) page has scrolled, so the cover backdrop scrolls away with it. */
  let backdropShift = $state(0);
  let descExpanded = $state(false);
  let coverFailed = $state(false);

  let selected = $state<Set<number>>(new Set());
  let lastClicked: number | null = null;
  /** Selection mode: entered by a long-press or iOS's Select button; then a tap toggles a chapter. */
  let selectMode = $state(false);
  const selecting = $derived(selectMode || selected.size > 0);
  function clearSelection() {
    selected = new Set();
    selectMode = false;
  }

  let categories = $state<Category[]>([]);
  let catDialog = $state(false);
  let catChoice = $state<Set<number>>(new Set());
  let showDlMenu = $state(false);

  /** Chapters with an offline copy; kept current by download events. */
  let downloaded = $state<Set<number>>(new Set());
  $effect(() => {
    downloaded = new Set(view?.downloaded ?? []);
  });
  $effect(() => {
    const d = downloads.lastDone;
    if (d && view && d.novelId === view.novel.id) untrack(() => (downloaded = new Set(downloaded).add(d.chapterId)));
  });

  async function download(ids: number[]) {
    const todo = ids.filter((i) => !downloaded.has(i));
    if (!todo.length) return toast("Already downloaded");
    await api.downloadsEnqueue(todo);
    clearSelection();
    showDlMenu = false;
    toast(`Downloading ${todo.length} chapter${todo.length === 1 ? "" : "s"}`);
  }

  // Phones: deleting downloads asks first (the chapter ids waiting for "Delete").
  let confirmDeleteOpen = $state(false);
  let confirmDelete = $state<number[]>([]);
  function askDeleteDownloads(ids: number[]) {
    const have = ids.filter((i) => downloaded.has(i));
    if (!have.length) return;
    if (isMobile) {
      confirmDelete = have;
      confirmDeleteOpen = true;
    } else deleteDownloads(have);
  }

  async function deleteDownloads(ids: number[]) {
    if (!view) return;
    const have = ids.filter((i) => downloaded.has(i));
    await api.downloadsDelete(view.novel.id, have);
    const next = new Set(downloaded);
    for (const i of have) next.delete(i);
    downloaded = next;
    clearSelection();
  }

  function downloadNext(n: number | "unread" | "all") {
    if (!view) return;
    const list = n === "all" ? visible : visible.filter((c) => !c.read);
    const pick = typeof n === "number" ? list.filter((c) => !downloaded.has(c.id)).slice(0, n) : list;
    download(pick.map((c) => c.id));
  }

  $effect(() => {
    const novelId = id;
    // Back from the reader: once the list is in, bring the chapter just read into view.
    const fromChapter = navState.fromChapterId;
    restoredScroll = false;
    openedAtLast = false;
    untrack(() => load(novelId).then(() => {
      if (fromChapter != null) return void scrollToChapter(fromChapter);
      openAtLastRead(novelId);
    }));
  });

  // iPhone: opened from the library or a list, a title starts at the chapter read last. Going back
  // to a title keeps its own scroll position instead (snapshot below). Done once: right away when
  // the title and that chapter are here, else when the first load has brought them, unless the page
  // was scrolled by hand meanwhile.
  let openedAtLast = false;
  function openAtLastRead(novelId: number) {
    if (!isIOS || openedAtLast || restoredScroll || navState.fromChapterId != null || view?.novel.id !== novelId) return;
    const last = view.lastReadChapterId ?? (anyRead ? nextChapter?.id : null);
    if (last == null || !shown.some((c) => c.id === last)) return;
    openedAtLast = true;
    if ((panesEl?.scrollTop ?? 0) > 0 || (chScrollEl?.scrollTop ?? 0) > 0) return;
    void scrollToChapter(last);
  }

  // Back to this page (from a chapter or anywhere else): same scroll position as before. The page
  // scrolls as a whole on phones (.panes) and in the chapter panel on wide windows.
  let restoredScroll = false;
  let panesEl: HTMLElement | undefined = $state();
  let chScrollEl: HTMLElement | undefined = $state();
  export const snapshot: Snapshot<{ panes: number; chapters: number }> = {
    capture: () => ({ panes: panesEl?.scrollTop ?? 0, chapters: chScrollEl?.scrollTop ?? 0 }),
    restore: (s) => {
      if (navState.fromChapterId != null) return; // scrollToChapter handles it
      restoredScroll = true;
      // The panes only exist once the title has loaded.
      const until = Date.now() + 3000;
      const wait = () => {
        if (panesEl) {
          restoreScrollTop(panesEl, s.panes);
          restoreScrollTop(chScrollEl, s.chapters);
        } else if (Date.now() < until) setTimeout(wait, 50);
      };
      wait();
    },
  };

  /** Scrolls whichever container holds the chapter list so the chapter sits a third of the way down. */
  async function scrollToChapter(chapterId: number) {
    const idx = shown.findIndex((c) => c.id === chapterId);
    if (idx < 0) return;
    await tick();
    const list = panesEl?.querySelector<HTMLElement>(".ch-list");
    if (!list) return;
    let scroller: HTMLElement | null = list.parentElement;
    while (scroller && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement;
    if (!scroller) return;
    const rowH = list.querySelector<HTMLElement>(".ch")?.offsetHeight || 68;
    const listTop = list.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
    restoreScrollTop(scroller, Math.max(0, listTop + idx * rowH - scroller.clientHeight / 3));
  }

  // ---- Edit: the user's own title, cover and notes ----
  let custom = $state<NovelCustom | null>(null);
  let editOpen = $state(false);
  let editTitle = $state("");
  let editNotes = $state("");
  let coverInput = $state<HTMLInputElement | null>(null);
  function openEdit() {
    editTitle = custom?.title ?? "";
    editNotes = custom?.notes ?? "";
    editOpen = true;
  }
  async function reloadView() {
    if (!view) return;
    const id = view.novel.id;
    view = await api.novelGet(id);
    custom = await api.novelCustomGet(id).catch(() => null);
    coverFailed = false;
  }
  async function saveEdit() {
    if (!view) return;
    try {
      await api.novelCustomSet(view.novel.id, editTitle, editNotes);
      editOpen = false;
      await reloadView();
    } catch (e) {
      toast(`Couldn't save: ${errorText(e)}`);
    }
  }
  async function pickCover(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file || !view) return;
    try {
      await api.novelCoverSetBytes(view.novel.id, new Uint8Array(await file.arrayBuffer()));
      await reloadView();
      toast("Cover changed");
    } catch (err) {
      toast(`Couldn't change the cover: ${errorText(err)}`);
    }
  }
  async function resetCover() {
    if (!view) return;
    await api.novelCoverReset(view.novel.id).catch((e) => toast(errorText(e)));
    await reloadView();
  }

  // ---- Next update: when a new chapter is expected (src-tauri/src/schedule.rs), and the title's
  // own interval (Mihon's fetch interval; settings fetchIntervalBySeries) ----
  let schedule = $state<ScheduleView | null>(null);
  let scheduleOpen = $state(false);
  let scheduleDays = $state(7);
  let scheduleCustom = $state(false);
  $effect(() => {
    const id = view?.novel.id;
    const fav = view?.novel.favorite;
    void view?.chapters.length;
    untrack(() => {
      if (id && fav) loadSchedule(id);
      else schedule = null;
    });
  });
  async function loadSchedule(id: number) {
    schedule = await api.novelSchedule(id).catch(() => null);
  }
  function openSchedule() {
    scheduleCustom = schedule?.custom ?? false;
    scheduleDays = schedule?.interval ?? 7;
    scheduleOpen = true;
  }
  async function saveSchedule() {
    if (!view) return;
    const id = String(view.novel.id);
    const map = { ...settings.values.fetchIntervalBySeries };
    if (scheduleCustom) map[id] = Math.min(28, Math.max(1, Math.round(scheduleDays)));
    else delete map[id];
    await settings.set("fetchIntervalBySeries", map);
    scheduleOpen = false;
    await loadSchedule(view.novel.id);
  }
  function whenText(ms: number): string {
    const d = upcomingDay(ms);
    return d === "Today" || d === "Tomorrow" || d.startsWith("In ") ? d.toLowerCase() : `on ${d}`;
  }
  const scheduleLabel = $derived.by(() => {
    if (!schedule) return "Next update";
    const d = daysUntil(schedule.next);
    return d <= 0 ? "Due soon" : d === 1 ? "In 1 day" : `In ${d} days`;
  });

  async function load(novelId: number) {
    error = null;
    view = null;
    clearSelection();
    try {
      view = await api.novelGet(novelId);
      custom = await api.novelCustomGet(novelId).catch(() => null);
      if (view.novel.initialized) openAtLastRead(novelId);
      if (!view.novel.initialized || view.chapters.length === 0 || localStorage.getItem(`chapters-partial:${novelId}`)) {
        // Mihon manga: one request brings both (manga_refresh in commands.rs).
        await (view.novel.kind !== "manga" || !hasMihon ? firstLoad(novelId) : refresh());
      }
    } catch (e) {
      error = errorText(e);
    }
  }

  // Why the chapter list is empty, when a refresh failed (e.g. a licensed MangaDex title).
  let refreshError = $state<string | null>(null);

  /** A title opened for the first time: details and chapters are asked for together, and each shows
   *  as soon as it's in (one after the other took about twice as long, with an empty page). */
  async function firstLoad(novelId: number) {
    refreshing = true;
    refreshError = null;
    // The address, not `id`: this can finish after the page is gone.
    const open = () => Number(page.params.id) === novelId;
    const here = () => open() && view?.novel.id === novelId;
    const details = api.novelRefresh(novelId, true, false).then((v) => {
      // Either answer may have been read before the other half was saved: keep the half already here.
      if (here()) view = view!.chapters.length > v.chapters.length ? { ...v, chapters: view!.chapters } : v;
    });
    const showChapters = (v: NovelView) => {
      if (here()) view = view!.novel.initialized && !v.novel.initialized ? { ...v, novel: view!.novel } : v;
    };
    // The start of a long list shows while the rest loads. The mark makes the next visit load it
    // again if the app closes in between.
    const mark = `chapters-partial:${novelId}`;
    const stop = await listen<number>("chapters-partial", (e) => {
      if (e.payload !== novelId) return;
      localStorage.setItem(mark, "1");
      api.novelGet(novelId).then((v) => { if (here() && !done) showChapters(v); }).catch(() => {});
    });
    let done = false;
    const getChapters = () => firstChapters(novelId).then((v) => {
      done = true;
      localStorage.removeItem(mark);
      showChapters(v);
      if (open()) refreshing = false;
    });
    const [d, c] = await Promise.allSettled([details, getChapters()]);
    stop();
    if (!open()) return;
    refreshing = false;
    const failed = c.status === "rejected" ? c : d.status === "rejected" ? d : null;
    if (!failed) return;
    const why = errorText(failed.reason);
    if (c.status === "rejected") refreshError = why;
    toast(`Refresh failed: ${why}`, undefined, 8000);
  }

  async function refresh() {
    if (!view) return;
    refreshing = true;
    refreshError = null;
    try {
      view = await api.novelRefresh(view.novel.id);
    } catch (e) {
      refreshError = errorText(e);
      toast(`Refresh failed: ${refreshError}`, undefined, 8000);
    } finally {
      refreshing = false;
    }
  }

  async function toggleLibrary() {
    haptics.impact("light");
    if (!view) return;
    const n = view.novel;
    if (n.favorite) {
      await api.novelSetFavorite(n.id, false);
      n.favorite = false;
      toast("Removed from library");
      return;
    }
    // Same title already in the library (another source, usually): ask first, like Mihon.
    const dups = libraryDuplicates(await api.libraryList().catch(() => []), n);
    if (dups.length) {
      const other = await api.novelGet(dups[0].id).catch(() => null);
      duplicate = { id: dups[0].id, title: dups[0].title, source: other?.sourceName ?? null };
      dupOpen = true;
      return;
    }
    await chooseCategories();
  }

  /** Possible duplicate found when adding: the entry already in the library. */
  let duplicate = $state<{ id: number; title: string; source: string | null } | null>(null);
  let dupOpen = $state(false);

  async function chooseCategories() {
    if (!view) return;
    categories = await api.categoriesList();
    // More -> Edit categories -> Default category: add straight into it instead of asking.
    const def = settings.values.defaultCategory;
    if (categories.length && def !== -2 && (def === -1 || categories.some((c) => c.id === def))) {
      await addToLibrary(def === -1 ? [] : [def]);
      return;
    }
    if (categories.length) {
      catChoice = new Set(view.categoryIds);
      catDialog = true;
    } else {
      await addToLibrary([]);
    }
  }

  async function addToLibrary(categoryIds: number[]) {
    if (!view) return;
    await api.novelSetFavorite(view.novel.id, true, categoryIds);
    view.novel.favorite = true;
    view.categoryIds = categoryIds;
    catDialog = false;
    toast("Added to library");
  }

  /** Translation groups of this title (manga); the filter shows when there's a choice. */
  const groups = $derived(view ? scanlatorsOf(view.chapters) : []);
  const excluded = $derived((view && settings.values.excludedScanlators[String(view.novel.id)]) || []);
  let groupDialog = $state(false);
  function setGroupShown(name: string, on: boolean) {
    if (!view) return;
    const key = String(view.novel.id);
    const next = on ? excluded.filter((g) => g !== name) : [...excluded, name];
    const all = { ...settings.values.excludedScanlators };
    if (next.length) all[key] = next;
    else delete all[key];
    settings.set("excludedScanlators", all);
  }
  function showAllGroups() {
    if (!view) return;
    const all = { ...settings.values.excludedScanlators };
    delete all[String(view.novel.id)];
    settings.set("excludedScanlators", all);
  }
  /** The chapter list without hidden groups: what the list, Continue and "download unread" use. */
  const visible = $derived(view ? withoutExcluded(view.chapters, excluded) : ([] as Chapter[]));

  const shown = $derived.by(() => {
    if (!view) return [] as Chapter[];
    return applyChapterPrefs(visible, prefs, downloaded);
  });

  // ---- chapter list options (sheet): per title, else the saved default ----
  let optsOpen = $state(false);
  const prefs = $derived<ChapterPrefs>(
    (view && settings.values.chapterPrefsBySeries[String(view.novel.id)]) || { ...DEFAULT_CHAPTER_PREFS, ...settings.values.chapterPrefsDefault },
  );
  function setPrefs(patch: Partial<ChapterPrefs>) {
    if (!view) return;
    settings.set("chapterPrefsBySeries", { ...settings.values.chapterPrefsBySeries, [String(view.novel.id)]: { ...prefs, ...patch } });
  }
  function prefsAsDefault() {
    // The default for every title: drop the per-title copies so they all follow it.
    settings.set("chapterPrefsDefault", { ...prefs });
    settings.set("chapterPrefsBySeries", {});
    optsOpen = false;
    toast("Chapter options set as default");
  }
  const SORTS: [ChapterPrefs["sort"], string][] = [["source", "By source"], ["number", "By chapter number"], ["upload", "By upload date"]];
  const FILTERS: ["unread" | "downloaded" | "bookmarked", string][] = [["unread", "Unread"], ["downloaded", "Downloaded"], ["bookmarked", "Bookmarked"]];

  /** Next chapter to read: the first unread in reading order (resumes a half-read one). */
  const nextChapter = $derived(visible.find((c) => !c.read) ?? null);
  const anyRead = $derived(view?.chapters.some((c) => c.read || c.lastParagraph > 0) ?? false);

  function onRowClick(e: MouseEvent, c: Chapter) {
    // Shift+click starts a selection too (like File Explorer): with nothing selected it selects
    // that chapter as the anchor; the next Shift+click selects everything between the two.
    // Without this a Shift+click fell through to the link and opened the chapter.
    if (e.ctrlKey || e.metaKey || e.shiftKey || selecting) {
      e.preventDefault();
      const next = new Set(selected);
      const ids = shown.map((x) => x.id);
      const anchor = lastClicked !== null && selected.size > 0 ? ids.indexOf(lastClicked) : -1;
      if (e.shiftKey && anchor >= 0) {
        const [a, b] = [anchor, ids.indexOf(c.id)].sort((x, y) => x - y);
        for (const cid of ids.slice(a, b + 1)) next.add(cid);
      } else if (next.has(c.id)) next.delete(c.id);
      else next.add(c.id);
      selected = next;
      lastClicked = c.id;
    }
  }

  // Touch: long-press selects a chapter (then taps toggle, via onRowClick).
  function startSelection(c: Chapter) {
    const next = new Set(selected);
    next.add(c.id);
    selected = next;
    selectMode = isIOS;
    lastClicked = c.id;
    haptics.selection();
  }

  async function setRead(ids: number[], read: boolean) {
    if (!view) return;
    await api.chaptersSetRead(ids, read);
    const idSet = new Set(ids);
    for (const c of view.chapters) if (idSet.has(c.id)) { c.read = read; c.progress = read ? 100 : 0; if (!read) c.lastParagraph = 0; }
    // "Delete after reading": Rust just removed these downloads (bookmarked ones stay).
    if (read && settings.values.deleteAfterRead) {
      const next = new Set(downloaded);
      for (const c of view.chapters) if (idSet.has(c.id) && !c.bookmark) next.delete(c.id);
      downloaded = next;
    }
    clearSelection();
  }

  // A reader we came back from deleted a finished chapter's download a moment after we loaded.
  $effect(() => {
    const onDeleted = (e: Event) => {
      const ids = (e as CustomEvent<number[]>).detail;
      const next = new Set(downloaded);
      for (const id of ids) next.delete(id);
      downloaded = next;
    };
    window.addEventListener(DOWNLOADS_DELETED, onDeleted);
    return () => window.removeEventListener(DOWNLOADS_DELETED, onDeleted);
  });

  async function setBookmark(ids: number[], bookmark: boolean) {
    if (!view) return;
    await api.chaptersSetBookmark(ids, bookmark);
    const idSet = new Set(ids);
    for (const c of view.chapters) if (idSet.has(c.id)) c.bookmark = bookmark;
    clearSelection();
  }

  async function markPreviousRead(c: Chapter) {
    if (!view) return;
    const ids = view.chapters.filter((x) => x.sourceOrder < c.sourceOrder && !x.read).map((x) => x.id);
    if (ids.length) await setRead(ids, true);
  }

  const selectedList = $derived(view?.chapters.filter((c) => selected.has(c.id)) ?? []);

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && selecting && !rangeDialog) clearSelection();
    // e.code, not e.key: with Caps Lock on (or Shift held) e.key is "A", which fell through to
    // the browser's select-all-text
    if ((e.ctrlKey || e.metaKey) && e.code === "KeyA" && (e.target as HTMLElement).tagName !== "INPUT") {
      e.preventDefault();
      selectAll();
    }
  }

  function selectAll() {
    const ids = shown.map((c) => c.id);
    // A second press with everything already selected clears it, like the Android app.
    selected = ids.length && ids.every((i) => selected.has(i)) ? new Set() : new Set(ids);
    haptics.selection();
  }

  let rangeDialog = $state(false);
  let rangeText = $state("");
  let rangeError = $state("");
  function openRange() {
    rangeText = "";
    rangeError = "";
    rangeDialog = true;
  }

  /** "30-55", "7" or "1-5, 9, 12-14": chapter numbers (the position in the list when a
   *  chapter has no number). Adds to what is already selected. Same as the iOS app. */
  function applyRange() {
    if (!view) return;
    const parts = rangeText.replace(/\s*[-–]\s*/g, "-").split(/[,\s]+/).filter(Boolean);
    const spans: [number, number][] = [];
    for (const p of parts) {
      const m = p.match(/^(\d+(?:\.\d+)?)(?:-(\d+(?:\.\d+)?))?$/);
      if (!m) return (rangeError = `Can't read "${p}". Type it like 30-55.`);
      const a = Number(m[1]), b = m[2] ? Number(m[2]) : a;
      spans.push([Math.min(a, b), Math.max(a, b)]);
    }
    if (!spans.length) return (rangeError = "Type a range like 30-55.");
    const inShown = new Set(shown.map((c) => c.id));
    const next = new Set(selected);
    let added = 0;
    view.chapters.forEach((c, i) => {
      const num = c.chapterNumber > 0 ? c.chapterNumber : i + 1;
      if (inShown.has(c.id) && spans.some(([a, b]) => num >= a && num <= b) && !next.has(c.id)) {
        next.add(c.id);
        added++;
      }
    });
    if (!added) return (rangeError = "No chapters in that range.");
    selected = next;
    rangeDialog = false;
    haptics.selection();
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="screen detail" data-selecting={selecting || undefined}>
  {#if view?.novel.cover && !coverFailed}
    <!-- The cover again, blurred and faded, behind the top bar and header (as on Android). -->
    <div class="backdrop" aria-hidden="true" style:transform="translateY({-backdropShift}px)">
      <img src={coverSrc(view.novel.kind, view.novel.sourceId, view.novel.cover)} alt="" referrerpolicy="no-referrer" />
    </div>
  {/if}
  <header class="top-bar">
    {#if selecting}
      <button class="icon-btn" title="Clear selection" onclick={clearSelection}><Icon name="close" /></button>
      <h1>{selected.size} selected</h1>
      <button class="icon-btn" title="Select all" onclick={selectAll}><Icon name="select_all" /></button>
      <button class="icon-btn" title="Select range (e.g. 30-55)" onclick={openRange}><Icon name="format_list_bulleted" /></button>
      <div class="sel-actions top">{@render selActions()}</div>
    {:else}
      <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
      <span style="flex: 1"></span>
      {#if view && !isLocal}
        <div class="menu-wrap">
          <button class="icon-btn" title="Download" onclick={() => (showDlMenu = !showDlMenu)}><Icon name="download" /></button>
          {#if showDlMenu}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div class="menu-scrim" onclick={() => (showDlMenu = false)}></div>
            <div class="menu">
              <button onclick={() => downloadNext(1)}>Next chapter</button>
              <button onclick={() => downloadNext(5)}>Next 5 chapters</button>
              <button onclick={() => downloadNext(10)}>Next 10 chapters</button>
              <button onclick={() => downloadNext(25)}>Next 25 chapters</button>
              <button onclick={() => downloadNext("unread")}>Unread</button>
              <button onclick={() => downloadNext("all")}>All</button>
            </div>
          {/if}
        </div>
      {/if}
      <button class="icon-btn" title="Refresh" disabled={refreshing || !view} onclick={refresh}><Icon name="refresh" class={refreshing ? "spin" : ""} /></button>
      {#if view && !isLocal}
        {#if isMobile}<button class="icon-btn" title="Share" onclick={share}><Icon name={isIOS ? "ios_share" : "share"} /></button>{/if}
        {#if isMobile}<SiteMenu id={view.novel.id} url={siteUrl} />
        {:else}<button class="icon-btn" title="Open in browser" onclick={async () => view && openUrl(await pageAddress(view.novel.id, siteUrl))}><Icon name="open_in_new" /></button>{/if}
      {/if}
    {/if}
  </header>

  {#if error}
    <div class="empty"><div class="face">(╥﹏╥)</div><div>{error}</div><button class="btn tonal" onclick={() => load(id)}>Retry</button></div>
  {:else if !view}
    <div class="empty"><div class="spinner"></div></div>
  {:else}
    {@const n = view.novel}
    <div class="panes" bind:this={panesEl} use:pullRefresh={{ enabled: !refreshing, onRefresh: refresh }} onscroll={(e) => (backdropShift = Math.min(400, (e.currentTarget as HTMLElement).scrollTop))}>
      <section class="info scroll">
        <div class="head">
          <div class="cover">
            {#if n.cover && !coverFailed}
              <img src={coverSrc(n.kind, n.sourceId, n.cover)} alt="" referrerpolicy="no-referrer" onerror={() => (coverFailed = true)} />
            {:else}<div class="ph"><Icon name="menu_book" size={48} /></div>{/if}
          </div>
          <div class="meta">
            <h2 class="title-large">{n.title}</h2>
            {#if n.author}<div class="body-medium"><Icon name="edit" size={16} /> {n.author}</div>{/if}
            <div class="body-medium muted">
              {#if n.status}<Icon name="schedule" size={16} /> {n.status}{" · "}{/if}{view.sourceName ?? "Source not installed"}
            </div>
          </div>
        </div>

        <div class="actions">
          <button class="action" class:on={n.favorite} onclick={toggleLibrary}>
            <Icon name="favorite" fill={n.favorite} />
            <span class="label-medium">{n.favorite ? "In library" : "Add to library"}</span>
          </button>
          <!-- WebView lives in the top bar ("Open in browser"); a second button here crowded the row. -->
          {#if n.favorite}
            <!-- Move this title to another source (global search in migrate mode). -->
            <a class="action" href="/browse/search?kind={n.kind === 'manga' ? 'manga' : 'novels'}&q={encodeURIComponent(n.title)}&migrate={n.id}">
              <Icon name="sync" /><span class="label-medium">Migrate</span>
            </a>
            <button class="action" class:on={schedule?.custom} title="Next update" onclick={openSchedule}>
              <Icon name="hourglass_empty" /><span class="label-medium">{scheduleLabel}</span>
            </button>
            <button class="action" onclick={openEdit}>
              <Icon name="edit" /><span class="label-medium">Edit</span>
            </button>
          {/if}
        </div>

        {#if n.description}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="desc body-medium" class:expanded={descExpanded} onclick={() => (descExpanded = !descExpanded)}>
            {n.description}
          </div>
          <button class="more-btn" onclick={() => (descExpanded = !descExpanded)} title={descExpanded ? "Show less" : "Show more"}>
            <Icon name={descExpanded ? "keyboard_arrow_up" : "keyboard_arrow_down"} />
          </button>
        {/if}
        {#if custom?.notes}
          <div class="notes body-medium"><Icon name="sticky_note_2" size={18} /><span>{custom.notes}</span></div>
        {/if}
        {#if n.genres.length}
          <div class="genres">{#each n.genres as g}<span class="chip">{g}</span>{/each}</div>
        {/if}
      </section>

      <section class="chapters">
        <div class="ch-head">
          <span class="title-medium count">{view.chapters.length} {view.chapters.length === 1 ? "chapter" : "chapters"}</span>
          {#if refreshing && view.chapters.length > 0}<div class="spinner small" title="Loading more chapters"></div>{/if}
          <span class="spacer"></span>
          <button class="chip" class:selected={anyFilter(prefs)} title="Filter, sort and display" onclick={() => (optsOpen = true)}>
            <Icon name="filter_list" size={18} />{anyFilter(prefs) ? "Filtered" : "Options"}
          </button>
          {#if groups.length > 1}
            <button class="chip" class:selected={excluded.length > 0} title={excluded.length ? `Showing ${groups.length - excluded.length} of ${groups.length} groups` : "Filter by group"} onclick={() => (groupDialog = true)}>
              <Icon name="group" size={18} />Groups
            </button>
          {/if}
          {#if isIOS && !selecting}
            <button class="icon-btn" title="Select chapters" onclick={() => { selectMode = true; haptics.selection(); }}><Icon name="check_circle" /></button>
          {/if}
          <button class="icon-btn" title={prefs.desc ? "Newest first" : "Oldest first"} onclick={() => setPrefs({ desc: !prefs.desc })}>
            <Icon name={prefs.desc ? "arrow_downward" : "arrow_upward"} />
          </button>
        </div>
        {#if nextChapter}
          <a class="btn resume" href={readerHref(n.kind, nextChapter.id)}>
            <Icon name="play_arrow" fill /><span class="btn-label">{anyRead ? "Continue" : "Start"} · {nextChapter.name}</span>
          </a>
        {/if}
        <div class="scroll" bind:this={chScrollEl}>
          {#if refreshing && view.chapters.length === 0}
            <ListSkeleton />
          {:else if shown.length === 0}
            <div class="empty"><div>{view.chapters.length === 0 && refreshError ? refreshError : "No chapters"}</div></div>
          {/if}
          <VirtualList items={shown} estimate={68} overscan={15} class="ch-list">
            {#snippet row(c: Chapter)}
              {@const dl = downloads.status[c.id]}
              <div class="ch" class:read={c.read} class:sel={selected.has(c.id)}>
                <a class="row" href={readerHref(n.kind, c.id)} onclick={(e) => onRowClick(e, c)} use:longpress={() => startSelection(c)}>
                  <div class="text">
                    <div class="body-medium name">
                      {#if !c.read}<span class="unread-dot" aria-label="Unread"></span>{/if}
                      {#if c.bookmark}<Icon name="bookmark" fill size={16} class="bm" />{/if}
                      {#if c.locked}<Icon name="lock" size={16} />{/if}
                      {chapterLabel(c, prefs.display)}
                    </div>
                    <div class="body-small muted">
                      {relativeDay(c.dateUpload)}{#if c.scanlator}{c.dateUpload ? " • " : ""}{c.scanlator}{/if}
                      {#if !c.read && c.progress > 0 && c.progress < 100}{c.dateUpload ? " • " : ""}Progress {c.progress}%{/if}
                    </div>
                  </div>
                </a>
                <!-- Hover-only buttons: touch screens never see them, so phones skip them (they were
                     a third of each row's cost in the virtualized list). -->
                {#if !isMobile}<div class="row-actions">
                  <button class="icon-btn" title={c.bookmark ? "Remove bookmark" : "Bookmark"} onclick={() => setBookmark([c.id], !c.bookmark)}><Icon name="bookmark" fill={c.bookmark} size={20} /></button>
                  <button class="icon-btn" title={c.read ? "Mark as unread" : "Mark as read"} onclick={() => setRead([c.id], !c.read)}><Icon name={c.read ? "remove_done" : "done_all"} size={20} /></button>
                  <button class="icon-btn" title="Mark previous as read" onclick={() => markPreviousRead(c)}><Icon name="vertical_align_top" size={20} /></button>
                </div>{/if}
                {#if isLocal}
                  <!-- local files are already on the phone: nothing to download -->
                {:else if downloaded.has(c.id)}
                  <DownloadCircle state="done" title="Downloaded ({tap} to delete)" onclick={() => askDeleteDownloads([c.id])} />
                {:else if dl === "downloading"}
                  <DownloadCircle state="downloading" progress={downloads.progress[c.id]} title="Downloading…" />
                {:else if dl === "queued"}
                  <DownloadCircle state="queued" title="Queued ({tap} to cancel)" onclick={() => api.downloadsCancel([c.id])} />
                {:else if dl === "failed"}
                  <DownloadCircle state="failed" title={`Failed: ${downloads.errors[c.id] ?? ""} (${tap} to retry)`} onclick={() => download([c.id])} />
                {:else}
                  <DownloadCircle state="none" title="Download" onclick={() => download([c.id])} />
                {/if}
              </div>
            {/snippet}
          </VirtualList>
        </div>
        <div class="hint body-small desktop-only">
          {#if selected.size}
            <span><kbd>Shift</kbd> + click <em>a range</em></span>
            <span><kbd>Ctrl</kbd><kbd>A</kbd> <em>select all</em></span>
            <span><kbd>Esc</kbd> <em>clear</em></span>
          {:else}
            <span><kbd>Ctrl</kbd> + click <em>select chapters</em></span>
            <span><kbd>Shift</kbd> + click <em>a range</em></span>
            <span><kbd>Ctrl</kbd><kbd>A</kbd> <em>select all</em></span>
          {/if}
        </div>
      </section>
    </div>
  {/if}
  {#if selecting}
    <div class="sel-actions bottom">{@render selActions()}</div>
  {/if}
</div>

{#snippet selActions()}
  {@const none = selected.size === 0}
  <button class="icon-btn" title="Download" disabled={none} onclick={() => download([...selected])}><Icon name="download" /></button>
  {#if selectedList.some((c) => downloaded.has(c.id))}
    <button class="icon-btn" title="Delete downloads" onclick={() => askDeleteDownloads([...selected])}><Icon name="delete" /></button>
  {/if}
  <button class="icon-btn" title="Bookmark" disabled={none} onclick={() => setBookmark([...selected], !selectedList.every((c) => c.bookmark))}><Icon name="bookmark" /></button>
  <button class="icon-btn" title="Mark as read" disabled={none} onclick={() => setRead([...selected], true)}><Icon name="done_all" /></button>
  <button class="icon-btn" title="Mark as unread" disabled={none} onclick={() => setRead([...selected], false)}><Icon name="remove_done" /></button>
{/snippet}

<Dialog bind:open={confirmDeleteOpen} title="Delete downloads?" width={340}>
  {confirmDelete.length === 1 ? "The downloaded copy of this chapter" : `The downloaded copies of ${confirmDelete.length} chapters`} will be removed from this device. Read marks and progress are kept.
  {#snippet actions()}
    <button class="btn text" onclick={() => (confirmDeleteOpen = false)}>Cancel</button>
    <button class="btn" onclick={() => { confirmDeleteOpen = false; deleteDownloads(confirmDelete); }}>Delete</button>
  {/snippet}
</Dialog>

<Dialog bind:open={rangeDialog} title="Select range" width={340}>
  <form id="range-form" onsubmit={(e) => { e.preventDefault(); applyRange(); }}>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="range-input" bind:value={rangeText} placeholder="30-55" autocomplete="off" inputmode="numeric" autofocus
      oninput={() => (rangeError = "")} />
  </form>
  <div class="body-small range-help" class:err={rangeError}>{rangeError || "Chapter numbers, e.g. 30-55 or 1-10, 15"}</div>
  {#snippet actions()}
    <button class="btn text" onclick={() => (rangeDialog = false)}>Cancel</button>
    <button class="btn" type="submit" form="range-form">Select</button>
  {/snippet}
</Dialog>

<Dialog bind:open={scheduleOpen} title="Next update" width={360}>
  <p class="body-medium sched-text">
    {#if schedule}
      {schedule.custom ? "Checked" : "Past chapters came out"} about every {schedule.interval === 1 ? "day" : `${schedule.interval} days`}. Next expected {whenText(schedule.next)}.
    {:else}
      This title is completed, or there's nothing yet to predict its next chapter from.
    {/if}
  </p>
  <label class="cat"><input type="checkbox" bind:checked={scheduleCustom} /> Set my own interval</label>
  {#if scheduleCustom}
    <div class="sched-step">
      <button class="icon-btn" title="Fewer days" disabled={scheduleDays <= 1} onclick={() => (scheduleDays = Math.max(1, scheduleDays - 1))}><Icon name="remove" /></button>
      <span class="title-medium">Every {scheduleDays === 1 ? "day" : `${scheduleDays} days`}</span>
      <button class="icon-btn" title="More days" disabled={scheduleDays >= 28} onclick={() => (scheduleDays = Math.min(28, scheduleDays + 1))}><Icon name="add" /></button>
    </div>
  {/if}
  {#snippet actions()}
    <button class="btn text" onclick={() => (scheduleOpen = false)}>Cancel</button>
    <button class="btn text" onclick={saveSchedule}>Save</button>
  {/snippet}
</Dialog>

<Dialog bind:open={dupOpen} title="Possible duplicate">
  {#if duplicate}
    <p class="body-medium">
      Your library already has <b>{duplicate.title.trim()}</b>{duplicate.source ? ` from ${duplicate.source}` : ""}. Add this one too?
    </p>
  {/if}
  {#snippet actions()}
    <button class="btn text" onclick={() => { const id = duplicate?.id; dupOpen = false; if (id) goto(`/novel/${id}`); }}>Open it</button>
    <button class="btn text" onclick={() => (dupOpen = false)}>Cancel</button>
    <button class="btn" onclick={() => { dupOpen = false; chooseCategories(); }}>Add anyway</button>
  {/snippet}
</Dialog>

<Dialog bind:open={optsOpen} title="Chapters">
  <div class="opt-label label-large">Filter</div>
  <div class="opt-chips">
    {#each FILTERS as [k, label] (k)}
      {@const t = prefs[k]}
      <button class="chip" class:selected={t !== "off"} onclick={() => setPrefs({ [k]: nextTri(t) })}>
        {#if t === "only"}<Icon name="check" size={16} />{:else if t === "exclude"}<Icon name="close" size={16} />{/if}{label}
      </button>
    {/each}
  </div>
  <div class="opt-label label-large">Sort</div>
  <div class="opt-chips">
    {#each SORTS as [k, label] (k)}
      <button class="chip" class:selected={prefs.sort === k} onclick={() => setPrefs(prefs.sort === k ? { desc: !prefs.desc } : { sort: k })}>
        {#if prefs.sort === k}<Icon name={prefs.desc ? "arrow_downward" : "arrow_upward"} size={16} />{/if}{label}
      </button>
    {/each}
  </div>
  <div class="opt-label label-large">Display</div>
  <div class="opt-chips">
    <button class="chip" class:selected={prefs.display === "name"} onclick={() => setPrefs({ display: "name" })}>Source title</button>
    <button class="chip" class:selected={prefs.display === "number"} onclick={() => setPrefs({ display: "number" })}>Chapter number</button>
  </div>
  <p class="body-small muted opt-hint">Tap a filter again to exclude, a third time to turn it off.</p>
  {#snippet actions()}
    <button class="btn text" onclick={prefsAsDefault}>Set as default</button>
    <span style="flex: 1"></span>
    <button class="btn" onclick={() => (optsOpen = false)}>Done</button>
  {/snippet}
</Dialog>

<Dialog bind:open={groupDialog} title="Scanlators">
  {#each groups as g (g)}
    <label class="cat">
      <input type="checkbox" checked={!excluded.includes(g)} onchange={(e) => setGroupShown(g, (e.target as HTMLInputElement).checked)} />
      {g}
    </label>
  {/each}
  {#snippet actions()}
    {#if excluded.length}<button class="btn text" onclick={showAllGroups}>Show all</button>{/if}
    <button class="btn" onclick={() => (groupDialog = false)}>Done</button>
  {/snippet}
</Dialog>

<Dialog bind:open={editOpen} title="Edit">
  <div class="edit">
    <div class="edit-cover">
      <div class="cover small">
        {#if view?.novel.cover && !coverFailed}<img src={coverSrc(view.novel.kind, view.novel.sourceId, view.novel.cover)} alt="" referrerpolicy="no-referrer" />{:else}<div class="ph"><Icon name="menu_book" size={32} /></div>{/if}
      </div>
      <div class="edit-cover-btns">
        <button class="btn tonal" onclick={() => coverInput?.click()}><Icon name="image" size={18} />Change cover</button>
        {#if custom?.cover}<button class="btn text" onclick={resetCover}>Use the source's cover</button>{/if}
        <input bind:this={coverInput} type="file" accept="image/*" hidden onchange={pickCover} />
      </div>
    </div>
    <label class="field">
      <span class="label-medium">Title</span>
      <input class="input" bind:value={editTitle} placeholder={custom?.sourceTitle ?? ""} />
      <span class="body-small muted">Leave empty for the source's title</span>
    </label>
    <label class="field">
      <span class="label-medium">Notes</span>
      <textarea class="input" rows="4" bind:value={editNotes} placeholder="Only you see these"></textarea>
    </label>
  </div>
  {#snippet actions()}
    <button class="btn text" onclick={() => (editOpen = false)}>Cancel</button>
    <button class="btn" onclick={saveEdit}>Save</button>
  {/snippet}
</Dialog>

<Dialog bind:open={catDialog} title="Set categories">
  {#each categories as c (c.id)}
    <label class="cat">
      <input type="checkbox" checked={catChoice.has(c.id)} onchange={(e) => {
        const next = new Set(catChoice);
        if ((e.target as HTMLInputElement).checked) next.add(c.id); else next.delete(c.id);
        catChoice = next;
      }} />
      {c.name}
    </label>
  {/each}
  {#snippet actions()}
    <button class="btn text" onclick={() => goto("/more/categories")}>Edit</button>
    <button class="btn text" onclick={() => (catDialog = false)}>Cancel</button>
    <button class="btn" onclick={() => addToLibrary([...catChoice])}>OK</button>
  {/snippet}
</Dialog>

<style>
  .count { white-space: nowrap; }
  .detail { position: relative; isolation: isolate; }
  .detail > :not(.backdrop) { position: relative; z-index: 1; }
  /* Above the panes, so the download menu opened from it isn't drawn under the cover. */
  .detail > .top-bar { z-index: 2; }
  .backdrop {
    position: absolute;
    z-index: 0;
    top: calc(-1 * var(--safe-top));
    left: calc(-1 * var(--safe-left));
    right: calc(-1 * var(--safe-right));
    height: calc(var(--safe-top) + 300px);
    overflow: hidden;
    pointer-events: none;
    will-change: transform;
    /* Fades out into the page background at the bottom */
    mask-image: linear-gradient(to bottom, rgb(0 0 0 / 0.9), rgb(0 0 0 / 0.5) 55%, transparent);
  }
  .backdrop img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(6px);
    transform: scale(1.1); /* hides the blur's soft edges */
    opacity: 0.35;
  }
  .panes {
    flex: 1;
    min-height: 0;
    display: grid;
    /* minmax(0, 1fr), not 1fr: a bare 1fr can't shrink below its content, so one long
       unwrapped chapter title would widen the column past the window edge */
    grid-template-columns: minmax(320px, 420px) minmax(0, 1fr);
    gap: 8px;
    padding: 0 16px 0 24px;
  }
  @media (max-width: 900px) {
    /* Stacked: rows take their content height and the whole page scrolls; otherwise the
       chapter panel could shrink the info row and slide over the description. */
    .panes { grid-template-columns: minmax(0, 1fr); grid-auto-rows: max-content; overflow-y: auto; gap: 0; }
    .panes .scroll { overflow: visible; }
    /* Little space between the genre chips and "N chapters", as in the old app. */
    .panes .info { padding-bottom: 8px; }
    /* The chapter count, Start button and chapter names line up with the cover's left edge:
       no panel of their own here, and rows reach out by their padding so only their text aligns. */
    .panes .chapters { background: none; border-radius: 0; }
    .panes .ch-head { padding: 8px 0 8px 0; }
    .panes .resume { margin: 0 0 8px; }
    .panes .chapters :global(.ch-list) { margin: 0 -12px 8px; }
  }
  .info {
    padding-bottom: 24px;
  }
  .head {
    display: flex;
    gap: 16px;
  }
  .cover {
    width: 120px;
    aspect-ratio: 2 / 3;
    flex: none;
    border-radius: var(--radius-s);
    overflow: hidden;
    background: var(--surface-container-high);
  }
  .cover img { width: 100%; height: 100%; object-fit: cover; }
  .ph { display: grid; place-items: center; height: 100%; color: var(--on-surface-variant); }
  .meta { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .meta h2 { margin: 0; word-break: break-word; }
  .meta :global(.icon) { vertical-align: -3px; }
  .sched-text { margin: 0 0 12px; }
  .sched-step { display: flex; align-items: center; justify-content: center; gap: 12px; margin-top: 8px; }
  .actions {
    display: flex;
    justify-content: center;
    gap: 4px;
    margin: 20px 0 12px;
  }
  .action {
    flex: 1 1 0;
    min-width: 0;
    max-width: 132px;
    min-height: 64px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 10px 4px;
    border: none;
    border-radius: var(--radius-m);
    background: none;
    color: var(--on-surface-variant);
  }
  .action:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .action.on { color: var(--primary); }
  .action .label-medium { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .desc {
    white-space: pre-line;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    cursor: pointer;
    color: var(--on-surface-variant);
  }
  .desc.expanded { display: block; }
  .notes { display: flex; gap: 8px; align-items: flex-start; margin: 8px 0; padding: 10px 12px; border-radius: var(--radius-m); background: var(--surface-container); white-space: pre-line; }
  .edit { display: flex; flex-direction: column; gap: 16px; }
  .edit-cover { display: flex; gap: 16px; align-items: center; }
  .cover.small { width: 72px; height: 104px; flex: none; }
  .edit-cover-btns { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; }
  .field { display: flex; flex-direction: column; gap: 4px; }
  .input { padding: 10px 12px; border-radius: 8px; border: 1px solid var(--outline); background: var(--surface); color: var(--on-surface); font: inherit; resize: vertical; }
  .more-btn {
    display: flex;
    justify-content: center;
    width: 100%;
    border: none;
    background: none;
    color: var(--on-surface-variant);
  }
  .genres { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px; }

  .chapters {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    border-radius: var(--radius-l) var(--radius-l) 0 0;
    background: var(--surface-container-low);
  }
  .ch-head .spinner { width: 18px; height: 18px; border-width: 2px; margin-left: 10px; }
  .ch-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 12px 8px 20px;
  }
  .spacer { flex: 1; }
  .resume {
    margin: 0 16px 8px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    justify-content: flex-start;
  }
  /* Rows are virtualized (VirtualList), so every row must be the same height: the date line
     keeps its height even when empty. */
  .chapters :global(.ch-list) { margin: 0 8px 8px; }
  .ch {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-m);
  }
  .ch:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .ch.sel { background: var(--secondary-container); }
  .ch.read .text { opacity: 0.45; }
  .row {
    flex: 1;
    min-width: 0;
    user-select: none; /* Shift+click selects chapters, not the text between two clicks */
    border-radius: var(--radius-m);
    display: block;
    padding: 12px 12px;
  }
  .row:focus-visible { outline-offset: -2px; } /* inside the rounded row, not a box around it */
  .text .muted { min-height: 1lh; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name :global(.icon) { vertical-align: -3px; margin-right: 2px; }
  .name :global(.bm) { color: var(--primary); }
  /* Unread chapters get an accent dot before the name, like the old app. */
  .unread-dot { display: inline-block; width: 8px; height: 8px; margin: 0 8px 1px 0; border-radius: 50%; background: var(--primary); vertical-align: middle; }
  .sel-actions { display: flex; align-items: center; }
  .sel-actions.bottom { display: none; }
  /* Phones: the actions move to a bar at the bottom, where the thumb is (like the Android app). */
  @media (max-width: 600px) {
    .sel-actions.top { display: none; }
    .sel-actions.bottom {
      display: flex;
      justify-content: space-around;
      padding: 4px 8px;
      border-top: 1px solid var(--outline-variant);
      background: var(--surface-container-high);
    }
  }
  .range-input {
    width: 100%;
    box-sizing: border-box;
    padding: 12px 14px;
    font: inherit;
    font-size: 18px;
    border-radius: var(--radius-s);
    border: 1px solid var(--outline);
    background: transparent;
    color: var(--on-surface);
  }
  .range-help { margin-top: 8px; color: var(--on-surface-variant); }
  .range-help.err { color: var(--error); }
  .row-actions {
    display: none;
    padding-right: 4px;
  }
  .ch:hover .row-actions { display: flex; }
  .hint {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    padding: 10px 20px 12px;
    border-top: 1px solid var(--outline-variant);
    color: var(--on-surface-variant);
  }
  .hint span { display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; }
  .hint kbd + kbd { margin-left: -2px; }
  .hint em { font-style: normal; color: var(--on-surface-variant); opacity: 0.85; }
  .opt-label { margin: 8px 0 6px; }
  .opt-chips { display: flex; flex-wrap: wrap; gap: 8px; }
  .opt-hint { margin: 12px 0 0; }
  .cat { display: flex; align-items: center; gap: 12px; padding: 8px 0; color: var(--on-surface); }
  :global(.spin) { animation: spin 0.9s linear infinite; }
  .menu-wrap { position: relative; }
  .menu-scrim { position: fixed; inset: 0; z-index: 30; }
  .menu {
    position: absolute;
    right: 0;
    top: 44px;
    z-index: 31;
    min-width: 200px;
    padding: 8px 0;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.3);
  }
  .menu button {
    display: block;
    width: 100%;
    padding: 12px 16px;
    border: none;
    background: none;
    text-align: left;
  }
  .menu button:hover { background: color-mix(in srgb, var(--on-surface) 8%, transparent); }
</style>
