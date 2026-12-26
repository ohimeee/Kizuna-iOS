<script lang="ts">
  import PullHint from "$lib/reader/PullHint.svelte";
  import { keepPlace } from "$lib/reader/keepPlace";
  import { allowPageZoom, pageZoomed, resetPageZoom } from "$lib/reader/pageZoom";
  import { pullCommits, pullDistance } from "$lib/reader/chapterPull";
  import { isMobile } from "$lib/platform";
  import * as haptics from "$lib/haptics";
  // The novel reader. Behaviour follows the Android reader's regression log
  // (Kizuna/docs/novel-reader-ui-notes.md); desktop-specific choices are noted inline.
  import { saveProgress } from "$lib/progress";
  import { page } from "$app/state";
  import { afterNavigate, goto } from "$app/navigation";
  import { api, errorText, type Chapter } from "$lib/api";
  import { aheadToDownload, missingBetween, neighbour } from "$lib/reader/chapterNav";
  import { downloads } from "$lib/downloads.svelte";
  import { hiddenByPrefs, prefsFor } from "$lib/chapterPrefs";
  import Icon from "$lib/components/Icon.svelte";
  import ChapterListPanel from "$lib/reader/ChapterListPanel.svelte";
  import ReaderSettingsPanel from "$lib/reader/ReaderSettingsPanel.svelte";
  import { deleteWhenLeft, keepScreenOn, volumeKeys } from "$lib/reader/device";
  import { customFontCss, customFontFile, fontReady } from "$lib/reader/customFonts.svelte";
  import { progressPercent, splitNovelParagraphs, withChapterTitle } from "$lib/reader/paragraphs";
  import { chapterText, prefetchChapterText } from "$lib/reader/chapterText";
  import { paragraphHtml, paragraphText, type TextHighlight } from "$lib/reader/richtext";
  import { findMatches, isSearchable, MAX_SEARCH_MATCHES, MIN_SEARCH_LENGTH, SEARCH_DEBOUNCE_MS } from "$lib/reader/search";
  import { readerColours, settings } from "$lib/settings.svelte";
  import { formatTime } from "$lib/format";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { openWebView, WEB_PAGE_LABEL } from "$lib/webPage";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, tick, untrack } from "svelte";

  const CHAPTER_TITLE_SCALE = 1.7;
  const CHAPTER_TITLE_LINE_SPACING = 1.25;
  const CHAPTER_TITLE_MAX_LENGTH = 120;
  const CHAPTER_TOP_PADDING = 64;
  /** Android scrolls `speed` px per 32 ms. */
  const AUTO_SCROLL_SPEED_SCALE = 1000 / 32;
  const MAX_AUTO_SCROLL_FRAME_SECONDS = 0.1;
  /** Wheel distance past the top that switches to the previous chapter (desktop's pull-down). */
  const PULL_PREVIOUS_THRESHOLD = 360;

  const chapterId = $derived(Number(page.params.chapterId));
  const s = $derived(settings.values);

  let chapter = $state<Chapter | null>(null);
  let chapters = $state<Chapter[]>([]);
  let novelTitle = $state("");
  let paragraphs = $state<string[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);

  // Chrome starts hidden: opening a chapter drops straight into reading.
  let showControls = $state(false);
  let showChapterList = $state(false);
  let showSettings = $state(false);
  // In-chapter search (the old Android reader's find bar): replaces the top bar while open.
  let searchOpen = $state(false);
  let searchQuery = $state("");
  let searchTerm = $state(""); // debounced, and only once it's searchable
  let currentMatch = $state(0);
  let searchInput: HTMLInputElement | undefined = $state();

  let scroller: HTMLElement | undefined = $state();
  let firstVisible = $state(0);
  let atEnd = $state(false);
  let autoScrollPaused = $state(false);
  // No space bar on a phone: there a tap brings the bars up and pauses, and the next one resumes.
  const autoScrollHeld = $derived(autoScrollPaused || (isMobile && showControls));
  let pull = $state(0);

  const index = $derived(chapters.findIndex((c) => c.id === chapterId));
  let downloadedIds = $state<Set<number>>(new Set());
  /** Download ahead while reading (library titles only): queue the next few unread chapters. */
  let favorite = false;
  function downloadAhead(id: number) {
    const n = settings.values.downloadAhead;
    if (!favorite || !n) return;
    const ids = aheadToDownload(chapters, id, n, (x) => downloadedIds.has(x) || !!downloads.status[x]);
    if (ids.length) api.downloadsEnqueue(ids).then(() => downloads.refresh()).catch(() => {});
  }

  const skipRules = $derived({ skipRead: s.readerSkipRead, skipFiltered: s.readerSkipFiltered, skipDuplicates: s.readerSkipDuplicates });
  const isHidden = $derived.by(() => {
    const p = prefsFor(s.chapterPrefsBySeries, s.chapterPrefsDefault, chapter?.novelId ?? 0);
    return (c: Chapter) => hiddenByPrefs(c, p, downloadedIds);
  });
  const prev = $derived(index >= 0 ? neighbour(chapters, chapterId, -1, skipRules, isHidden) : null);
  const next = $derived(index >= 0 ? neighbour(chapters, chapterId, 1, skipRules, isHidden) : null);
  const missing = $derived(chapter && next ? missingBetween(chapter, next) : 0);
  const percent = $derived(progressPercent(firstVisible, paragraphs.length, atEnd));

  // ---- theme ------------------------------------------------------------------------------
  const pageColors = $derived(readerColours(s));
  const customFont = $derived(customFontFile(s.fontFamily));
  const fontCss = $derived(
    customFont ? customFontCss(customFont) : ({
      original: "var(--font-ui)",
      serif: "Georgia, 'Times New Roman', serif",
      sans: "Arial, 'Segoe UI', sans-serif",
      mono: "Consolas, 'Cascadia Mono', monospace",
      lora: "Lora, Georgia, serif",
      nunito: "Nunito, 'Segoe UI', sans-serif",
      literata: "Literata, Georgia, serif",
      bitter: "Bitter, Georgia, serif",
      atkinson: "'Atkinson Hyperlegible', 'Segoe UI', sans-serif",
      dyslexic: "OpenDyslexic, 'Segoe UI', sans-serif",
    } as Record<string, string>)[s.fontFamily],
  );
  const paragraphSpacing = $derived(s.removeExtraSpacing ? 4 : 16);

  // ---- loading ----------------------------------------------------------------------------
  let loadGen = 0;
  $effect(() => {
    const id = chapterId;
    untrack(() => load(id));
  });

  async function load(id: number) {
    const gen = ++loadGen;
    loading = true;
    error = null;
    showChapterList = false;
    closeSearch();
    // The site request starts now, side by side with the lookups below, instead of
    // after them (the novel lookup reads the whole chapter list). A chapter fetched ahead is
    // already here.
    const early = chapterText(id);
    early.catch(() => {}); // handled where it's awaited; this only silences an early rejection
    try {
      const ch = await api.chapterGet(id);
      if (gen !== loadGen) return;
      chapter = ch;
      if (!chapters.length || chapters[0].novelId !== ch.novelId) {
        const view = await api.novelGet(ch.novelId);
        if (gen !== loadGen) return;
        chapters = view.chapters;
        downloadedIds = new Set(view.downloaded ?? []);
        novelTitle = view.novel.title;
        favorite = view.novel.favorite;
      }
      const font = fontReady(s.fontFamily); // before the text shows, or it would shift under the saved position
      const text = await early;
      await font;
      if (gen !== loadGen) return;
      paragraphs = withChapterTitle(ch.name, splitNovelParagraphs(text));
      loading = false;
      downloadAhead(ch.id);
      await tick();
      restorePosition(ch);
    } catch (e) {
      if (gen === loadGen) {
        error = errorText(e);
        loading = false;
      }
    }
  }

  function restorePosition(ch: Chapter) {
    if (!scroller) return;
    // A finished chapter reopens at the top, like Android.
    const target = ch.read ? 0 : ch.lastParagraph;
    if (target > 0) scroller.querySelector<HTMLElement>(`[data-i="${target}"]`)?.scrollIntoView({ block: "start" });
    else scroller.scrollTop = 0;
    measure();
  }

  // ---- progress ---------------------------------------------------------------------------
  function measure() {
    if (!scroller) return;
    const top = scroller.scrollTop;
    atEnd = top + scroller.clientHeight >= scroller.scrollHeight - 4;
    const nodes = scroller.querySelectorAll<HTMLElement>("[data-i]");
    // Binary search for the first paragraph whose bottom is below the viewport top.
    let lo = 0, hi = nodes.length - 1, found = nodes.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      const el = nodes[mid];
      if (el.offsetTop + el.offsetHeight > top + 1) { found = mid; hi = mid - 1; } else lo = mid + 1;
    }
    firstVisible = Math.max(0, found);
    prefetchNextAtHalf();
    scheduleSave();
  }

  // Halfway through a chapter, fetch the next one's text so moving on is instant. Not
  // earlier: a chapter that's only peeked at (hopping through chapters) shouldn't cost the site a
  // second request. A short chapter that fits the screen counts as read to the end.
  let prefetchedFrom = -1;
  function prefetchNextAtHalf() {
    if (!chapter || loading || error || !next || prefetchedFrom === chapter.id) return;
    if (progressPercent(firstVisible, paragraphs.length, atEnd) < 50) return;
    prefetchedFrom = chapter.id;
    prefetchChapterText(next.id);
  }

  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  function scheduleSave() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveNow, 400);
  }

  function saveNow() {
    clearTimeout(saveTimer);
    if (!chapter || loading || error) return;
    const markRead = atEnd || chapter.read; // reaching the end marks read; never unmarks
    const p = percent;
    if (chapter.lastParagraph === firstVisible && chapter.read === markRead && chapter.progress === p) return;
    chapter.lastParagraph = firstVisible;
    chapter.read = markRead;
    chapter.progress = p;
    const inList = chapters.find((c) => c.id === chapter!.id);
    if (inList) Object.assign(inList, { lastParagraph: firstVisible, read: markRead, progress: p });
    saveProgress(chapter.id, firstVisible, p, markRead).catch((e) => console.error(e));
  }

  let ticking = false;
  function onScroll() {
    if (ticking) return;
    ticking = true;
    requestAnimationFrame(() => {
      ticking = false;
      measure();
    });
  }

  // ---- navigation -------------------------------------------------------------------------
  function goChapter(c: Chapter | null) {
    if (!c) return;
    saveNow();
    goto(`/reader/${c.id}`, { replaceState: true });
  }

  /** End-of-chapter pill: the only control that explicitly finishes the chapter. */
  async function finishAndNext() {
    // A chapter that didn't load wasn't read.
    if (chapter && !chapter.read && !error && paragraphs.length) {
      chapter.read = true;
      await saveProgress(chapter.id, paragraphs.length - 1, 100, true);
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

  // Desktop stand-in for the pull-down-past-the-top gesture: keep scrolling up at the top.
  let pullReset: ReturnType<typeof setTimeout> | undefined;
  function onWheel(e: WheelEvent) {
    // While a chapter loads the page is empty and always at the top: no pull to the previous one.
    if (!scroller || !prev || loading || e.deltaY >= 0 || scroller.scrollTop > 0) {
      if (pull) pull = 0;
      return;
    }
    pull = Math.min(PULL_PREVIOUS_THRESHOLD, pull - e.deltaY);
    clearTimeout(pullReset);
    if (pull >= PULL_PREVIOUS_THRESHOLD) {
      pull = 0;
      goChapter(prev);
      return;
    }
    pullReset = setTimeout(() => (pull = 0), 700);
  }

  // Touch: pull past the top for the previous chapter or past the bottom for the next, with the
  // same feel as the manga reader (chapterPull.ts): the page follows the finger with two-phase
  // resistance, a hint names the chapter, and reaching the limit switches straight away. The pull
  // starts where the drag reaches the edge, so only a finger on the screen counts, never a fling.
  let touchPull = $state<{ dir: 1 | -1; px: number } | null>(null);
  let tp: { lastY: number; base: number | null; dir: 1 | -1 } | null = null;
  const atTop = (el: HTMLElement) => el.scrollTop <= 0;
  const atBottom = (el: HTMLElement) => el.scrollTop + el.clientHeight >= el.scrollHeight - 1;
  function followPull(px: number, animate: boolean) {
    if (!scroller) return;
    scroller.style.transition = animate ? "transform 180ms ease-out" : "none";
    scroller.style.transform = px ? `translateY(${px}px)` : "";
  }
  function onPullStart(e: TouchEvent) {
    tp = e.touches.length === 1 ? { lastY: e.touches[0].clientY, base: null, dir: 1 } : null;
  }
  function onPullMove(e: TouchEvent) {
    // While a chapter loads the page is empty, so it's at the top and the bottom at once and any
    // drag would count as a full pull (and the next-chapter pull marks the unread one as read).
    // No pull, no hint and no overscroll stretch until the chapter is on screen.
    if (isMobile && loading) {
      if (e.cancelable) e.preventDefault();
      onPullEnd();
      return;
    }
    if (!tp || !scroller || e.touches.length !== 1 || searchOpen) return;
    const y = e.touches[0].clientY;
    const step = y - tp.lastY;
    tp.lastY = y;
    if (tp.base === null) {
      // Moving on past an edge: the pull starts here.
      if (step > 0 && atTop(scroller)) tp = { lastY: y, base: y - step, dir: -1 };
      else if (step < 0 && atBottom(scroller)) tp = { lastY: y, base: y - step, dir: 1 };
      else return;
    }
    const travel = tp.dir < 0 ? y - tp.base! : tp.base! - y;
    if (travel <= 0) {
      // Dragged back inside: an ordinary scroll again.
      tp.base = null;
      touchPull = null;
      followPull(0, false);
      return;
    }
    if (e.cancelable) e.preventDefault();
    const target = tp.dir > 0 ? next : prev;
    const px = pullDistance(travel, !!target);
    touchPull = { dir: tp.dir, px };
    followPull(tp.dir < 0 ? px : -px, false);
    if (pullCommits(px, !!target)) {
      const dir = tp.dir;
      tp = null;
      touchPull = null;
      followPull(0, false);
      haptics.impact("medium");
      if (dir > 0) finishAndNext();
      else goChapter(prev);
    }
  }
  function onPullEnd() {
    tp = null;
    if (touchPull) {
      touchPull = null;
      followPull(0, true);
    }
  }
  // Not passive: a pull that starts at the edge must stop the native scroll and overscroll glow.
  $effect(() => {
    const el = scroller;
    if (!el) return;
    el.addEventListener("touchstart", onPullStart, { passive: true });
    el.addEventListener("touchmove", onPullMove, { passive: false });
    el.addEventListener("touchend", onPullEnd);
    el.addEventListener("touchcancel", onPullEnd);
    return () => {
      el.removeEventListener("touchstart", onPullStart);
      el.removeEventListener("touchmove", onPullMove);
      el.removeEventListener("touchend", onPullEnd);
      el.removeEventListener("touchcancel", onPullEnd);
    };
  });

  // ---- seekbar ----------------------------------------------------------------------------
  function seekTo(v: number) {
    showControls = true; // seeking never hides the chrome
    if (!scroller) return;
    v = Math.max(0, Math.min(100, v));
    scroller.scrollTop = ((scroller.scrollHeight - scroller.clientHeight) * v) / 100;
  }

  // Own vertical slider (top = start): `writing-mode: vertical-lr` on a range input needs
  // Safari 17.4+, and on older iOS the input stays horizontal inside the tall bar.
  let track = $state<HTMLDivElement | null>(null);
  function seekPointer(e: PointerEvent) {
    if (!track) return;
    const r = track.getBoundingClientRect();
    seekTo(((e.clientY - r.top) / r.height) * 100);
  }
  function seekDown(e: PointerEvent) {
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    seekPointer(e);
  }
  function seekMove(e: PointerEvent) {
    if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) seekPointer(e);
  }
  function seekKey(e: KeyboardEvent) {
    const step = { ArrowDown: 5, ArrowRight: 5, ArrowUp: -5, ArrowLeft: -5, PageDown: 10, PageUp: -10 }[e.key];
    if (step !== undefined) { e.preventDefault(); seekTo(percent + step); }
    else if (e.key === "Home") { e.preventDefault(); seekTo(0); }
    else if (e.key === "End") { e.preventDefault(); seekTo(100); }
  }

  // ---- auto-scroll (per frame, clamped delta; paused by user input) ----------------------
  $effect(() => {
    if (!s.autoScroll || loading || autoScrollHeld || showChapterList || showSettings) return;
    let last = performance.now();
    let carry = 0;
    let raf = requestAnimationFrame(function frame(now) {
      const dt = Math.min(MAX_AUTO_SCROLL_FRAME_SECONDS, (now - last) / 1000);
      last = now;
      if (scroller) {
        carry += s.autoScrollSpeed * AUTO_SCROLL_SPEED_SCALE * dt;
        const px = Math.floor(carry);
        if (px >= 1) { scroller.scrollTop += px; carry -= px; }
      }
      raf = requestAnimationFrame(frame);
    });
    return () => cancelAnimationFrame(raf);
  });

  // ---- battery & clock --------------------------------------------------------------------
  let now = $state(Date.now());
  let battery = $state<number | null>(null);
  onMount(() => {
    const t = setInterval(() => (now = Date.now()), 15_000);
    type Battery = { level: number; addEventListener: (e: string, f: () => void) => void };
    const nav = navigator as Navigator & { getBattery?: () => Promise<Battery> };
    nav.getBattery?.().then((b) => {
      const upd = () => (battery = Math.round(b.level * 100));
      upd();
      b.addEventListener("levelchange", upd);
    }).catch(() => {});
    return () => {
      clearInterval(t);
      saveNow();
    };
  });

  // ---- keep screen on, volume keys ----------------------------------------------------------
  onMount(keepScreenOn);
  // Pinch zoom is off in the rest of the app; on here while the reader is open.
  onMount(allowPageZoom);
  // Runs its cleanup for the chapter being left: on a chapter change and when the reader closes.
  $effect(() => deleteWhenLeft(chapterId, s.deleteAfterRead));
  // Android: a volume key scrolls a screen, like Page Down / Page Up.
  $effect(() => {
    if (!s.volumeKeys) return;
    return volumeKeys((d) => scroller?.scrollBy({ top: d * scroller.clientHeight * 0.9, behavior: "smooth" }), s.volumeKeysInverted);
  });

  // ---- phone status bar -------------------------------------------------------------------
  // Like Android: the status bar hides with the reader's own bars and comes back with them.
  $effect(() => {
    if (!isMobile) return;
    const hidden = !showControls;
    untrack(() => api.statusBarSetHidden(hidden).catch(() => {}));
  });
  onMount(() => () => {
    if (isMobile) api.statusBarSetHidden(false).catch(() => {});
  });

  // ---- fullscreen -------------------------------------------------------------------------
  $effect(() => {
    const full = s.fullscreen;
    getCurrentWindow().setFullscreen(full).catch(() => {});
  });
  onMount(() => () => { if (settings.values.fullscreen) getCurrentWindow().setFullscreen(false).catch(() => {}); });

  // ---- search in chapter ------------------------------------------------------------------
  $effect(() => {
    const q = searchQuery.trim();
    const t = setTimeout(() => {
      searchTerm = isSearchable(q) ? q : "";
      currentMatch = 0;
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(t);
  });
  // Rendered text, only worked out once search is used (most sessions never open it).
  const plainParagraphs = $derived(searchOpen ? paragraphs.map(paragraphText) : []);
  const matches = $derived(searchTerm ? findMatches(plainParagraphs, searchTerm) : []);
  const activeMatch = $derived(matches[currentMatch] ?? null);
  const highlightsByParagraph = $derived.by(() => {
    const map = new Map<number, TextHighlight[]>();
    for (const m of matches) {
      let list = map.get(m.paragraph);
      if (!list) map.set(m.paragraph, (list = []));
      list.push({ start: m.offset, end: m.offset + m.length, active: m === activeMatch });
    }
    return map;
  });
  const showMinLengthHint = $derived(searchQuery.trim().length > 0 && !isSearchable(searchQuery.trim()));

  // Bring the current hit into view, a little below the search bar so it isn't hidden under it.
  $effect(() => {
    if (!activeMatch) return;
    void activeMatch;
    untrack(() => tick().then(() => {
      const el = scroller?.querySelector<HTMLElement>("mark.hit.active");
      if (!el || !scroller) return;
      const box = scroller.getBoundingClientRect();
      const r = el.getBoundingClientRect();
      const topLimit = box.top + 120;
      const bottomLimit = box.bottom - 120;
      if (r.top < topLimit || r.bottom > bottomLimit) scroller.scrollTop += r.top - box.top - box.height / 3;
    }));
  });

  async function openSearch() {
    searchOpen = true;
    showControls = false;
    await tick();
    searchInput?.focus();
    searchInput?.select();
  }
  function closeSearch() {
    searchOpen = false;
    searchQuery = "";
    searchTerm = "";
    currentMatch = 0;
  }
  function stepMatch(d: number) {
    if (!matches.length) return;
    currentMatch = (currentMatch + d + matches.length) % matches.length;
  }
  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      // Enter steps through hits on desktop; the phone keyboard's search key just hides it.
      if (isMobile) searchInput?.blur();
      else stepMatch(e.shiftKey ? -1 : 1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeSearch();
    } else if (e.key === "F3") {
      e.preventDefault();
      stepMatch(e.shiftKey ? -1 : 1);
    }
  }

  // ---- keyboard ---------------------------------------------------------------------------
  function onKey(e: KeyboardEvent) {
    const t = e.target as HTMLInputElement;
    if ((e.ctrlKey || e.metaKey) && (e.key === "f" || e.key === "F")) {
      e.preventDefault();
      openSearch();
      return;
    }
    if (t.tagName === "INPUT" && t.type !== "range") return;
    if (t.tagName === "INPUT" && e.key.startsWith("Arrow")) return; // a focused slider owns its arrow keys
    if (!scroller) return;
    const pageStep = scroller.clientHeight * 0.9;
    switch (e.key) {
      case "ArrowLeft": goChapter(prev); break;
      case "ArrowRight": goChapter(next); break;
      // handled here, not left to the browser: native arrow scrolling only works while the text
      // area has focus, which it usually doesn't right after a chapter opens
      case "ArrowDown": scroller.scrollBy({ top: 80, behavior: "smooth" }); break;
      case "ArrowUp": scroller.scrollBy({ top: -80, behavior: "smooth" }); break;
      case "PageDown": scroller.scrollBy({ top: pageStep, behavior: "smooth" }); break;
      case "PageUp": scroller.scrollBy({ top: -pageStep, behavior: "smooth" }); break;
      case " ":
        if (s.autoScroll) autoScrollPaused = !autoScrollPaused;
        else scroller.scrollBy({ top: e.shiftKey ? -pageStep : pageStep, behavior: "smooth" });
        break;
      case "Home": scroller.scrollTo({ top: 0 }); break;
      case "End": scroller.scrollTo({ top: scroller.scrollHeight }); break;
      case "c": case "C": showChapterList = !showChapterList; break;
      case "s": case "S": showSettings = !showSettings; break;
      case "b": case "B": toggleBookmark(); break;
      case "/": openSearch(); break;
      case "F3": if (searchOpen) stepMatch(e.shiftKey ? -1 : 1); else openSearch(); break;
      case "F11": settings.set("fullscreen", !s.fullscreen); break;
      case "Escape":
        if (searchOpen) closeSearch();
        else if (showChapterList) showChapterList = false;
        else if (showSettings) showSettings = false;
        else if (s.fullscreen) settings.set("fullscreen", false);
        else back();
        break;
      default: return;
    }
    e.preventDefault();
  }

  // While the page is pinch-zoomed, a double tap goes back to normal size; a single tap then waits
  // DOUBLE_TAP_MS to see whether a second one follows before it toggles the chrome.
  const DOUBLE_TAP_MS = 300;
  let tapTimer: ReturnType<typeof setTimeout> | undefined;
  let lastTap = { t: 0, x: 0, y: 0 };

  function onPageClick(e: MouseEvent) {
    // Selecting text shouldn't toggle the chrome.
    if (window.getSelection()?.toString()) return;
    if ((e.target as HTMLElement).closest("button, a")) return;
    if (!pageZoomed()) {
      showControls = !showControls;
      return;
    }
    const near = Math.hypot(e.screenX - lastTap.x, e.screenY - lastTap.y) < 40;
    if (tapTimer && near && e.timeStamp - lastTap.t < DOUBLE_TAP_MS) {
      clearTimeout(tapTimer);
      tapTimer = undefined;
      resetPageZoom();
      return;
    }
    lastTap = { t: e.timeStamp, x: e.screenX, y: e.screenY };
    clearTimeout(tapTimer);
    tapTimer = setTimeout(() => {
      tapTimer = undefined;
      showControls = !showControls;
    }, DOUBLE_TAP_MS);
  }

  const titleIsHeading = $derived(paragraphs.length > 0 && paragraphText(paragraphs[0]).length <= CHAPTER_TITLE_MAX_LENGTH);
  const rendered = $derived(paragraphs.map((p, i) => paragraphHtml(p, s.bionicReading, highlightsByParagraph.get(i))));
  const chromeVisible = $derived(showControls && !showChapterList && !searchOpen);
</script>

<svelte:window onkeydown={onKey} />

<div
  class="reader"
  style:--page-bg={pageColors.bg}
  style:--page-fg={pageColors.fg}
  style:--reader-font={fontCss}
>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="page" bind:this={scroller} use:keepPlace={"[data-i]"} onscroll={onScroll} onwheel={onWheel} onclick={onPageClick}>
    {#if pull > 0}
      <!-- desktop: the mouse wheel's stand-in for the pull -->
      <div class="pull-hint" style:opacity={Math.min(1, pull / 120)}>
        {pull > PULL_PREVIOUS_THRESHOLD * 0.6 ? "Keep scrolling for previous chapter" : "Scroll up for previous chapter"}
      </div>
    {/if}

    {#if loading}
      <div class="center"><div class="spinner"></div></div>
    {:else if error}
      <div class="center err">
        <div class="face">(╥﹏╥)</div>
        <div>{error}</div>
        <button class="btn tonal" onclick={() => load(chapterId)}><Icon name="refresh" size={18} />Retry</button>
      </div>
    {:else}
      <article
        style:max-width="{s.columnWidth + s.contentPadding * 2}px"
        style:padding="calc({CHAPTER_TOP_PADDING}px + var(--safe-top)) {s.contentPadding}px calc({s.showBatteryAndTime ? 48 : 24}px + var(--safe-bottom))"
        style:font-size="{s.fontSize}px"
        style:line-height={s.lineSpacing}
        style:text-align={s.textAlign}
      >
        {#each rendered as html, i}
          {#if i === 0}
            <p
              data-i="0"
              class="title"
              class:heading={titleIsHeading}
              style:margin-bottom="{paragraphSpacing + s.fontSize * s.lineSpacing}px"
            >{@html html}</p>
          {:else}
            <p data-i={i} style:margin-bottom="{paragraphSpacing}px">{@html html}</p>
          {/if}
        {/each}

        <div class="end">
          <div class="body-medium finished">Finished: {chapter?.name}</div>
          {#if next}
            {#if missing}<div class="body-small missing"><Icon name="warning" size={16} />{missing} {missing === 1 ? "chapter" : "chapters"} missing before the next one</div>{/if}
            <button class="btn next-pill" onclick={finishAndNext}><span class="btn-label">Next: {next.name}</span><Icon name="chevron_right" size={18} /></button>
          {:else}
            <div class="body-small finished">No more chapters</div>
          {/if}
        </div>
      </article>
    {/if}
  </div>
  {#if touchPull}
    <PullHint side={touchPull.dir > 0 ? "bottom" : "top"} dir={touchPull.dir} px={touchPull.px} target={(touchPull.dir > 0 ? next : prev)?.name ?? null} bottomOffset={s.showBatteryAndTime ? 32 : 0} />
  {/if}

  <!-- Battery — progress — time strip: always on (gated only by its preference), solid page color, reader font. -->
  {#if s.showBatteryAndTime && !loading && !error}
    <div class="strip">
      <span>{battery !== null ? `${battery}%` : ""}</span>
      <span>{percent}%</span>
      <span>{formatTime(now)}</span>
    </div>
  {/if}

  <!-- Tap-hideable chrome, an overlay over full-bleed content. -->
  {#if chromeVisible}
    <header class="chrome top">
      <button class="icon-btn" title="Back (Esc)" onclick={back}><Icon name="arrow_back" /></button>
      <div class="titles">
        <div class="title-medium ellipsis">{chapter?.name ?? ""}</div>
        <div class="body-small muted ellipsis">{novelTitle}</div>
      </div>
      {#if chapter}
        {#if isMobile}<button class="icon-btn" title={WEB_PAGE_LABEL} onclick={() => openWebView(chapter!.url)}><Icon name="public" /></button>
        {:else}<button class="icon-btn" title="Open in browser" onclick={() => chapter && openUrl(chapter.url)}><Icon name="public" /></button>{/if}
      {/if}
{#if !isMobile}
            <button class="icon-btn" title="Fullscreen (F11)" onclick={() => settings.set("fullscreen", !s.fullscreen)}><Icon name={s.fullscreen ? "fullscreen_exit" : "fullscreen"} /></button>
      {/if}
      <button class="icon-btn" title={isMobile ? "Search in chapter" : "Search in chapter (Ctrl+F)"} onclick={openSearch}><Icon name="search" /></button>
      <button class="icon-btn" title="Settings (S)" onclick={() => (showSettings = true)}><Icon name="tune" /></button>
    </header>

    <!-- Drawn over the strip, not stacked above it. Prev/next dim instead of hiding. -->
    <nav class="chrome bottom">
      <button class="icon-btn" title="Previous chapter (←)" disabled={!prev} onclick={() => goChapter(prev)}><Icon name="chevron_left" /></button>
      <button class="icon-btn" title="Scroll to top (Home)" onclick={() => scroller?.scrollTo({ top: 0, behavior: "smooth" })}><Icon name="vertical_align_top" /></button>
      <button class="icon-btn" title="Chapters (C)" onclick={() => (showChapterList = true)}><Icon name="format_list_bulleted" /></button>
      <button class="icon-btn" class:active={chapter?.bookmark} title="Bookmark (B)" onclick={toggleBookmark}><Icon name="bookmark" fill={chapter?.bookmark} /></button>
      <button class="icon-btn" title="Next chapter (→)" disabled={!next} onclick={() => goChapter(next)}><Icon name="chevron_right" /></button>
    </nav>

    {#if s.showVerticalSeekbar && !loading && !error}
      <div class="chrome seek">
        <span class="label-medium">{percent}</span>
        <div
          class="vslider"
          bind:this={track}
          role="slider"
          tabindex="0"
          aria-label="Reading progress"
          aria-orientation="vertical"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
          onpointerdown={seekDown}
          onpointermove={seekMove}
          onkeydown={seekKey}
        >
          <div class="rail"><div class="fill" style:height="{percent}%"></div></div>
          <div class="thumb" style:top="{percent}%"></div>
        </div>
      </div>
    {/if}
  {/if}

  {#if searchOpen}
    <div class="chrome top search">
      <div class="search-row">
        <button class="icon-btn" title="Close search (Esc)" onclick={closeSearch}><Icon name="arrow_back" /></button>
        <input
          bind:this={searchInput}
          bind:value={searchQuery}
          class="search-input"
          type="search"
          enterkeyhint="search"
          placeholder="Search in chapter"
          aria-label="Search in chapter"
          onkeydown={onSearchKey}
        />
        {#if searchQuery.trim() && !showMinLengthHint}
          <span class="label-medium muted count">{matches.length ? currentMatch + 1 : 0}/{matches.length}{matches.length >= MAX_SEARCH_MATCHES ? "+" : ""}</span>
        {/if}
        <button class="icon-btn" title="Previous match (Shift+Enter)" disabled={!matches.length} onclick={() => stepMatch(-1)}><Icon name="keyboard_arrow_up" /></button>
        <button class="icon-btn" title="Next match (Enter)" disabled={!matches.length} onclick={() => stepMatch(1)}><Icon name="keyboard_arrow_down" /></button>
        {#if searchQuery}
          <button class="icon-btn" title="Clear" onclick={() => { searchQuery = ""; searchInput?.focus(); }}><Icon name="close" /></button>
        {/if}
      </div>
      {#if showMinLengthHint}
        <div class="label-small muted hint">Type at least {MIN_SEARCH_LENGTH} characters</div>
      {/if}
    </div>
  {/if}

  {#if s.autoScroll && autoScrollHeld && !(isMobile && (loading || error || searchOpen || showChapterList || showSettings))}
    <div class="paused label-medium" class:below-bar={isMobile}>Auto-scroll paused · {isMobile ? "Tap the page to resume" : "Space to resume"}</div>
  {/if}

  {#if showChapterList && chapter}
    <ChapterListPanel {chapters} currentId={chapter.id} onPick={(c) => goChapter(c)} onClose={() => (showChapterList = false)} />
  {/if}
  {#if showSettings}
    <ReaderSettingsPanel onClose={() => (showSettings = false)} />
  {/if}
</div>

<style>
  /* Fills the shell (the whole screen: readers get no top padding there). The text and bars
     keep clear of the status bar and home indicator themselves. */
  .reader {
    position: relative;
    height: 100%;
    overflow: hidden;
    background: var(--page-bg);
    color: var(--page-fg);
  }
  .page {
    height: 100%;
    overflow-y: auto;
    font-family: var(--reader-font);
  }
  article {
    margin: 0 auto;
    word-wrap: break-word;
  }
  article p {
    margin: 0;
    white-space: pre-line; /* plain-text chapters keep single newlines */
    user-select: text;
  }
  .title {
    font-weight: 700;
  }
  .title.heading {
    font-size: 1.7em; /* CHAPTER_TITLE_SCALE: a multiple of the reader's own size */
    line-height: 1.25;
  }
  article :global(mark.hit) {
    background: color-mix(in srgb, #ffd54f 45%, transparent);
    color: inherit;
    border-radius: 2px;
  }
  article :global(mark.hit.active) {
    background: #ffb300;
    color: #000;
  }
  .chrome.top.search {
    display: block;
    height: auto;
    min-height: calc(64px + var(--safe-top));
    padding-bottom: 4px;
  }
  .search-row {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 56px;
    margin-top: 4px;
  }
  .search-input {
    flex: 1;
    min-width: 0;
    height: 40px;
    border: none;
    outline: none;
    background: transparent;
    color: var(--on-surface);
    font: inherit;
    font-size: 16px; /* 16px+ keeps iOS from zooming in on focus */
  }
  .search-input::-webkit-search-cancel-button { display: none; }
  .count { padding: 0 6px; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .hint { padding: 0 16px 6px 56px; }
  article :global(b.bionic) {
    font-weight: 700;
  }
  .missing { display: flex; align-items: center; gap: 6px; color: var(--error); }
  .end {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 16px;
    padding: 48px 0 32px;
    text-align: center;
    font-family: var(--font-ui);
  }
  .finished { opacity: 0.6; }
  .next-pill { max-width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .center {
    display: grid;
    place-items: center;
    align-content: center;
    gap: 12px;
    height: 100%;
    text-align: center;
    padding: 32px;
  }
  .err .face { font-size: 40px; }
  .pull-hint {
    position: sticky;
    top: calc(12px + var(--safe-top));
    z-index: 5;
    width: max-content;
    margin: 0 auto -32px;
    padding: 6px 14px;
    border-radius: 16px;
    background: color-mix(in srgb, var(--page-fg) 12%, var(--page-bg));
    font-family: var(--font-ui);
    font-size: 13px;
  }

  .strip {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 10;
    display: flex;
    justify-content: space-between;
    padding: 6px 24px calc(8px + var(--safe-bottom));
    background: var(--page-bg); /* solid page color, never the translucent chrome */
    color: var(--page-fg);
    font-family: var(--reader-font);
    font-size: 14px; /* bodyMedium */
    font-variant-numeric: tabular-nums;
  }
  /* Only the text is dimmed: an opacity on the strip itself made its background see-through,
     so the chapter text scrolling behind showed through it (iPhone, 2026-12-05). */
  .strip span {
    opacity: 0.85;
  }

  .chrome {
    position: absolute;
    z-index: 20;
    color: var(--on-surface);
    background: color-mix(in srgb, var(--surface-container) 92%, transparent);
    -webkit-backdrop-filter: blur(6px);
    backdrop-filter: blur(6px);
  }
  .chrome.top {
    top: 0;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    /* the bar's background runs up behind the status bar; its content sits below it */
    height: calc(64px + var(--safe-top));
    padding: var(--safe-top) 8px 0;
    box-sizing: border-box;
    animation: from-top 200ms var(--ease);
  }
  .titles { flex: 1; min-width: 0; margin-left: 4px; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .chrome.bottom {
    bottom: 0;
    left: 0;
    right: 0;
    display: flex;
    justify-content: space-evenly;
    /* content height 64px, plus the home indicator on iPhones */
    height: calc(64px + var(--safe-bottom));
    padding-bottom: var(--safe-bottom);
    box-sizing: border-box;
    align-items: center;
    animation: from-bottom 200ms var(--ease);
  }
  /* Slim and against the edge: it overlays the text (as on Android), so it should cover as
     little of it as possible. */
  .chrome.seek {
    top: 50%;
    right: max(4px, var(--safe-right));
    transform: translateY(-50%);
    width: 30px;
    height: 60vh; /* ~60% of the height, not full length */
    border-radius: 15px;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 10px 0;
    gap: 8px;
    animation: from-right 200ms var(--ease);
  }
  .vslider {
    position: relative;
    flex: 1;
    width: 30px;
    margin: 8px 0; /* room for the thumb at both ends */
    cursor: pointer;
    touch-action: none;
    outline: none;
  }
  .vslider .rail {
    position: absolute;
    left: 50%;
    top: 0;
    bottom: 0;
    width: 4px;
    transform: translateX(-50%);
    border-radius: 2px;
    background: var(--outline-variant);
    overflow: hidden;
  }
  .vslider .fill { width: 100%; background: var(--primary); }
  .vslider .thumb {
    position: absolute;
    left: 50%;
    width: 16px;
    height: 16px;
    transform: translate(-50%, -50%);
    border-radius: 50%;
    background: var(--primary);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.3);
  }
  .vslider:focus-visible .thumb { outline: 2px solid var(--primary); outline-offset: 2px; }
  .paused {
    position: absolute;
    top: calc(16px + var(--safe-top));
    left: 50%;
    transform: translateX(-50%);
    z-index: 15;
    padding: 6px 14px;
    border-radius: 16px;
    background: var(--inverse-surface);
    color: var(--inverse-on-surface);
  }
  /* Phones: it shows while the bars are up, so it goes under the top one. */
  .paused.below-bar {
    top: calc(64px + 12px + var(--safe-top));
    max-width: calc(100% - 32px);
    white-space: nowrap;
    pointer-events: none; /* a tap on it resumes too */
  }
  /* iPhone: solid bars, so the chapter's text and the clock strip don't show through them. */
  :global(html.ios) .chrome { background: var(--surface-container); -webkit-backdrop-filter: none; backdrop-filter: none; }
  /* iPhone on its side: this page reaches both edges of the screen (+layout.svelte). */
  :global(html.ios) .page { padding-left: var(--safe-left); padding-right: var(--safe-right); }
  :global(html.ios) .strip { padding-left: calc(24px + var(--safe-left)); padding-right: calc(24px + var(--safe-right)); }
  :global(html.ios) .chrome:is(.top, .bottom) { padding-left: calc(8px + var(--safe-left)); padding-right: calc(8px + var(--safe-right)); }
  @keyframes from-top { from { transform: translateY(-100%); opacity: 0; } }
  @keyframes from-bottom { from { transform: translateY(100%); opacity: 0; } }
  @keyframes from-right { from { transform: translate(100%, -50%); opacity: 0; } }
</style>
