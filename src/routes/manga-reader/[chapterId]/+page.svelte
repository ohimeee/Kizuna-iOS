<script lang="ts">
  // Manga reader. Separate from the novel reader (as on Android). Modes: webtoon (continuous
  // vertical scroll), paged left-to-right, right-to-left or vertical. Progress is the page index,
  // stored in the same chapter fields the novel reader uses.
  import PullHint from "$lib/reader/PullHint.svelte";
  import { pullCommits, pullDistance } from "$lib/reader/chapterPull";
  import { saveProgress } from "$lib/progress";
  import { page } from "$app/state";
  import { afterNavigate, goto } from "$app/navigation";
  import { api, errorText, type Chapter } from "$lib/api";
  import { aheadToDownload, missingBetween, neighbour } from "$lib/reader/chapterNav";
  import { findCrop, halfViewBox, viewBox, type Crop } from "$lib/reader/cropBorders";
  import { downloads } from "$lib/downloads.svelte";
  import { hiddenByPrefs, prefsFor } from "$lib/chapterPrefs";
  import Icon from "$lib/components/Icon.svelte";
  import Select from "$lib/components/Select.svelte";
  import ChapterListPanel from "$lib/reader/ChapterListPanel.svelte";
  import { darkPanels, mangaApi, mangaPageImage, type MangaPageRef } from "$lib/manga";
  import { progressPercent } from "$lib/reader/paragraphs";
  import { settings, type MangaMode } from "$lib/settings.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { openWebView, pageAddress, WEB_PAGE_LABEL } from "$lib/webPage";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, tick, untrack } from "svelte";
  import { isAndroid, isMobile } from "$lib/platform";
  import { keepPlace } from "$lib/reader/keepPlace";
  import { deleteWhenLeft, keepScreenOn, setOrientation, volumeKeys } from "$lib/reader/device";
  import { TAP_LAYOUTS, tapRects, tapRegion, type TapInvert, type TapLayout, type TapRegion } from "$lib/reader/tapZones";
  import * as haptics from "$lib/haptics";
  import { toast } from "$lib/components/Toasts.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { webUrl } from "$lib/webUrl";
  import { appLock } from "$lib/appLock.svelte";
  import { nativeSession, openNativeReader } from "$lib/reader/nativeReader";
  import { readingOrder } from "$lib/scanlators";
  import { clamp, clampPan, DOUBLE_TAP_SCALE, MAX_SCALE, MIN_SCALE, scrollAfterZoom, settleStrip, stripDoubleTap, stripPinch, stripShift, swipeCommits, zoomAt } from "$lib/reader/zoom";

  const PRELOAD_AHEAD = 4;

  const chapterId = $derived(Number(page.params.chapterId));
  const s = $derived(settings.values);
  let chapter = $state<Chapter | null>(null);
  // This series' own mode if one was picked in the reader, else the default.
  const mode = $derived<MangaMode>((chapter && s.mangaModeBySeries[chapter.novelId]) || s.mangaReaderMode);
  const paged = $derived(mode !== "webtoon");
  const rtl = $derived(mode === "paged-rtl");
  /** Paged vertical: one page at a time, swiped up / down (Mihon's vertical pager). */
  const vertical = $derived(mode === "paged-vertical");
  function setMode(m: MangaMode) {
    if (!chapter) return;
    settings.set("mangaModeBySeries", { ...s.mangaModeBySeries, [chapter.novelId]: m });
  }

  let chapters = $state<Chapter[]>([]);
  let title = $state("");
  let sourceId = $state("");
  let baseUrl = $state<string | null>(null); // manga plugins store site paths
  let pages = $state<MangaPageRef[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let failed = $state<Record<number, number>>({}); // page index → retry counter

  let current = $state(0);
  let atEnd = $state(false);
  let zoom = $state(1);
  let showControls = $state(false);
  let showChapterList = $state(false);
  let showSettings = $state(false);
  let scroller: HTMLElement | undefined = $state();
  let wrapEl: HTMLElement | undefined = $state();
  let stripEl: HTMLElement | undefined = $state();

  // `slideX` is the swipe offset along the paging axis (vertical in paged vertical mode).
  // Touch (phones/tablets): pinch and double-tap zoom, swipe to turn pages. `pan` and `slideX`
  // move the paged page (zoom panning / the swipe); `wz` is the webtoon strip's zoom.
  const isTouch = isMobile || (typeof matchMedia !== "undefined" && matchMedia("(pointer: coarse)").matches);
  let pan = $state({ x: 0, y: 0 });
  let slideX = $state(0);
  let live = $state(false); // a finger is driving the transform: no transition
  let wz = $state(1);

  // Next / previous skip the groups hidden on the details page (Groups chip).
  const order = $derived(readingOrder(chapters, (chapter && s.excludedScanlators[String(chapter.novelId)]) || [], chapterId));
  const index = $derived(order.findIndex((c) => c.id === chapterId));
  let downloadedIds = $state<Set<number>>(new Set());
  /** Download ahead while reading (library titles only): queue the next few unread chapters. */
  let favorite = false;
  function downloadAhead(id: number) {
    const n = settings.values.downloadAhead;
    if (!favorite || !n) return;
    const ids = aheadToDownload(order, id, n, (x) => downloadedIds.has(x) || !!downloads.status[x]);
    if (ids.length) api.downloadsEnqueue(ids).then(() => downloads.refresh()).catch(() => {});
  }

  const skipRules = $derived({ skipRead: s.readerSkipRead, skipFiltered: s.readerSkipFiltered, skipDuplicates: s.readerSkipDuplicates });
  const isHidden = $derived.by(() => {
    const p = prefsFor(s.chapterPrefsBySeries, s.chapterPrefsDefault, chapter?.novelId ?? 0);
    return (c: Chapter) => hiddenByPrefs(c, p, downloadedIds);
  });
  const prev = $derived(index >= 0 ? neighbour(order, chapterId, -1, skipRules, isHidden) : null);
  const next = $derived(index >= 0 ? neighbour(order, chapterId, 1, skipRules, isHidden) : null);
  const missing = $derived(chapter && next ? missingBetween(chapter, next) : 0);
  const percent = $derived(progressPercent(current, pages.length, atEnd));

  let loadGen = 0;
  $effect(() => {
    const id = chapterId;
    untrack(() => load(id));
  });

  async function webView() {
    if (chapter) await openWebView(await pageAddress(chapter.id, webUrl(chapter.url, baseUrl), true));
  }
  async function load(id: number) {
    const gen = ++loadGen;
    loading = true;
    error = null;
    failed = {};
    showChapterList = false;
    pull = null;
    try {
      const ch = await api.chapterGet(id);
      if (gen !== loadGen) return;
      chapter = ch;
      if (!chapters.length || chapters[0].novelId !== ch.novelId) {
        const view = await api.novelGet(ch.novelId);
        if (gen !== loadGen) return;
        chapters = view.chapters;
        downloadedIds = new Set(view.downloaded ?? []);
        title = view.novel.title;
        favorite = view.novel.favorite;
        sourceId = view.novel.sourceId;
        baseUrl = view.source?.baseUrl ?? null;
      }
      if (native) return void readNatively(ch);
      // Fetched ahead while the previous chapter was ending (see prepareNext), or now.
      const list = nextPages.get(id) ?? (await mangaApi.pages(id));
      nextPages.delete(id);
      if (gen !== loadGen) return;
      resetPageQueue();
      pages = list;
      crops = {};
      wide = {};
      half = 0;
      backHalf = false;
      loading = false;
      downloadAhead(ch.id);
      resetTouchZoom();
      slideX = 0;
      const start = ch.read ? 0 : Math.min(ch.lastParagraph, Math.max(0, list.length - 1));
      current = start;
      startPage = start;
      atEnd = false;
      await tick();
      if (!paged) scrollToPage(start, "instant");
    } catch (e) {
      if (gen === loadGen) {
        error = errorText(e);
        loading = false;
      }
    }
  }

  // ---- Android's native reader (this page reads only if it fails to open) ----
  // It opens over this page, which shows only the reader's background, so there's one loading circle.
  let stayOnWeb = $state(false);
  const native = $derived(isAndroid && !stayOnWeb);
  let left = false;
  onMount(() => () => void (left = true));
  async function readNatively(ch: Chapter) {
    appLock.nativeReaderOpened();
    let result;
    try {
      result = await openNativeReader(nativeSession(title, ch, order, skipRules, isHidden, s, mode, { baseUrl, favorite }));
    } catch (e) {
      console.warn("native reader", e);
      appLock.nativeReaderClosed(false);
      stayOnWeb = true;
      if (!left) load(ch.id);
      return;
    }
    appLock.nativeReaderClosed(result.reason === "locked");
    if (s.deleteAfterRead && result.visited.length) api.downloadsDeleteRead(result.visited).catch(() => {});
    // Settings, bookmarks and read marks may have changed there.
    await settings.load().catch(console.error);
    chapters = [];
    if (left) return; // a notification or the widget opened another page
    // "cleared": the app was opened again from its icon, which closes the reader; carry on where it
    // was. "reopen": the chapter order has to be worked out again.
    if (result.reason === "cleared" || result.reason === "reopen") {
      if (result.chapterId === chapterId) load(chapterId);
      else goto(`/manga-reader/${result.chapterId}`, { replaceState: true });
    } else back();
  }

  // ---- progress ---------------------------------------------------------------------------
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  function scheduleSave() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveNow, 500);
  }
  function saveNow() {
    clearTimeout(saveTimer);
    if (!chapter || loading || error || !pages.length) return;
    const markRead = atEnd || chapter.read;
    const p = percent;
    if (chapter.lastParagraph === current && chapter.read === markRead && chapter.progress === p) return;
    chapter.lastParagraph = current;
    chapter.read = markRead;
    chapter.progress = p;
    const inList = chapters.find((c) => c.id === chapter!.id);
    if (inList) Object.assign(inList, { lastParagraph: current, read: markRead, progress: p });
    saveProgress(chapter.id, current, p, markRead).catch(console.error);
  }

  // Webtoon: the current page is the one crossing the upper third of the viewport.
  let ticking = false;
  function onScroll() {
    if (ticking || !scroller || paged) return;
    ticking = true;
    requestAnimationFrame(() => {
      ticking = false;
      if (!scroller) return;
      const probe = scroller.scrollTop + scroller.clientHeight / 3;
      const nodes = scroller.querySelectorAll<HTMLElement>("[data-p]");
      let found = 0;
      for (let i = 0; i < nodes.length; i++) {
        if (nodes[i].offsetTop <= probe) found = i;
        else break;
      }
      current = found;
      // The bottom counts only once every page has its real height. Pages not fetched
      // yet are 200 px placeholders, so a fling could reach the bottom from page 6 of 9 and mark
      // the chapter read.
      atEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 8 && stripSized();
      scheduleSave();
    });
  }

  function scrollToPage(i: number, behavior: ScrollBehavior = "smooth") {
    scroller?.querySelector<HTMLElement>(`[data-p="${i}"]`)?.scrollIntoView({ block: "start", behavior });
  }

  // Paged: move by one page; past either end goes to the adjacent chapter.
  function step(delta: number) {
    if (!paged) {
      scroller?.scrollBy({ top: delta * scroller.clientHeight * 0.85, behavior: "smooth" });
      return;
    }
    // Split wide pages: a wide page's second half is a step of its own.
    if (splitting && wide[current]) {
      if (delta > 0 && half === 0) return turnHalf(1);
      if (delta < 0 && half === 1) return turnHalf(0);
    }
    const target = current + delta;
    if (target < 0) return goChapter(prev);
    if (target >= pages.length) return finishAndNext();
    resetTouchZoom();
    current = target;
    // Going back onto a wide page starts at its second half (once it's known to be wide).
    half = delta < 0 && splitting && wide[target] ? 1 : 0;
    backHalf = delta < 0 && splitting && wide[target] === undefined;
    atEnd = current >= pages.length - 1;
    scheduleSave();
  }

  function turnHalf(h: 0 | 1) {
    resetTouchZoom();
    half = h;
  }

  /** The slider (and "Scroll to top"): straight to a page, with the bars left up. */
  function seekTo(i: number) {
    showControls = true;
    if (paged) {
      resetTouchZoom();
      current = i;
      half = 0;
      backHalf = false;
      atEnd = current >= pages.length - 1;
      scheduleSave();
    } else scrollToPage(i, "instant");
  }

  // ---- chapters ---------------------------------------------------------------------------
  function goChapter(c: Chapter | null) {
    if (!c) return;
    saveNow();
    goto(`/manga-reader/${c.id}`, { replaceState: true });
  }

  async function finishAndNext() {
    if (chapter && !chapter.read) {
      chapter.read = true;
      await saveProgress(chapter.id, Math.max(0, pages.length - 1), 100, true);
    }
    goChapter(next);
  }

  // Page that opened the reader (chapter switches replace the entry, so only the first counts).
  let openedFrom: string | null = null;
  afterNavigate(({ from }) => {
    if (openedFrom === null) openedFrom = from?.url?.pathname ?? "";
  });

  function back() {
    saveNow();
    const details = chapter ? `/novel/${chapter.novelId}` : null;
    // Step back to the details page instead of stacking a second copy of it, so its own back
    // button still reaches the source/library. From History/Updates, swap the reader for details.
    if (!details || openedFrom === details) history.back();
    else goto(details, { replaceState: true });
  }

  async function toggleBookmark() {
    if (!chapter) return;
    const b = !chapter.bookmark;
    await api.chaptersSetBookmark([chapter.id], b);
    chapter.bookmark = b;
    const inList = chapters.find((c) => c.id === chapter!.id);
    if (inList) inList.bookmark = b;
  }

  // ---- input ------------------------------------------------------------------------------
  function onKey(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement).tagName;
    if (tag === "INPUT" && (e.target as HTMLInputElement).type !== "range") return;
    if (tag === "INPUT" && e.key.startsWith("Arrow")) return; // a focused slider owns its arrow keys
    const fwd = rtl ? -1 : 1;
    switch (e.key) {
      case "ArrowRight": paged ? step(fwd) : goChapter(next); break;
      case "ArrowLeft": paged ? step(-fwd) : goChapter(prev); break;
      // long strip: scroll here, not natively (native arrows only work while the pages have focus)
      case "ArrowDown": paged ? step(1) : scroller?.scrollBy({ top: 80, behavior: "smooth" }); break;
      case "ArrowUp": paged ? step(-1) : scroller?.scrollBy({ top: -80, behavior: "smooth" }); break;
      case "PageDown": case " ": step(e.shiftKey ? -1 : 1); break;
      case "PageUp": step(-1); break;
      case "Home": paged ? (current = 0) : scroller?.scrollTo({ top: 0 }); break;
      case "End": paged ? (current = pages.length - 1) : scroller?.scrollTo({ top: scroller.scrollHeight }); break;
      case "]": goChapter(next); break;
      case "[": goChapter(prev); break;
      case "c": case "C": showChapterList = !showChapterList; break;
      case "s": case "S": showSettings = !showSettings; break;
      case "b": case "B": toggleBookmark(); break;
      case "+": case "=": zoom = Math.min(3, +(zoom + 0.1).toFixed(2)); break;
      case "-": zoom = Math.max(0.3, +(zoom - 0.1).toFixed(2)); break;
      case "0": zoom = 1; break;
      case "F11": settings.set("fullscreen", !s.fullscreen); break;
      case "Escape":
        if (showChapterList) showChapterList = false;
        else if (showSettings) showSettings = false;
        else if (s.fullscreen) settings.set("fullscreen", false);
        else back();
        break;
      default: return;
    }
    e.preventDefault();
  }

  function onWheel(e: WheelEvent) {
    if (e.ctrlKey) {
      e.preventDefault();
      zoom = Math.min(3, Math.max(0.3, +(zoom - Math.sign(e.deltaY) * 0.1).toFixed(2)));
    } else if (paged) {
      e.preventDefault();
      step(e.deltaY > 0 ? 1 : -1);
    }
  }

  /** Paged: tap left/right thirds to turn pages, middle to toggle the chrome. */
  function onPageClick(e: MouseEvent) {
    if ((e.target as HTMLElement).closest("button, a, input")) return;
    if (Date.now() - lastTouchAt < 800) return; // touch taps are handled in onTouchEnd
    tapAt(e.clientX, e.clientY);
  }
  /** Which way a tap zone moves: +1 later in the chapter, -1 earlier (sides follow R→L). */
  function regionStep(r: TapRegion): number {
    if (r === "next") return 1;
    if (r === "prev") return -1;
    return (r === "right") !== (paged && rtl) ? 1 : -1;
  }
  function tapAt(clientX: number, clientY: number) {
    // With the menu open any tap just closes it (as in Mihon), so a zone can't hide behind it.
    if (showControls || (paged && zoom > 1.01)) return void (showControls = !showControls);
    const r = tapRegion(tapLayout, s.mangaTapInvert, clientX / window.innerWidth, clientY / window.innerHeight);
    if (r === "menu") return void (showControls = !showControls);
    if (paged) step(regionStep(r));
    else scroller?.scrollBy({ top: regionStep(r) * scroller.clientHeight * 0.75, behavior: "smooth" });
  }

  const tapLayout = $derived<TapLayout>(paged ? s.mangaTapPaged : s.mangaTapWebtoon);
  /** Shows where the zones are for a moment after the layout or inversion changes. */
  let zonesShown = $state(false);
  let zonesTimer: ReturnType<typeof setTimeout> | undefined;
  let zonesPending = false;
  function flashZones() {
    // Changed from the settings sheet, which covers the page: show them once it closes.
    if (showSettings || showControls) return void (zonesPending = true);
    zonesShown = true;
    clearTimeout(zonesTimer);
    zonesTimer = setTimeout(() => (zonesShown = false), 2500);
  }
  function setTapLayout(v: TapLayout) {
    settings.set(paged ? "mangaTapPaged" : "mangaTapWebtoon", v);
    flashZones();
  }
  function setTapInvert(v: TapInvert) {
    settings.set("mangaTapInvert", v);
    flashZones();
  }
  $effect(() => {
    if (!showSettings && !showControls && zonesPending) {
      zonesPending = false;
      untrack(flashZones);
    }
  });
  const zoneLabel = (r: TapRegion) => (regionStep(r) > 0 ? "Next" : "Previous");

  // ---- touch: pinch, double tap, swipe ----------------------------------------------------
  function resetTouchZoom() {
    if (!isTouch) return;
    zoom = 1;
    pan = { x: 0, y: 0 };
  }

  type Drag = {
    kind: "pending" | "swipe" | "pan" | "pull" | "none";
    x0: number; y0: number; t0: number; lastX: number; lastT: number; vx: number; pan0: { x: number; y: number };
    atTop: boolean; atBottom: boolean; // webtoon: where the strip was when the finger went down
  };
  type Pinch = { kind: "pinch"; d0: number; s0: number; mid0: { x: number; y: number }; center: { x: number; y: number }; v0: { s: number; x: number; y: number }; r: number;
    /** Webtoon: the strip before the pinch (stripShift); absent when its pages stick out of it. */
    strip?: { left: number; width: number; originX: number };
  };
  let g: Drag | Pinch | { kind: "done" } | null = null;
  let lastTouchAt = 0;
  let lastTap = { t: 0, x: 0, y: 0 };
  let tapTimer: ReturnType<typeof setTimeout> | undefined;

  const dist = (a: Touch, b: Touch) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
  const midpoint = (a: Touch, b: Touch) => ({ x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2 });
  const pageSize = () => ({ w: wrapEl?.offsetWidth ?? 0, h: wrapEl?.offsetHeight ?? 0 });
  const viewSize = () => ({ w: scroller?.clientWidth ?? 0, h: scroller?.clientHeight ?? 0 });
  const stageCenter = () => {
    const r = scroller!.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  };
  const panOf = (v: { x: number; y: number }) => ({ x: v.x, y: v.y });
  /** How far a page wider than the screen can pan each way at the current zoom (0 = it fits). */
  const overflowX = () => Math.max(0, (pageSize().w * zoom - viewSize().w) / 2);

  /** Paged: a page loaded. Smart fit learns whether it's a spread; a page wider than the screen
   *  starts at the zoom start side (auto: the left edge for L→R, the right edge for R→L). */
  // Paged: the page shows once it's fully decoded (a spinner until then), instead of painting in
  // piece by piece.
  let pageReady = $state(false);
  $effect(() => {
    void current;
    void failed[current];
    pageReady = false;
  });

  function onPageLoad(img: HTMLImageElement) {
    img.decode().catch(() => {}).then(() => (pageReady = true));
    const isWide = img.naturalWidth > img.naturalHeight;
    wide[current] = isWide;
    if (backHalf && splitting && isWide) half = 1;
    backHalf = false;
    // A split or rotated spread isn't wider than the screen any more.
    spread = isWide && s.mangaWidePages === "normal";
    if (s.mangaCropBorders && crops[current] === undefined) crops[current] = measureCrop(img);
    applyZoomStart();
  }

  // Crop borders: each page's plain margins, measured once on a small copy of it.
  let crops = $state<Record<number, Crop>>({});

  // Wide pages (paged modes): split into two steps, or rotated to fit the screen. `wide` is learnt
  // as pages load (and preload); `half` is the half shown of a split wide page (0 = the one read
  // first: left for L→R, right for R→L).
  let wide = $state<Record<number, boolean>>({});
  let half = $state<0 | 1>(0);
  /** Went back onto a page not yet known to be wide: show its second half if it turns out wide. */
  let backHalf = false;
  const splitting = $derived(paged && !vertical && s.mangaWidePages === "split");
  const rotating = $derived(paged && s.mangaWidePages === "rotate");
  /** The page image's object-view-box: its half when split, else its crop. */
  function pageBox(i: number): string | null {
    if (splitting && wide[i]) {
      const firstSide = rtl ? "right" : "left";
      const side = half === 0 ? firstSide : firstSide === "left" ? "right" : "left";
      return halfViewBox(s.mangaCropBorders ? crops[i] : undefined, side);
    }
    return s.mangaCropBorders ? viewBox(crops[i]) : null;
  }
  function measureCrop(img: HTMLImageElement): Crop {
    const none = { top: 0, right: 0, bottom: 0, left: 0 };
    try {
      const w = Math.min(160, img.naturalWidth);
      const h = Math.max(1, Math.round((img.naturalHeight / img.naturalWidth) * w));
      const canvas = document.createElement("canvas");
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return none;
      ctx.drawImage(img, 0, 0, w, h);
      return findCrop(ctx.getImageData(0, 0, w, h).data, w, h);
    } catch {
      return none; // e.g. an image the canvas may not read
    }
  }
  async function applyZoomStart() {
    await tick();
    if (!isTouch || !paged || zoom > 1.01 || g) return;
    const mx = overflowX();
    if (!mx) return;
    const side = s.mangaZoomStart === "auto" ? (rtl ? "right" : "left") : s.mangaZoomStart;
    live = true;
    pan = { x: side === "left" ? mx : side === "right" ? -mx : 0, y: 0 };
    requestAnimationFrame(() => (live = false));
  }
  /** Is there a page in this chapter that way? delta -1 = back, +1 = forward. */
  const canTurnPage = (delta: number) =>
    (splitting && wide[current] && (delta > 0 ? half === 0 : half === 1)) || (delta > 0 ? current < pages.length - 1 : current > 0);

  // ---- pull to the next / previous chapter ------------------------------------------------
  // Past the end of a chapter (webtoon: drag up at the bottom; paged: swipe on from the last page)
  // the strip or page follows the finger with the shared two-phase resistance (chapterPull.ts) and
  // a hint names the chapter; reaching the hard limit opens it straight away, as in the novel
  // reader. The same at the start goes to the previous chapter. Letting go early springs back.
  type PullSide = "top" | "bottom" | "left" | "right";
  let pull = $state<{ dir: 1 | -1; side: PullSide; px: number } | null>(null);
  const pullTarget = $derived(pull ? (pull.dir > 0 ? next : prev) : null);

  /** Finger travel → how far the strip/page follows. True when it reached the limit and the
   *  chapter is switching (the rest of this touch is then ignored). */
  function setPull(dir: 1 | -1, side: PullSide, travel: number): boolean {
    const has = dir > 0 ? !!next : !!prev;
    const px = pullDistance(travel, has);
    pull = { dir, side, px };
    if (!pullCommits(px, has)) return false;
    pull = null;
    resetPullVisual(false);
    g = { kind: "done" };
    live = false;
    haptics.impact("medium");
    if (dir > 0) finishAndNext();
    else goChapter(prev);
    return true;
  }

  function resetPullVisual(animate: boolean) {
    if (paged) slideX = 0;
    else if (stripEl) {
      stripEl.style.transition = animate ? "transform 180ms ease-out" : "none";
      stripEl.style.transform = "";
    }
  }

  /** Lets go of a pull short of the limit: springs back. */
  function endPull() {
    pull = null;
    resetPullVisual(true);
  }

  // ---- long-press a page: save / share it ------------------------------------------------
  let pressTimer: ReturnType<typeof setTimeout> | undefined;
  let pageMenu = $state<number | null>(null);
  // The click some webviews send when the long-pressing finger lifts mustn't close the menu.
  let menuOpenedAt = 0;
  const closePageMenu = () => {
    if (performance.now() - menuOpenedAt > 400) pageMenu = null;
  };
  /** The page under a screen point: the shown page when paged, the strip slot otherwise. */
  function pageAt(x: number, y: number): number | null {
    if (paged) return pages[current] ? current : null;
    const slot = (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>("[data-p]");
    return slot ? Number(slot.dataset.p) : null;
  }
  function openPageMenu(x: number, y: number) {
    const i = pageAt(x, y);
    if (i === null) return;
    haptics.impact("medium");
    pageMenu = i;
    menuOpenedAt = performance.now();
  }
  const pageStem = (i: number) => `${title} - ${chapter?.name ?? "Chapter"} - p${i + 1}`;
  async function pageAction(action: "save" | "share" | "cover") {
    const i = pageMenu;
    pageMenu = null;
    if (i === null || !pages[i]) return;
    try {
      // The page as the site has it, also with dark panel gaps on.
      const args = { uri: mangaPageImage(sourceId, pages[i]), stem: pageStem(i) };
      if (action === "cover") {
        if (!chapter) return;
        await api.novelCoverSetPage(chapter.novelId, args.uri);
        toast("Cover changed");
      } else if (action === "share") await invoke("manga_page_share", args);
      else {
        const where = await invoke<string>("manga_page_save", args);
        if (where) toast(`Page saved to ${where}`);
      }
    } catch (err) {
      toast(`Couldn't ${action === "cover" ? "set the cover" : `${action} the page`}: ${errorText(err)}`);
    }
  }
  function onContextMenu(e: MouseEvent) {
    if (isTouch || loading || error) return;
    e.preventDefault();
    openPageMenu(e.clientX, e.clientY);
  }

  function onTouchStart(e: TouchEvent) {
    lastTouchAt = Date.now();
    clearTimeout(pressTimer);
    if (!scroller || loading || error || !pages.length) return;
    if ((e.target as HTMLElement).closest("button, a, input")) return;
    if (paged) e.stopPropagation(); // the page owns horizontal swipes (no edge swipe-back here)
    if (e.touches.length === 2) {
      clearTimeout(tapTimer);
      const a = e.touches[0];
      const b = e.touches[1];
      const mid0 = midpoint(a, b);
      if (paged) {
        slideX = 0;
        live = true;
        g = { kind: "pinch", d0: dist(a, b), s0: zoom, mid0, center: stageCenter(), v0: { s: zoom, ...pan }, r: 1 };
      } else if (stripEl) {
        const r = stripEl.getBoundingClientRect();
        stripEl.style.transition = "none";
        stripEl.style.transformOrigin = `${mid0.x - r.left}px ${mid0.y - r.top}px`;
        g = { kind: "pinch", d0: dist(a, b), s0: wz, mid0, center: { x: 0, y: 0 }, v0: { s: 1, x: 0, y: 0 }, r: 1, strip: stripBox(r, mid0.x) };
      }
      e.preventDefault();
    } else if (e.touches.length === 1 && g?.kind !== "done") {
      const t = e.touches[0];
      const now = performance.now();
      const atTop = scroller.scrollTop <= 1;
      const atBottom = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2;
      // lastX / vx track the paging axis: Y in paged vertical mode
      g = { kind: "pending", x0: t.clientX, y0: t.clientY, t0: now, lastX: paged && vertical ? t.clientY : t.clientX, lastT: now, vx: 0, pan0: { ...pan }, atTop, atBottom };
      const { clientX: px, clientY: py } = t;
      pressTimer = setTimeout(() => {
        if (g?.kind !== "pending") return;
        g = { kind: "done" }; // the finger lifting now isn't a tap
        openPageMenu(px, py);
      }, 500);
    }
  }

  function onTouchMove(e: TouchEvent) {
    if (g?.kind !== "pending" || Math.hypot(e.touches[0].clientX - g.x0, e.touches[0].clientY - g.y0) >= 10) clearTimeout(pressTimer);
    if (!g || g.kind === "done") return;
    if (g.kind === "pinch") {
      if (e.touches.length < 2) return;
      e.preventDefault();
      const a = e.touches[0];
      const b = e.touches[1];
      const ratio = dist(a, b) / g.d0;
      if (paged) {
        // zoom around where the pinch started, and follow the fingers as they move together
        const mid = midpoint(a, b);
        const v = zoomAt(g.v0, clamp(g.s0 * ratio, MIN_SCALE * 0.8, MAX_SCALE), { x: g.mid0.x - g.center.x, y: g.mid0.y - g.center.y });
        zoom = v.s;
        pan = { x: v.x + mid.x - g.mid0.x, y: v.y + mid.y - g.mid0.y };
      } else if (stripEl) {
        g.r = stripPinch(g.s0, ratio) / g.s0;
        stripEl.style.transform = stripTransform(g.r, g.strip);
      }
      return;
    }
    const t = e.touches[0];
    const dx = t.clientX - g.x0;
    const dy = t.clientY - g.y0;
    const now = performance.now();
    const axisPos = paged && vertical ? t.clientY : t.clientX;
    g.vx = (axisPos - g.lastX) / Math.max(1, now - g.lastT);
    g.lastX = axisPos;
    g.lastT = now;
    if (g.kind === "pending") {
      if (!paged) {
        // webtoon: a vertical drag past the bottom (or top) of the strip is a chapter pull; it must
        // be claimed on the first moves, before WebKit starts its own (uncancelable) scroll
        const vertical = Math.abs(dy) >= Math.abs(dx);
        const pulling = vertical && ((g.atBottom && dy < 0) || (g.atTop && dy > 0));
        if (!pulling) {
          if (Math.hypot(dx, dy) >= 10) g = null; // native scrolling
          return;
        }
        e.preventDefault();
        if (Math.hypot(dx, dy) < 10) return;
        g.kind = "pull";
        if (stripEl) stripEl.style.transition = "none";
      } else {
        if (Math.hypot(dx, dy) < 10) return;
        const alongAxis = vertical ? Math.abs(dy) > Math.abs(dx) : Math.abs(dx) > Math.abs(dy);
        // A page wider than the screen (smart fit spreads, fit height) pans at 100 % too, until its
        // edge: dragging on past the edge it already shows turns the page instead.
        const mx = !vertical && zoom <= 1.01 ? overflowX() : 0;
        const atEdge = (dx < 0 && g.pan0.x <= -mx + 1) || (dx > 0 && g.pan0.x >= mx - 1);
        g.kind = zoom > 1.01 || (mx > 0 && !(alongAxis && atEdge)) ? "pan" : alongAxis ? "swipe" : "none";
        live = true;
      }
    }
    e.preventDefault();
    if (g.kind === "pull") {
      // webtoon: the strip follows the finger; dy < 0 = up at the bottom = next chapter
      const dir = dy < 0 ? 1 : -1;
      if ((dir > 0 && g.atBottom) || (dir < 0 && g.atTop)) {
        if (setPull(dir, dir > 0 ? "bottom" : "top", Math.abs(dy))) return;
        if (stripEl) stripEl.style.transform = `translateY(${-dir * pull!.px}px)`;
        return;
      }
      pull = null; // dragged back past where it started
      if (stripEl) stripEl.style.transform = "";
    } else if (g.kind === "swipe") {
      // forward = towards the next page: a leftward drag in L→R, rightward in R→L, upward in vertical
      const da = vertical ? dy : dx;
      const delta = (da < 0 ? 1 : -1) * (rtl ? -1 : 1);
      if (canTurnPage(delta)) {
        pull = null;
        slideX = da;
      } else {
        // past the first/last page: pull for the previous/next chapter from that side
        if (setPull(delta as 1 | -1, vertical ? (da < 0 ? "bottom" : "top") : da < 0 ? "right" : "left", Math.abs(da))) return;
        slideX = Math.sign(da) * pull!.px;
      }
    } else if (g.kind === "pan") {
      pan = panOf(clampPan({ s: zoom, x: g.pan0.x + dx, y: g.pan0.y + dy }, pageSize(), viewSize()));
    }
  }

  function onTouchEnd(e: TouchEvent) {
    clearTimeout(pressTimer);
    if (!g) return;
    if (g.kind === "pinch") {
      finishPinch(g);
      g = e.touches.length ? { kind: "done" } : null; // ignore the finger left behind
      return;
    }
    if (g.kind === "done") {
      if (!e.touches.length) g = null;
      return;
    }
    live = false;
    const cancelled = e.type === "touchcancel";
    if (pull) endPull();
    else if (g.kind === "pull" && stripEl) stripEl.style.transform = "";
    else if (g.kind === "pending" && !cancelled && performance.now() - g.t0 < 350) onTap(g.x0, g.y0);
    else if (g.kind === "swipe") {
      const delta = (slideX < 0 ? 1 : -1) * (rtl ? -1 : 1);
      const size = vertical ? viewSize().h : viewSize().w;
      if (!cancelled && swipeCommits(slideX, g.vx, size) && canTurnPage(delta)) turnAnimated(delta, slideX < 0 ? -1 : 1);
      else slideX = 0;
    }
    g = null;
  }

  function finishPinch(p: Pinch) {
    if (paged) {
      live = false;
      if (zoom <= 1.01) {
        zoom = 1;
        pan = { x: 0, y: 0 };
      } else pan = panOf(clampPan({ s: zoom, ...pan }, pageSize(), viewSize()));
    } else if (scroller) {
      const r = scroller.getBoundingClientRect();
      commitWebtoonZoom(p.s0 * p.r, p.mid0.x - r.left, p.mid0.y - r.top);
    }
  }

  /** The strip's place before a zoom around screen x `x`, for `stripTransform`. Pages wider than the
   *  strip (original size, fit height) scroll sideways past its box, so it says nothing there. */
  function stripBox(r: DOMRect, x: number) {
    if (!scroller || (fit !== "width" && scroller.scrollWidth > scroller.clientWidth + 1)) return undefined;
    return { left: r.left - scroller.getBoundingClientRect().left, width: r.width, originX: x - r.left };
  }
  /** Webtoon: the live zoom, where the strip will be once it's laid out at that size. */
  function stripTransform(r: number, box?: { left: number; width: number; originX: number }) {
    const dx = box && scroller ? stripShift(box.left, box.width, box.originX, r, scroller.clientWidth) : 0;
    return `translateX(${dx}px) scale(${r})`;
  }

  /** Webtoon: swaps the live transform for a real layout at the new zoom, keeping (mx, my) still.
   *  Vertically it holds on to the page under that point (how far down it the point is), since the
   *  strip doesn't scale evenly (placeholders of not-yet-loaded pages, gaps, the 1x max width): a
   *  plain scaled scroll offset landed on another page, and zooming back out returned to it. */
  async function commitWebtoonZoom(newZ: number, mx: number, my: number) {
    if (!scroller || !stripEl) return;
    newZ = settleStrip(newZ);
    const y = scroller.getBoundingClientRect().top + my;
    // measured as shown, live transform included
    const slot = [...stripEl.querySelectorAll<HTMLElement>(".slot")].find((el) => el.getBoundingClientRect().bottom >= y);
    const before = slot?.getBoundingClientRect();
    const frac = before && before.height ? Math.min(1, Math.max(0, (y - before.top) / before.height)) : 0;
    const pos = scrollAfterZoom(scroller.scrollLeft, scroller.scrollTop, mx, my, newZ / wz);
    stripEl.style.transition = "none";
    stripEl.style.transform = "";
    wz = newZ;
    await tick();
    scroller.scrollLeft = pos.left;
    if (slot?.isConnected) {
      const after = slot.getBoundingClientRect();
      scroller.scrollTop += after.top + frac * after.height - y;
    } else scroller.scrollTop = pos.top;
    onScroll(); // zoomed out, the page on screen can change without a scroll
  }

  function onTap(x: number, y: number) {
    const now = performance.now();
    clearTimeout(tapTimer);
    if (now - lastTap.t < 280 && Math.hypot(x - lastTap.x, y - lastTap.y) < 40) {
      lastTap.t = 0;
      return doubleTap(x, y);
    }
    lastTap = { t: now, x, y };
    tapTimer = setTimeout(() => tapAt(x, y), 260);
  }

  function doubleTap(x: number, y: number) {
    if (!scroller) return;
    if (paged) {
      if (zoom > 1.01) {
        zoom = 1;
        pan = { x: 0, y: 0 };
      } else {
        const c = stageCenter();
        const v = clampPan(zoomAt({ s: zoom, ...pan }, DOUBLE_TAP_SCALE, { x: x - c.x, y: y - c.y }), pageSize(), viewSize());
        zoom = v.s;
        pan = panOf(v);
      }
      return;
    }
    // webtoon: animate a transform to the target, then lay it out for real
    if (!stripEl) return;
    const target = stripDoubleTap(wz);
    const sr = stripEl.getBoundingClientRect();
    const r = scroller.getBoundingClientRect();
    stripEl.style.transformOrigin = `${x - sr.left}px ${y - sr.top}px`;
    stripEl.style.transition = matchMedia("(prefers-reduced-motion: reduce)").matches ? "none" : "transform 180ms ease-out";
    stripEl.style.transform = stripTransform(target / wz, stripBox(sr, x));
    setTimeout(() => commitWebtoonZoom(target, x - r.left, y - r.top), 190);
  }

  /** A swipe let go past the threshold: slide the page out, turn, slide the new one in. */
  function turnAnimated(delta: number, sign: number) {
    const w = vertical ? viewSize().h : viewSize().w;
    slideX = sign * w;
    setTimeout(() => {
      const before = chapterId;
      live = true;
      step(delta);
      if (chapterId !== before || loading) {
        slideX = 0;
        return;
      }
      slideX = -sign * w;
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          live = false;
          slideX = 0;
        }),
      );
    }, 180);
  }

  // Non-passive listeners: the handlers call preventDefault while they own a gesture.
  $effect(() => {
    const el = scroller;
    if (!el || !isTouch) return;
    const block = (e: Event) => e.preventDefault(); // WebKit's own page pinch
    el.addEventListener("touchstart", onTouchStart, { passive: false });
    el.addEventListener("touchmove", onTouchMove, { passive: false });
    el.addEventListener("touchend", onTouchEnd);
    el.addEventListener("touchcancel", onTouchEnd);
    el.addEventListener("gesturestart", block);
    return () => {
      el.removeEventListener("touchstart", onTouchStart);
      el.removeEventListener("touchmove", onTouchMove);
      el.removeEventListener("touchend", onTouchEnd);
      el.removeEventListener("touchcancel", onTouchEnd);
      el.removeEventListener("gesturestart", block);
    };
  });

  function retry(i: number) {
    failed[i] = (failed[i] ?? 0) + 1;
    if (failed[i] === 2) void freshList();
  }
  // The page list can be the saved copy (kept a week), whose image links may have expired. A page
  // that fails twice asks the source for the list again, once per chapter.
  let refreshedList = -1;
  async function freshList() {
    const ch = chapter;
    if (isAndroid || !ch || refreshedList === ch.id) return;
    refreshedList = ch.id;
    const gen = loadGen;
    const list = await mangaApi.pages(ch.id, true).catch(() => null);
    if (!list || gen !== loadGen || JSON.stringify(list) === JSON.stringify(pages)) return;
    pages = list;
    failed = {};
  }
  const pageUrl = (p: MangaPageRef) => {
    const url = mangaPageImage(sourceId, p);
    return s.mangaPanels === "dark" ? darkPanels(url) : url;
  };
  const src = (p: MangaPageRef, i: number) => {
    const base = pageUrl(p);
    return failed[i] ? `${base}&r=${failed[i]}` : base;
  };

  // ---- the next chapter, fetched ahead -----------------------------------------------------
  // Near the end of a chapter the next one's page list and first pages are fetched, so the pull or
  // the Next button opens it with its first page already in the image cache (as Mihon does).
  const NEXT_PRELOAD_PAGES = 3;
  const nextPages = new Map<number, MangaPageRef[]>();
  let nextPreloads: HTMLImageElement[] = [];
  let preparedFor: number | null = null;
  $effect(() => {
    const n = next;
    const nearEnd = !loading && pages.length > 0 && current >= pages.length - 3;
    if (!n || !nearEnd || preparedFor === n.id) return;
    preparedFor = n.id;
    untrack(() => prepareNext(n));
  });
  async function prepareNext(n: Chapter) {
    try {
      const list = nextPages.get(n.id) ?? (await mangaApi.pages(n.id));
      nextPages.set(n.id, list);
      nextPreloads = list.slice(0, NEXT_PRELOAD_PAGES).map((p) => {
        const img = new Image();
        img.src = pageUrl(p);
        return img;
      });
    } catch {
      preparedFor = null; // try again later in the chapter
    }
  }

  // ---- page loading order -----------------------------------------------------------------
  // Pages are fetched in reading order, a few at a time: the page on screen first, then the next
  // ones, then the one before. Letting the webview pick (lazy images in 200 px slots) started 15-20
  // downloads at once, and with a source's rate limit page 1 could wait behind page 18. Paged
  // mode preloads only once the page on screen has arrived. Fetched pages stay in the image cache,
  // so the <img> that shows one later gets it from disk.
  const MAX_PAGE_FETCHES = 3;
  let requested = $state<Record<number, true>>({});
  let settled = new Set<number>(); // loaded, or given up on
  let preloads: HTMLImageElement[] = [];
  // Webtoon pages show only once fully decoded (no dark box filling in piece by piece), and the
  // chapter's spinner stays until the page it opens on is ready.
  let shown = $state<Record<number, true>>({});
  let stripReady = $state(false);
  let startPage = 0;
  // Webtoon memory: every loaded page used to stay decoded until the chapter closed (a long chapter
  // took the WebView from ~100 MB to ~270 MB). Pages more than a few positions from the one on
  // screen let go of their image; their natural size stays on the <img> (width/height attributes),
  // so the strip keeps its exact layout, and coming back reloads them from the disk cache.
  const KEEP_BEHIND = 4;
  const KEEP_AHEAD = PRELOAD_AHEAD * 2 + 4;
  /** Zoomed out, that many more pages fit on the screen. */
  const reach = (n: number) => Math.ceil(n / Math.min(1, wz));
  let dims = $state<Record<number, { w: number; h: number }>>({});
  function releaseFarPages() {
    if (paged) return;
    for (const k of Object.keys(requested)) {
      const i = +k;
      if (i >= current - reach(KEEP_BEHIND) && i <= current + reach(KEEP_AHEAD)) continue;
      if (!settled.has(i) || !dims[i]) continue; // still loading, or never sized: leave it
      delete requested[i];
      delete shown[i];
      settled.delete(i);
    }
  }
  /** The pages from the one on screen to the end have their final height: sized once loaded (kept
   *  after release), or given up on. Earlier ones don't count: resuming mid-chapter never loads
   *  them, so waiting for them kept a finished chapter unread. */
  function stripSized() {
    for (let i = current; i < pages.length; i++) if (!dims[i] && !settled.has(i)) return false;
    return true;
  }
  function revealPage(img: HTMLImageElement, i: number) {
    if (img.naturalWidth && !dims[i]) dims[i] = { w: img.naturalWidth, h: img.naturalHeight };
    img.decode().catch(() => {}).then(() => {
      shown[i] = true;
      if (i === startPage || i === current) stripReady = true;
      pageSettled(i);
    });
  }
  function pageGaveUp(i: number) {
    if (i === startPage || i === current) stripReady = true;
    pageSettled(i);
  }
  function resetPageQueue() {
    shown = {};
    dims = {};
    stripReady = false;
    requested = {};
    settled = new Set();
    for (const img of preloads) {
      img.onload = img.onerror = null; // a late answer mustn't count for the next chapter
      img.src = "";
    }
    preloads = [];
  }
  function pageSettled(i: number) {
    settled.add(i);
    pumpPages();
  }
  function pumpPages() {
    if (!pages.length || loading) return;
    const last = pages.length - 1;
    const order: number[] = [];
    if (!paged) order.push(current);
    else if (!pageReady) return; // the page on screen comes first
    // Webtoon pages are often short slices of one long strip: look further ahead.
    const ahead = paged ? PRELOAD_AHEAD : reach(PRELOAD_AHEAD * 2);
    for (let i = current + 1; i <= Math.min(last, current + ahead); i++) order.push(i);
    if (current > 0) order.push(current - 1);
    let inFlight = Object.keys(requested).filter((k) => !settled.has(+k)).length;
    for (const i of order) {
      if (inFlight >= MAX_PAGE_FETCHES) break;
      if (requested[i] || (paged && i === current)) continue;
      requested[i] = true;
      inFlight++;
      if (paged) {
        // Paged: an off-screen Image warms the cache (and says whether the page is a wide spread).
        const img = new Image();
        img.onload = () => {
          wide[i] = img.naturalWidth > img.naturalHeight;
          pageSettled(i);
        };
        img.onerror = () => pageSettled(i);
        img.src = src(pages[i], i);
        preloads.push(img);
      }
    }
  }
  $effect(() => {
    void current;
    void pages;
    void pageReady;
    void paged;
    void loading;
    void wz;
    untrack(() => {
      releaseFarPages();
      pumpPages();
    });
  });

  $effect(() => {
    if (isMobile) return;
    getCurrentWindow().setFullscreen(s.fullscreen).catch(() => {});
  });
  // Phones: the system bars hide with the reader's bars, as in the novel reader
  $effect(() => {
    if (!isMobile) return;
    const hidden = !showControls;
    untrack(() => api.statusBarSetHidden(hidden).catch(() => {}));
  });
  onMount(() => () => {
    if (isMobile) api.statusBarSetHidden(false).catch(() => {});
    clearTimeout(tapTimer);
  });
  onMount(keepScreenOn);
  // Runs its cleanup for the chapter being left: on a chapter change and when the reader closes.
  $effect(() => deleteWhenLeft(chapterId, s.deleteAfterRead));
  // One call per change (no unlock in between, which could race the next lock); unlock on leave.
  $effect(() => setOrientation(s.mangaOrientation));
  onMount(() => () => setOrientation("free"));
  // Android: volume keys turn the page (paged) or scroll most of a screen (webtoon), like Mihon.
  $effect(() => {
    if (!s.volumeKeys) return;
    return volumeKeys((d) => {
      if (paged) step(d);
      else scroller?.scrollBy({ top: d * scroller.clientHeight * 0.75, behavior: "smooth" });
    }, s.volumeKeysInverted);
  });
  onMount(() => () => {
    saveNow();
    if (settings.values.fullscreen) getCurrentWindow().setFullscreen(false).catch(() => {});
  });

  // An error screen always keeps the top bar: without it there is no way back (no pages to tap).
  const chromeVisible = $derived((showControls || !!error) && !showChapterList);
  // E-ink flash on page turns (paged modes): a full-screen colour for 100 ms each, after the turn.
  let flash = $state<string | null>(null);
  let flashTimers: ReturnType<typeof setTimeout>[] = [];
  let lastFlashKey: string | null = null;
  $effect(() => {
    const key = `${chapterId}:${current}:${half}`;
    const mode = s.mangaFlash;
    untrack(() => {
      const first = lastFlashKey === null || !lastFlashKey.startsWith(`${chapterId}:`);
      const changed = key !== lastFlashKey;
      lastFlashKey = key;
      if (first || !changed || mode === "off" || !paged) return;
      flashTimers.forEach(clearTimeout);
      const colours = mode === "whiteblack" ? ["#fff", "#000"] : [mode === "white" ? "#fff" : "#000"];
      flash = colours[0];
      flashTimers = colours.map((_, i) => setTimeout(() => (flash = colours[i + 1] ?? null), 100 * (i + 1)));
    });
  });
  $effect(() => () => flashTimers.forEach(clearTimeout));

  /** Grayscale / invert as one CSS filter on the page images (none when both are off). */
  const pageFilter = $derived([s.mangaGrayscale && "grayscale(1)", s.mangaInvert && "invert(1)"].filter(Boolean).join(" ") || "none");
  /** The fit in effect: the strip has no screen/stretch fit (they mean width there). */
  const fit = $derived(paged || (s.mangaFit !== "screen" && s.mangaFit !== "stretch" && s.mangaFit !== "smart") ? s.mangaFit : "width");
  /** Smart fit, per page: spreads fill the height (and pan), other pages fit the screen. */
  let spread = $state(false);
  const fitClass = $derived(`fit-${fit === "smart" ? (spread ? "height" : "screen") : fit}`);
  // A new fit can make the page wider or narrower than the screen: start it over.
  $effect(() => {
    void fitClass;
    void s.mangaZoomStart;
    untrack(() => {
      if (zoom <= 1.01) pan = { x: 0, y: 0 };
      applyZoomStart();
    });
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="reader" style:background={native && loading ? { black: "#000", gray: "#6b6b6b", white: "#fff" }[s.mangaBackground] : null}>
  {#if s.mangaColorFilter && s.mangaFilterAlpha > 0}<div class="tint" style:background={s.mangaFilterColor} style:opacity={s.mangaFilterAlpha / 100} style:mix-blend-mode={s.mangaFilterBlend}></div>{/if}
  {#if s.mangaDim > 0}<div class="dim" style:opacity={s.mangaDim / 100}></div>{/if}
  {#if flash}<div class="flash" style:background={flash}></div>{/if}
  {#if zonesShown}
    <div class="zones" aria-hidden="true">
      {#each tapRects(tapLayout, s.mangaTapInvert).filter((r) => r[4] !== "menu") as [x0, y0, x1, y1, r]}
        <div class="zone {regionStep(r) > 0 ? 'next' : 'prev'}" style:left="{x0 * 100}%" style:top="{y0 * 100}%" style:width="{(x1 - x0) * 100}%" style:height="{(y1 - y0) * 100}%">{zoneLabel(r)}</div>
      {/each}
    </div>
  {/if}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="stage {fitClass} bg-{s.mangaBackground}" style:--page-filter={pageFilter} class:paged class:touch={isTouch} bind:this={scroller} use:keepPlace={"[data-p]"} onscroll={onScroll} onwheel={onWheel} onclick={onPageClick} oncontextmenu={onContextMenu}>
    {#if loading}
      {#if !native}<div class="center"><div class="spinner"></div></div>{/if}
    {:else if error}
      <div class="center err">
        <div class="face">(╥﹏╥)</div>
        <div class="msg">{error}</div>
        <div class="err-actions">
          <button class="btn tonal" onclick={() => load(chapterId)}><Icon name="refresh" size={18} />Retry</button>
          {#if chapter && isMobile}<button class="btn tonal" onclick={webView}><Icon name="public" size={18} />{WEB_PAGE_LABEL}</button>{/if}
          {#if chapter && /^https?:/.test(chapter.url)}
            <button class="btn tonal" onclick={() => chapter && openUrl(chapter.url)}><Icon name="public" size={18} />Open in browser</button>
          {/if}
        </div>
      </div>
    {:else if paged}
      {@const p = pages[current]}
      {#if p}
        <div class="page-wrap" class:live bind:this={wrapEl} style:transform={vertical ? `translate(${pan.x}px, ${pan.y + slideX}px) scale(${zoom})` : `translate(${pan.x + slideX}px, ${pan.y}px) scale(${zoom})`}>
          {#key `${current}-${failed[current] ?? 0}`}
            <img class="page" class:ready={pageReady} class:rotated={rotating && wide[current]} decoding="async" src={src(p, current)} alt="Page {current + 1}" draggable="false" crossorigin={s.mangaCropBorders ? "anonymous" : undefined} style:object-view-box={pageBox(current)} onload={(e) => onPageLoad(e.currentTarget as HTMLImageElement)} onerror={() => retry(current)} />
          {/key}
        </div>
        {#if !pageReady}<div class="page-spin"><div class="spinner"></div></div>{/if}
      {/if}
    {:else}
      <div
        class="strip"
        bind:this={stripEl}
        style:width={wz !== 1 && fit === "width" ? `${wz * 100}%` : null}
        style:max-width={wz > 1 ? "none" : `${fit === "width" ? s.mangaMaxWidth * zoom * wz : 99999}px`} style:gap={s.mangaPageGap ? "12px" : "0"}>
        {#each pages as p, i (i)}
          <div class="slot" class:sized={dims[i]} data-p={i}>
            <img
              class="page"
              src={requested[i] ? src(p, i) : undefined}
              width={dims[i]?.w}
              height={dims[i]?.h}
              alt="Page {i + 1}"
              decoding="async"
              draggable="false"
              style:aspect-ratio={dims[i] ? `${dims[i].w} / ${dims[i].h}` : null}
              style:zoom={fit === "width" ? 1 : zoom * wz}
              class:shown={shown[i]}
              onload={(e) => revealPage(e.currentTarget as HTMLImageElement, i)}
              onerror={() => ((failed[i] ?? 0) < 2 ? retry(i) : pageGaveUp(i))}
            />
          </div>
        {/each}
        <div class="end">
          <div class="body-medium">Finished: {chapter?.name}</div>
          {#if next}
            {#if missing}<div class="body-small missing"><Icon name="warning" size={16} />{missing} {missing === 1 ? "chapter" : "chapters"} missing before the next one</div>{/if}
            <button class="btn next-pill" onclick={finishAndNext}><span class="btn-label">Next: {next.name}</span><Icon name="chevron_right" size={18} /></button>
          {:else}<div class="body-small muted">No more chapters</div>{/if}
        </div>
      </div>
    {/if}
  </div>

  {#if !loading && !error && !paged && pages.length && !stripReady}
    <div class="page-spin"><div class="spinner"></div></div>
  {/if}

  {#if !loading && !error && pages.length && !chromeVisible && !pull}
    <div class="counter label-medium">{current + 1} / {pages.length}</div>
  {/if}

  {#if pull}
    <PullHint side={pull.side} dir={pull.dir} px={pull.px} target={pullTarget?.name ?? null} />
  {/if}

  {#if chromeVisible}
    <header class="chrome top">
      <button class="icon-btn" title="Back (Esc)" onclick={back}><Icon name="arrow_back" /></button>
      <div class="titles">
        <div class="title-medium ellipsis">{chapter?.name ?? ""}</div>
        <div class="body-small muted ellipsis">{title}</div>
      </div>
      {#if chapter && isMobile}<button class="icon-btn" title={WEB_PAGE_LABEL} onclick={webView}><Icon name="public" /></button>
      {:else if chapter}<button class="icon-btn" title="Open in browser" onclick={async () => chapter && openUrl(await pageAddress(chapter.id, webUrl(chapter.url, baseUrl), true))}><Icon name="public" /></button>{/if}
      <button class="icon-btn" class:hidden={isMobile} title="Fullscreen (F11)" onclick={() => settings.set("fullscreen", !s.fullscreen)}><Icon name={s.fullscreen ? "fullscreen_exit" : "fullscreen"} /></button>
      <button class="icon-btn" title="Settings (S)" onclick={() => (showSettings = !showSettings)}><Icon name="tune" /></button>
    </header>

    <nav class="chrome bottom">
      <button class="icon-btn" title="Previous chapter ([)" disabled={!prev} onclick={() => goChapter(prev)}><Icon name="skip_previous" /></button>
      {#if pages.length > 1}
        <input class="slider" class:rtl={rtl} type="range" min="0" max={pages.length - 1} value={current} oninput={(e) => seekTo(Number((e.target as HTMLInputElement).value))} aria-label="Page" />
      {/if}
      <button class="icon-btn" title="Scroll to top (Home)" onclick={() => seekTo(0)}><Icon name="vertical_align_top" /></button>
      <button class="icon-btn" title="Chapters (C)" onclick={() => (showChapterList = true)}><Icon name="format_list_bulleted" /></button>
      <button class="icon-btn" class:active={chapter?.bookmark} title="Bookmark (B)" onclick={toggleBookmark}><Icon name="bookmark" fill={chapter?.bookmark} /></button>
      <button class="icon-btn" title="Next chapter (])" disabled={!next} onclick={() => goChapter(next)}><Icon name="skip_next" /></button>
    </nav>
  {/if}

  {#if showSettings}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="sheet-scrim" onclick={() => (showSettings = false)}></div>
    <aside class="sheet">
      <div class="label-large">Reading mode</div>
      <div class="seg">
        {#each [["webtoon", "Webtoon"], ["paged-ltr", "Paged (L→R)"], ["paged-rtl", "Paged (R→L)"], ["paged-vertical", "Paged (↓)"]] as [m, label]}
          <button class:on={mode === m} onclick={() => setMode(m as MangaMode)}>{label}</button>
        {/each}
      </div>
      <div class="mode-note body-small muted">
        For this series.
        {#if mode !== s.mangaReaderMode}
          <button class="link-btn" onclick={() => settings.set("mangaReaderMode", mode)}>Use for all series</button>
        {:else}
          Also the default for others.
        {/if}
      </div>
      {#if paged}
        <div class="row-s"><span>Fit</span>
          <Select title="Fit" value={fit as typeof s.mangaFit} onchange={(v) => settings.set("mangaFit", v)}
            options={[["screen", "Fit screen"], ["smart", "Smart fit"], ["width", "Fit width"], ["height", "Fit height"], ["original", "Original size"], ["stretch", "Stretch"]]} />
        </div>
        <div class="row-s"><span>Wide pages</span>
          <Select title="Wide pages" value={s.mangaWidePages} onchange={(v) => settings.set("mangaWidePages", v)}
            options={vertical ? [["normal", "Normal"], ["rotate", "Rotate to fit"]] : [["normal", "Normal"], ["split", "Split into two pages"], ["rotate", "Rotate to fit"]]} />
        </div>
        <label class="row-s"><span>Crop borders</span><input type="checkbox" checked={s.mangaCropBorders} onchange={(e) => settings.set("mangaCropBorders", (e.target as HTMLInputElement).checked)} /></label>
        {#if !vertical && s.mangaWidePages === "normal"}
          <div class="row-s"><span>Wide pages start at</span>
            <Select title="Wide pages start at" value={s.mangaZoomStart} onchange={(v) => settings.set("mangaZoomStart", v)}
              options={[["auto", "Automatic"], ["left", "Left"], ["right", "Right"], ["center", "Centre"]]} />
          </div>
        {/if}
      {:else}
        <div class="label-large">Fit</div>
        <div class="seg">
          {#each [["width", "Width"], ["height", "Height"], ["original", "Original"]] as [f, label]}
            <button class:on={fit === f} onclick={() => settings.set("mangaFit", f as typeof s.mangaFit)}>{label}</button>
          {/each}
        </div>
      {/if}
      {#if !paged && fit === "width"}
        <div class="row-s"><span>Strip width</span>
          <span class="stepper">
            <button class="icon-btn" onclick={() => settings.set("mangaMaxWidth", Math.max(400, s.mangaMaxWidth - 100))}>−</button>
            <span>{s.mangaMaxWidth}</span>
            <button class="icon-btn" onclick={() => settings.set("mangaMaxWidth", Math.min(2400, s.mangaMaxWidth + 100))}>+</button>
          </span>
        </div>
        <label class="row-s"><span>Gap between pages</span><input type="checkbox" checked={s.mangaPageGap} onchange={(e) => settings.set("mangaPageGap", (e.target as HTMLInputElement).checked)} /></label>
      {/if}
      <div class="row-s"><span>Zoom</span><span class="stepper"><button class="icon-btn" onclick={() => (zoom = Math.max(0.3, +(zoom - 0.1).toFixed(2)))}>−</button><span>{Math.round(zoom * 100)}%</span><button class="icon-btn" onclick={() => (zoom = Math.min(3, +(zoom + 0.1).toFixed(2)))}>+</button></span></div>
      <div class="label-large">Colours</div>
      <div class="seg">
        {#each [["black", "Black"], ["gray", "Gray"], ["white", "White"]] as [b, label]}
          <button class:on={s.mangaBackground === b} onclick={() => settings.set("mangaBackground", b as typeof s.mangaBackground)}>{label}</button>
        {/each}
      </div>
      <div class="label-large">Panel background</div>
      <div class="seg">
        {#each [["light", "Light"], ["dark", "Dark"]] as [v, label]}
          <button class:on={s.mangaPanels === v} aria-pressed={s.mangaPanels === v} onclick={() => settings.set("mangaPanels", v as typeof s.mangaPanels)}>{label}</button>
        {/each}
      </div>
      <div class="row-s"><span>Dim</span>
        <input class="slider dim-slider" type="range" min="0" max="80" step="5" value={s.mangaDim} oninput={(e) => settings.set("mangaDim", Number((e.target as HTMLInputElement).value))} aria-label="Dim" />
        <span class="dim-val">{s.mangaDim}%</span>
      </div>
      <label class="row-s"><span>Grayscale</span><input type="checkbox" checked={s.mangaGrayscale} onchange={(e) => settings.set("mangaGrayscale", (e.target as HTMLInputElement).checked)} /></label>
      <label class="row-s"><span>Invert colours</span><input type="checkbox" checked={s.mangaInvert} onchange={(e) => settings.set("mangaInvert", (e.target as HTMLInputElement).checked)} /></label>
      {#if paged}
        <div class="row-s"><span>Flash on page turn</span></div>
        <div class="seg">
          {#each [["off", "Off"], ["black", "Black"], ["white", "White"], ["whiteblack", "White, black"]] as [m, label]}
            <button class:on={s.mangaFlash === m} onclick={() => settings.set("mangaFlash", m as typeof s.mangaFlash)}>{label}</button>
          {/each}
        </div>
      {/if}
      <label class="row-s"><span>Colour filter</span><input type="checkbox" checked={s.mangaColorFilter} onchange={(e) => settings.set("mangaColorFilter", (e.target as HTMLInputElement).checked)} /></label>
      {#if s.mangaColorFilter}
        <div class="row-s"><span>Colour</span>
          <span class="swatches">
            {#each ["#ff9800", "#ffeb3b", "#f44336", "#4caf50", "#2196f3", "#000000"] as c}
              <button class="swatch" class:on={s.mangaFilterColor === c} style:background={c} aria-label="Filter colour {c}" onclick={() => settings.set("mangaFilterColor", c)}></button>
            {/each}
            <input class="swatch custom" type="color" value={s.mangaFilterColor} oninput={(e) => settings.set("mangaFilterColor", (e.target as HTMLInputElement).value)} aria-label="Custom filter colour" />
          </span>
        </div>
        <div class="row-s"><span>Strength</span>
          <input class="slider dim-slider" type="range" min="5" max="100" step="5" value={s.mangaFilterAlpha} oninput={(e) => settings.set("mangaFilterAlpha", Number((e.target as HTMLInputElement).value))} aria-label="Filter strength" />
          <span class="dim-val">{s.mangaFilterAlpha}%</span>
        </div>
        <div class="row-s"><span>Blend</span>
          <Select title="Blend" value={s.mangaFilterBlend} onchange={(v) => settings.set("mangaFilterBlend", v)}
            options={[["normal", "Default"], ["multiply", "Multiply"], ["screen", "Screen"], ["overlay", "Overlay"], ["lighten", "Lighten"], ["darken", "Darken"]]} />
        </div>
      {/if}
      <div class="row-s"><span>Tap zones</span>
        <Select title="Tap zones" value={tapLayout} options={TAP_LAYOUTS} onchange={setTapLayout} />
      </div>
      {#if tapLayout !== "off"}
        <div class="row-s"><span>Invert tap zones</span>
          <Select title="Invert tap zones" value={s.mangaTapInvert as TapInvert} onchange={setTapInvert}
            options={[["none", "None"], ["horizontal", "Left ↔ right"], ["vertical", "Top ↔ bottom"], ["both", "Both"]]} />
        </div>
      {/if}
      <div class="label-large">Chapters</div>
      <label class="row-s"><span>Skip read chapters</span><input type="checkbox" checked={s.readerSkipRead} onchange={(e) => settings.set("readerSkipRead", (e.target as HTMLInputElement).checked)} /></label>
      <label class="row-s"><span>Skip filtered chapters</span><input type="checkbox" checked={s.readerSkipFiltered} onchange={(e) => settings.set("readerSkipFiltered", (e.target as HTMLInputElement).checked)} /></label>
      <label class="row-s"><span>Skip duplicate chapters</span><input type="checkbox" checked={s.readerSkipDuplicates} onchange={(e) => settings.set("readerSkipDuplicates", (e.target as HTMLInputElement).checked)} /></label>
      {#if isAndroid}
        <div class="label-large">Orientation</div>
        <div class="seg">
          {#each [["free", "Free"], ["portrait", "Portrait"], ["landscape", "Landscape"]] as [o, label]}
            <button class:on={s.mangaOrientation === o} onclick={() => settings.set("mangaOrientation", o as typeof s.mangaOrientation)}>{label}</button>
          {/each}
        </div>
        <label class="row-s"><span>Volume keys turn pages</span><input type="checkbox" checked={s.volumeKeys} onchange={(e) => settings.set("volumeKeys", (e.target as HTMLInputElement).checked)} /></label>
        {#if s.volumeKeys}
          <label class="row-s"><span>Invert volume keys</span><input type="checkbox" checked={s.volumeKeysInverted} onchange={(e) => settings.set("volumeKeysInverted", (e.target as HTMLInputElement).checked)} /></label>
        {/if}
      {/if}
      <div class="keys desktop-only">
        <div class="label-medium keys-title">Keyboard shortcuts</div>
        <dl class="body-small">
          {#if paged}
            <dt><kbd>←</kbd><kbd>→</kbd></dt><dd>Turn the page{rtl ? " (right to left)" : ""}</dd>
            <dt><kbd>↑</kbd><kbd>↓</kbd></dt><dd>Previous / next page (or the mouse wheel)</dd>
            <dt><kbd>Space</kbd><kbd>PgDn</kbd></dt><dd>Next page</dd>
            <dt><kbd>Home</kbd><kbd>End</kbd></dt><dd>First / last page</dd>
          {:else}
            <dt><kbd>↑</kbd><kbd>↓</kbd></dt><dd>Scroll (or the mouse wheel)</dd>
            <dt><kbd>Space</kbd><kbd>PgDn</kbd></dt><dd>Down a screen</dd>
            <dt><kbd>Home</kbd><kbd>End</kbd></dt><dd>Top / end of the chapter</dd>
            <dt><kbd>←</kbd><kbd>→</kbd></dt><dd>Previous / next chapter</dd>
          {/if}
          <dt><kbd>[</kbd><kbd>]</kbd></dt><dd>Previous / next chapter</dd>
          <dt><kbd>+</kbd><kbd>−</kbd></dt><dd>Zoom in / out (or Ctrl + wheel)</dd>
          <dt><kbd>0</kbd></dt><dd>Reset zoom</dd>
          <dt><kbd>C</kbd></dt><dd>Chapter list</dd>
          <dt><kbd>S</kbd></dt><dd>Reader settings</dd>
          <dt><kbd>B</kbd></dt><dd>Bookmark this chapter</dd>
          <dt><kbd>F11</kbd></dt><dd>Fullscreen</dd>
          <dt><kbd>Esc</kbd></dt><dd>Close a panel, or go back</dd>
        </dl>
      </div>
    </aside>
  {/if}

  {#if pageMenu !== null}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="menu-scrim" onclick={closePageMenu}>
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="page-menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()}>
        <div class="label-large menu-title">Page {pageMenu + 1}</div>
        <button class="menu-row" role="menuitem" onclick={() => pageAction("save")}><Icon name="download" />Save</button>
        {#if isMobile}<button class="menu-row" role="menuitem" onclick={() => pageAction("share")}><Icon name="share" />Share</button>{/if}
        <button class="menu-row" role="menuitem" onclick={() => pageAction("cover")}><Icon name="wallpaper" />Set as cover</button>
      </div>
    </div>
  {/if}

  {#if showChapterList && chapter}
    <ChapterListPanel chapters={order} currentId={chapter.id} onPick={(c) => goChapter(c)} onClose={() => (showChapterList = false)} />
  {/if}
</div>

<style>
  /* Fills the shell (the whole screen: readers get no top padding there); the bars keep clear of
     the status bar and home indicator themselves, as in the novel reader. */
  .reader { position: relative; height: 100%; overflow: hidden; background: #111; color: #eee; }
  .stage { height: 100%; overflow: auto; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; container-type: size; }
  .stage.bg-gray { background: #6b6b6b; }
  .stage.bg-white { background: #fff; }
  .stage :global(img.page) { filter: var(--page-filter, none); }
  .dim { position: absolute; inset: 0; z-index: 15; background: #000; pointer-events: none; }
  .flash { position: absolute; inset: 0; z-index: 16; pointer-events: none; }
  .menu-scrim { position: absolute; inset: 0; z-index: 60; background: rgb(0 0 0 / 0.4); display: flex; align-items: flex-end; justify-content: center; }
  .page-menu { width: min(100%, 480px); padding: 12px 0 calc(12px + var(--safe-bottom)); border-radius: var(--radius-l) var(--radius-l) 0 0; background: var(--surface-container-low); color: var(--on-surface); animation: from-bottom 200ms var(--ease); }
  .menu-title { padding: 8px 24px 12px; color: var(--on-surface-variant); }
  .menu-row { display: flex; align-items: center; gap: 16px; width: 100%; height: 56px; padding: 0 24px; border: none; background: none; color: inherit; font: inherit; font-size: 16px; text-align: left; cursor: pointer; }
  .menu-row:active, .menu-row:hover { background: color-mix(in srgb, var(--on-surface) 8%, transparent); }
  .tint { position: absolute; inset: 0; z-index: 14; pointer-events: none; }
  .swatches { display: flex; gap: 6px; align-items: center; }
  .swatch { width: 26px; height: 26px; border-radius: 50%; border: 2px solid var(--outline-variant); padding: 0; cursor: pointer; }
  .swatch.on { border-color: var(--primary); box-shadow: 0 0 0 2px var(--primary); }
  .swatch.custom { background: none; overflow: hidden; }
  .dim-slider { margin: 0 12px; }
  .dim-val { width: 40px; text-align: right; font-variant-numeric: tabular-nums; }
  .stage.paged { display: grid; place-items: center; grid-template: minmax(0, 1fr) / minmax(0, 1fr); overflow: hidden; }
  .strip { margin: 0 auto; display: flex; flex-direction: column; align-items: center; }
  .slot { width: 100%; min-height: 200px; display: flex; justify-content: center; }
  /* Its size is known (also after its picture was let go of): no placeholder height, which left gaps
     under pages shorter than that, more so zoomed out. */
  .slot.sized, .strip .slot.sized .page { min-height: 0; }
  .page { display: block; max-width: 100%; background: #1a1a1a; }
  .fit-width .strip .page { width: 100%; height: auto; }
  .strip .page { background: none; opacity: 0; }
  .strip .page.shown { opacity: 1; }
  .strip .page:not([src]) { width: 100%; min-height: 200px; color: transparent; } /* not fetched yet */
  .fit-height .strip .page { height: 100vh; height: 100cqh; width: auto; max-width: none; } /* cqh: the reader's own height (iOS 16+) */
  .fit-original .strip .page { max-width: none; }
  .page-wrap { transform-origin: center center; transition: transform 180ms var(--ease); will-change: transform; }
  .page-wrap.live { transition: none; }
  .stage.touch.paged { touch-action: none; }
  .stage.touch:not(.paged) { touch-action: pan-x pan-y; }
  .hidden { display: none; }
  .paged.fit-width .page { width: 100vw; max-height: none; height: auto; }
  .paged.fit-height .page { height: 100vh; height: 100cqh; width: auto; max-width: none; }
  .paged.fit-original .page { max-width: none; }
  /* Screen: the whole page, scaled up or down; Stretch: fills the screen, ignoring the shape. */
  .paged.fit-screen .page, .paged.fit-stretch .page { width: 100vw; height: 100vh; height: 100cqh; max-width: none; object-fit: contain; background: none; }
  .paged.fit-stretch .page { object-fit: fill; }
  .paged .page { opacity: 0; }
  .paged .page.ready { opacity: 1; }
  .page-spin { position: absolute; inset: 0; display: grid; place-items: center; pointer-events: none; }
  /* Rotate wide pages: turned a quarter clockwise and fitted inside the screen. */
  .paged .page.rotated { position: absolute; left: 50%; top: 50%; width: 100cqh; height: 100cqw; max-width: none; max-height: none; object-fit: contain; background: none; transform: translate(-50%, -50%) rotate(90deg); }
  .missing { display: flex; align-items: center; gap: 6px; color: var(--error); }
  .end { display: flex; flex-direction: column; align-items: center; gap: 14px; padding: 48px 0 64px; }
  .center { display: grid; place-items: center; align-content: center; gap: 12px; height: 100%; text-align: center; padding: 32px; }
  .err .face { font-size: 40px; }
  .err .msg { max-width: 640px; white-space: pre-line; word-break: break-word; }
  .counter { position: absolute; bottom: calc(10px + var(--safe-bottom)); left: 50%; transform: translateX(-50%); padding: 3px 10px; border-radius: 10px; background: rgb(0 0 0 / 0.55); color: #fff; pointer-events: none; z-index: 5; }
  .chrome { position: absolute; z-index: 20; color: var(--on-surface); background: color-mix(in srgb, var(--surface-container) 92%, transparent); -webkit-backdrop-filter: blur(6px); backdrop-filter: blur(6px); }
  .chrome.top { top: 0; left: 0; right: 0; display: flex; align-items: center; gap: 4px; height: calc(64px + var(--safe-top)); padding: var(--safe-top) 8px 0; box-sizing: border-box; animation: from-top 200ms var(--ease); }
  .titles { flex: 1; min-width: 0; margin-left: 4px; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .chrome.bottom { bottom: 0; left: 0; right: 0; display: flex; align-items: center; gap: 8px; height: calc(64px + var(--safe-bottom)); padding: 0 12px var(--safe-bottom); box-sizing: border-box; animation: from-bottom 200ms var(--ease); }
  .slider { flex: 1; accent-color: var(--primary); }
  .slider.rtl { direction: rtl; }
  .sheet-scrim { position: absolute; inset: 0; z-index: 40; }
  .sheet { position: absolute; top: calc(72px + var(--safe-top)); right: 12px; z-index: 41; width: 340px; display: flex; flex-direction: column; gap: 10px; padding: 16px; border-radius: var(--radius-l); background: var(--surface-container-high); color: var(--on-surface); box-shadow: 0 8px 24px rgb(0 0 0 / 0.4); max-height: calc(100% - 84px - var(--safe-top) - var(--safe-bottom)); overflow-y: auto; overscroll-behavior: contain; }
  .sheet > * { flex: none; }
  .mode-note { margin-top: -4px; }
  .link-btn { border: none; background: none; padding: 0; color: var(--primary); font: inherit; cursor: pointer; text-decoration: underline; }
  .seg { display: flex; border: 1px solid var(--outline); border-radius: 18px; overflow: hidden; }
  .seg button { flex: 1; height: 34px; border: none; background: none; color: var(--on-surface-variant); font-size: 13px; }
  .seg button + button { border-left: 1px solid var(--outline); }
  .seg button.on { background: var(--secondary-container); color: var(--on-secondary-container); }
  .zones { position: absolute; inset: 0; z-index: 35; pointer-events: none; animation: zones-in 150ms ease-out; }
  .zone { position: absolute; display: grid; place-items: center; font-size: 15px; font-weight: 600; color: #fff; text-shadow: 0 1px 3px rgb(0 0 0 / 0.6); }
  .zone.next { background: rgb(76 175 80 / 0.4); }
  .zone.prev { background: rgb(33 150 243 / 0.4); }
  @keyframes zones-in { from { opacity: 0; } }
  .row-s { display: flex; align-items: center; justify-content: space-between; min-height: 40px; }
  .stepper { display: flex; align-items: center; gap: 4px; }
  .stepper .icon-btn { color: var(--on-surface); font-size: 18px; }
  .keys { margin-top: 12px; padding: 14px 16px; border-radius: var(--radius-m); background: var(--surface-container); }
  .keys-title { margin-bottom: 10px; color: var(--on-surface); }
  .keys dl { display: grid; grid-template-columns: auto 1fr; gap: 9px 14px; align-items: center; margin: 0; }
  .keys dt { display: flex; gap: 4px; }
  .keys dd { margin: 0; color: var(--on-surface-variant); }
  @media (max-width: 600px) {
    .sheet { left: 12px; right: 12px; width: auto; max-height: calc(100% - 96px - var(--safe-top) - var(--safe-bottom)); }
    /* The slider gets a row of its own above the buttons, as in Android's own reader. */
    .chrome.bottom { flex-wrap: wrap; justify-content: space-between; gap: 0; height: auto; padding: 8px 8px calc(4px + var(--safe-bottom)); }
    .chrome.bottom .slider { order: -1; flex: 1 0 calc(100% - 16px); margin: 4px 8px; }
  }
  @media (pointer: coarse) { .seg button { height: 40px; } }
  /* iPhone on its side: this page reaches both edges of the screen (+layout.svelte). */
  :global(html.ios) .chrome { padding-left: calc(8px + var(--safe-left)); padding-right: calc(8px + var(--safe-right)); }
  :global(html.ios) .sheet { right: calc(12px + var(--safe-right)); }
  @keyframes from-top { from { transform: translateY(-100%); opacity: 0; } }
  @keyframes from-bottom { from { transform: translateY(100%); opacity: 0; } }
  .err-actions { display: flex; flex-wrap: wrap; gap: 8px; justify-content: center; }
</style>
