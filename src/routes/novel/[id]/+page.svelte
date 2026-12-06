<script lang="ts">
  import { longpress } from "$lib/longpress";
  import * as haptics from "$lib/haptics";
  // Novel details. Two panes on a wide window (info | chapters), stacked when narrow.
  // Chapters default to chapter-1-first, like the Android app does for novels.
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { api, errorText, readerHref, type Category, type Chapter, type NovelView } from "$lib/api";
  import { coverSrc } from "$lib/manga";
  import Dialog from "$lib/components/Dialog.svelte";
  import DownloadCircle from "$lib/components/DownloadCircle.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { formatDate } from "$lib/format";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { tick, untrack } from "svelte";
  import { downloads } from "$lib/downloads.svelte";
  import { isIOS } from "$lib/platform";
  import { webUrl } from "$lib/webUrl";

  const id = $derived(Number(page.params.id));

  let view = $state<NovelView | null>(null);
  /** The title's page on the source's site (manga plugins store site paths). */
  const siteUrl = $derived(view ? webUrl(view.novel.url, view.source?.baseUrl) : "");
  function share() {
    if (view) api.shareLink(siteUrl, view.novel.title).catch((e) => toast(errorText(e)));
  }
  let error = $state<string | null>(null);
  let refreshing = $state(false);
  let descExpanded = $state(false);
  let coverFailed = $state(false);

  let sortDesc = $state(false);
  let filter = $state<"all" | "unread" | "bookmarked">("all");
  let selected = $state<Set<number>>(new Set());
  let lastClicked: number | null = null;
  /** Selection mode: entered by a long-press or the Select button; then a tap toggles a chapter. */
  let selectMode = $state(false);
  const selecting = $derived(selectMode || selected.size > 0);
  function clearSelection() {
    selected = new Set();
    selectMode = false;
  }
  let rangeDialog = $state(false);
  let rangeText = $state("");
  let rangeError = $state("");
  let chapterList = $state<HTMLUListElement | null>(null);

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
    const list = n === "all" ? view.chapters : view.chapters.filter((c) => !c.read);
    const pick = typeof n === "number" ? list.filter((c) => !downloaded.has(c.id)).slice(0, n) : list;
    download(pick.map((c) => c.id));
  }

  $effect(() => {
    const novelId = id;
    untrack(() => load(novelId));
  });

  async function load(novelId: number) {
    error = null;
    view = null;
    clearSelection();
    try {
      view = await api.novelGet(novelId);
      if (!view.novel.initialized || view.chapters.length === 0) await refresh();
      if (novelId === id) await scrollToCurrent();
    } catch (e) {
      error = errorText(e);
    }
  }

  /** Brings the chapter the reader was on into view (opening from the library or coming back
   *  from the reader), instead of always starting at chapter 1. */
  async function scrollToCurrent() {
    if (!view) return;
    const target = view.lastReadChapterId ?? (anyRead ? nextChapter?.id : null);
    if (target == null) return;
    await tick();
    const row = chapterList?.querySelector<HTMLElement>(`li[data-ch="${target}"]`);
    row?.scrollIntoView({ block: "center", behavior: "instant" });
  }

  // Why the chapter list is empty, when a refresh failed (e.g. a licensed MangaDex title).
  let refreshError = $state<string | null>(null);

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
    categories = await api.categoriesList();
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

  const shown = $derived.by(() => {
    if (!view) return [] as Chapter[];
    let list = view.chapters;
    if (filter === "unread") list = list.filter((c) => !c.read);
    if (filter === "bookmarked") list = list.filter((c) => c.bookmark);
    return sortDesc ? [...list].reverse() : list;
  });

  /** Next chapter to read: the first unread in reading order (resumes a half-read one). */
  const nextChapter = $derived(view?.chapters.find((c) => !c.read) ?? null);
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
    selectMode = true;
    lastClicked = c.id;
    haptics.selection();
  }

  async function setRead(ids: number[], read: boolean) {
    if (!view) return;
    await api.chaptersSetRead(ids, read);
    for (const c of view.chapters) if (ids.includes(c.id)) { c.read = read; c.progress = read ? 100 : 0; if (!read) c.lastParagraph = 0; }
    clearSelection();
  }

  async function setBookmark(ids: number[], bookmark: boolean) {
    if (!view) return;
    await api.chaptersSetBookmark(ids, bookmark);
    for (const c of view.chapters) if (ids.includes(c.id)) c.bookmark = bookmark;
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
    selectMode = true;
    haptics.selection();
  }

  function openRange() {
    rangeText = "";
    rangeError = "";
    rangeDialog = true;
  }

  /** "30-55", "7" or "1-5, 9, 12-14": chapter numbers (the position in the list when a
   *  chapter has no number). Adds to what is already selected. */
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
    selectMode = true;
    rangeDialog = false;
    haptics.selection();
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="screen">
  <header class="top-bar">
    {#if selecting}
      <button class="icon-btn" title="Clear selection" onclick={clearSelection}><Icon name="close" /></button>
      <h1>{selected.size} selected</h1>
      <button class="icon-btn" title="Select all" onclick={selectAll}><Icon name="select_all" /></button>
      <button class="icon-btn" title="Select range (e.g. 30-55)" onclick={openRange}><Icon name="format_list_bulleted" /></button>
      <div class="sel-actions top">{@render selActions()}</div>
    {:else}
      <button class="icon-btn" title="Back" onclick={() => history.back()}><Icon name="arrow_back" /></button>
      <span style="flex: 1"></span>
      {#if view}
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
      {#if view}
        {#if isIOS}<button class="icon-btn" title="Share" onclick={share}><Icon name="ios_share" /></button>{/if}
        <button class="icon-btn" title="Open in browser" onclick={() => view && openUrl(siteUrl)}><Icon name="open_in_new" /></button>
      {/if}
    {/if}
  </header>

  {#if error}
    <div class="empty"><div class="face">(╥﹏╥)</div><div>{error}</div><button class="btn tonal" onclick={() => load(id)}>Retry</button></div>
  {:else if !view}
    <div class="empty"><div class="spinner"></div></div>
  {:else}
    {@const n = view.novel}
    <div class="panes">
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
              {#if n.status}<Icon name="schedule" size={16} /> {n.status} · {/if}{view.sourceName ?? "Source not installed"}
            </div>
          </div>
        </div>

        <div class="actions">
          <button class="action" class:on={n.favorite} onclick={toggleLibrary}>
            <Icon name="favorite" fill={n.favorite} />
            <span class="label-medium">{n.favorite ? "In library" : "Add to library"}</span>
          </button>
          <button class="action" onclick={() => openUrl(siteUrl)}>
            <Icon name="public" /><span class="label-medium">WebView</span>
          </button>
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
        {#if n.genres.length}
          <div class="genres">{#each n.genres as g}<span class="chip">{g}</span>{/each}</div>
        {/if}
      </section>

      <section class="chapters">
        <div class="ch-head">
          <span class="title-medium">{view.chapters.length} chapters</span>
          <span class="spacer"></span>
          <button class="chip" class:selected={filter !== "all"} onclick={() => (filter = filter === "all" ? "unread" : filter === "unread" ? "bookmarked" : "all")}>
            <Icon name="filter_list" size={18} />{filter === "all" ? "All" : filter === "unread" ? "Unread" : "Bookmarked"}
          </button>
          {#if !selecting}
            <button class="icon-btn" title="Select chapters" onclick={() => { selectMode = true; haptics.selection(); }}><Icon name="check_circle" /></button>
          {/if}
          <button class="icon-btn" title={sortDesc ? "Newest first" : "Oldest first"} onclick={() => (sortDesc = !sortDesc)}>
            <Icon name={sortDesc ? "arrow_downward" : "arrow_upward"} />
          </button>
        </div>
        {#if nextChapter}
          <a class="btn resume" href={readerHref(n.kind, nextChapter.id)}>
            <Icon name="play_arrow" fill />{anyRead ? "Continue" : "Start"} · {nextChapter.name}
          </a>
        {/if}
        <div class="scroll">
          {#if refreshing && view.chapters.length === 0}
            <div class="empty"><div class="spinner"></div></div>
          {:else if shown.length === 0}
            <div class="empty"><div>{view.chapters.length === 0 && refreshError ? refreshError : "No chapters"}</div></div>
          {/if}
          <ul bind:this={chapterList}>
            {#each shown as c (c.id)}
              {@const dl = downloads.status[c.id]}
              <li data-ch={c.id} class:read={c.read} class:sel={selected.has(c.id)} class:selecting>
                <a class="row" href={readerHref(view.novel.kind, c.id)} onclick={(e) => onRowClick(e, c)} use:longpress={() => startSelection(c)}>
                  <div class="text">
                    <div class="body-medium name">
                      {#if c.bookmark}<Icon name="bookmark" fill size={16} class="bm" />{/if}
                      {#if c.locked}<Icon name="lock" size={16} />{/if}
                      {c.name}
                    </div>
                    <div class="body-small muted">
                      {formatDate(c.dateUpload)}
                      {#if !c.read && c.progress > 0 && c.progress < 100}{c.dateUpload ? " • " : ""}Progress {c.progress}%{/if}
                    </div>
                  </div>
                </a>
                <div class="row-actions">
                  <button class="icon-btn" title={c.bookmark ? "Remove bookmark" : "Bookmark"} onclick={() => setBookmark([c.id], !c.bookmark)}><Icon name="bookmark" fill={c.bookmark} size={20} /></button>
                  <button class="icon-btn" title={c.read ? "Mark as unread" : "Mark as read"} onclick={() => setRead([c.id], !c.read)}><Icon name={c.read ? "remove_done" : "done_all"} size={20} /></button>
                  <button class="icon-btn" title="Mark previous as read" onclick={() => markPreviousRead(c)}><Icon name="vertical_align_top" size={20} /></button>
                </div>
                {#if downloaded.has(c.id)}
                  <DownloadCircle state="done" title="Downloaded (click to delete)" onclick={() => deleteDownloads([c.id])} />
                {:else if dl === "downloading"}
                  <DownloadCircle state="downloading" progress={downloads.progress[c.id]} title="Downloading…" />
                {:else if dl === "queued"}
                  <DownloadCircle state="queued" title="Queued (click to cancel)" onclick={() => api.downloadsCancel([c.id])} />
                {:else if dl === "failed"}
                  <DownloadCircle state="failed" title={`Failed: ${downloads.errors[c.id] ?? ""} (click to retry)`} onclick={() => download([c.id])} />
                {:else}
                  <DownloadCircle state="none" title="Download" onclick={() => download([c.id])} />
                {/if}
              </li>
            {/each}
          </ul>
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
    <button class="icon-btn" title="Delete downloads" onclick={() => deleteDownloads([...selected])}><Icon name="delete" /></button>
  {/if}
  <button class="icon-btn" title="Bookmark" disabled={none} onclick={() => setBookmark([...selected], !selectedList.every((c) => c.bookmark))}><Icon name="bookmark" /></button>
  <button class="icon-btn" title="Mark as read" disabled={none} onclick={() => setRead([...selected], true)}><Icon name="done_all" /></button>
  <button class="icon-btn" title="Mark as unread" disabled={none} onclick={() => setRead([...selected], false)}><Icon name="remove_done" /></button>
{/snippet}

<Dialog bind:open={rangeDialog} title="Select range" width={340}>
  <form id="range-form" onsubmit={(e) => { e.preventDefault(); applyRange(); }}>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="range-input" bind:value={rangeText} placeholder="30-55" autocomplete="off" autofocus
      oninput={() => (rangeError = "")} />
  </form>
  <div class="body-small range-help" class:err={rangeError}>{rangeError || "Chapter numbers, e.g. 30-55 or 1-10, 15"}</div>
  {#snippet actions()}
    <button class="btn text" onclick={() => (rangeDialog = false)}>Cancel</button>
    <button class="btn" type="submit" form="range-form">Select</button>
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
    .panes { grid-template-columns: minmax(0, 1fr); grid-auto-rows: max-content; overflow-y: auto; }
    .panes .scroll { overflow: visible; }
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
  .actions {
    display: flex;
    margin: 16px 0 8px;
  }
  .action {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 8px;
    border: none;
    border-radius: var(--radius-m);
    background: none;
    color: var(--on-surface-variant);
  }
  .action:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .action.on { color: var(--primary); }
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
  ul { list-style: none; margin: 0; padding: 0 8px 8px; }
  li {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-m);
  }
  @media (hover: hover) { li:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); } }
  li.sel { background: var(--secondary-container); }
  li.read .text { opacity: 0.45; }
  .row {
    flex: 1;
    min-width: 0;
    user-select: none; /* Shift+click selects chapters, not the text between two clicks */
    border-radius: var(--radius-m);
    display: block;
    padding: 12px 12px;
  }
  .row:focus-visible { outline-offset: -2px; } /* inside the rounded row, not a box around it */
  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name :global(.icon) { vertical-align: -3px; margin-right: 2px; }
  .name :global(.bm) { color: var(--primary); }
  .row-actions {
    display: none;
    padding-right: 4px;
  }
  /* Touch has no hover: WebKit keeps :hover on the last tapped row, which squashed the title. */
  @media (hover: hover) { li:not(.selecting):hover .row-actions { display: flex; } }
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
    font-size: 18px; /* 16 px or more, or iOS zooms the page when the field gets focus */
    border-radius: var(--radius-s);
    border: 1px solid var(--outline);
    background: transparent;
    color: var(--on-surface);
  }
  .range-help { margin-top: 8px; min-height: 1.4em; color: var(--on-surface-variant); }
  .range-help.err { color: var(--error); }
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
