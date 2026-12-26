<script module lang="ts">
  import { autoLibraryUpdate } from "$lib/autoLibraryUpdate.svelte";
  import { api as startApi } from "$lib/api";
  import { isAndroid as onAndroid } from "$lib/platform";
  import { warmSort } from "$lib/librarySort";
  // Android's start: ask for the library while the page is still being put together.
  let early = onAndroid && location.pathname === "/library" ? Promise.all([startApi.libraryList(), startApi.categoriesList()]) : null;
  early?.catch(() => {});
  if (early) setTimeout(warmSort);
</script>

<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { markFirstScreen } from "$lib/firstScreen";
  import { legacyImport } from "$lib/legacyImport.svelte";
  import { goto } from "$app/navigation";
  import { updateMessages } from "$lib/updateResult";
  import { isIOS } from "$lib/platform";
  import { onReturn } from "$lib/onReturn";
  import { api, errorText, readerHref, type Category, type LibraryItem } from "$lib/api";
  import CoverCard from "$lib/components/CoverCard.svelte";
  import VirtualList from "$lib/components/VirtualList.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Select from "$lib/components/Select.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { settings, type LibrarySort } from "$lib/settings.svelte";
  import { filterLibrary, sortLibrary } from "$lib/librarySort";
  import { coverSrc } from "$lib/manga";
  import Dialog from "$lib/components/Dialog.svelte";
  import { longpress } from "$lib/longpress";
  import { pullRefresh } from "$lib/pullRefresh";
  import * as haptics from "$lib/haptics";

  let items = $state<LibraryItem[]>([]);
  let categories = $state<Category[]>([]);
  let loaded = $state(false);
  let tab = $state<number>(-1); // -1 = all / uncategorized default view
  let query = $state("");
  let showSort = $state(false);
  let updating = $state(false);

  onMount(load);
  onReturn(load);
  // The old app's library moving in (first launch after the update).
  $effect(() => {
    if (legacyImport.version) untrack(load);
  });

  async function load() {
    const asked = early;
    early = null;
    [items, categories] = await (asked ?? Promise.all([api.libraryList(), api.categoriesList()]));
    loaded = true;
    tick().then(markFirstScreen);
  }

  // Selection (Android: long-press a title, then taps add or remove titles), as in Mihon.
  let selected = $state<Set<number>>(new Set());
  const selecting = $derived(selected.size > 0);
  function toggle(id: number) {
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selected = next;
  }
  function startSelection(id: number) {
    if (!selected.has(id)) toggle(id);
    haptics.selection();
  }
  /** While selecting, a tap on a title toggles it instead of opening it. */
  function selectClick(e: MouseEvent, id: number) {
    if (!selecting) return;
    e.preventDefault();
    e.stopPropagation();
    toggle(id);
  }
  function selectAll() {
    const ids = shown.map((n) => n.id);
    selected = ids.every((i) => selected.has(i)) ? new Set() : new Set(ids);
    haptics.selection();
  }
  async function forSelected(work: (id: number) => Promise<unknown>, done: string) {
    const ids = [...selected];
    selected = new Set();
    try {
      for (const id of ids) await work(id);
      toast(done);
    } catch (e) {
      toast(errorText(e));
    }
    await load();
  }
  const markRead = (read: boolean) =>
    forSelected(async (id) => {
      const v = await api.novelGet(id);
      const ids = v.chapters.filter((c) => c.read !== read).map((c) => c.id);
      if (ids.length) await api.chaptersSetRead(ids, read);
    }, read ? "Marked as read" : "Marked as unread");
  const downloadUnread = () =>
    forSelected(async (id) => {
      const v = await api.novelGet(id);
      const have = new Set(v.downloaded);
      const ids = v.chapters.filter((c) => !c.read && !have.has(c.id)).map((c) => c.id);
      if (ids.length) await api.downloadsEnqueue(ids);
    }, "Downloading unread chapters");
  let removeOpen = $state(false);
  const removeSelected = () => {
    removeOpen = false;
    return forSelected((id) => api.novelSetFavorite(id, false), "Removed from library");
  };
  let catOpen = $state(false);
  let catChoice = $state<Set<number>>(new Set());
  function openCategories() {
    // Ticked: categories every selected title is in already.
    const sel = items.filter((i) => selected.has(i.id));
    catChoice = new Set(categories.filter((c) => sel.every((i) => i.categoryIds.includes(c.id))).map((c) => c.id));
    catOpen = true;
  }
  const applyCategories = () => {
    catOpen = false;
    const ids = [...catChoice];
    return forSelected((id) => api.novelSetCategories(id, ids), "Categories set");
  };
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && selecting && !catOpen && !removeOpen) selected = new Set();
  }

  async function updateLibrary(category?: number) {
    menuOpen = false;
    updating = true;
    try {
      const r = await api.libraryUpdate(category);
      autoLibraryUpdate.ran();
      await load();
      if (r.checked === 0) toast("Nothing to update");
      else for (const m of updateMessages(r, !isIOS)) toast(m.text, undefined, m.ms);
    } catch (e) {
      toast(errorText(e));
    } finally {
      updating = false;
    }
  }

  const sorts: { id: LibrarySort; label: string }[] = [
    { id: "title", label: "Alphabetically" },
    { id: "lastRead", label: "Last read" },
    { id: "latestChapter", label: "Latest chapter" },
    { id: "chapterFetch", label: "Chapter fetch date" },
    { id: "lastUpdate", label: "Last update check" },
    { id: "unread", label: "Unread count" },
    { id: "totalChapters", label: "Total chapters" },
    { id: "dateAdded", label: "Date added" },
    { id: "random", label: "Random" },
  ];

  // The sort in use: the open category's own when "This category only" is on, else the global one.
  const perCategory = $derived(settings.values.libraryPerCategorySort);
  const activeSort = $derived.by(() => {
    const v = settings.values;
    const own = perCategory ? v.libraryCategorySorts[String(tab)] : undefined;
    return own ?? { sort: v.librarySort, desc: v.librarySortDesc };
  });
  function setSort(sort: LibrarySort, desc: boolean) {
    if (perCategory) settings.set("libraryCategorySorts", { ...settings.values.libraryCategorySorts, [String(tab)]: { sort, desc } });
    else {
      settings.set("librarySort", sort);
      settings.set("librarySortDesc", desc);
    }
  }
  function pickSort(id: LibrarySort) {
    const v = settings.values;
    const cur = activeSort;
    // Random has no direction: picking it again shuffles anew.
    if (cur.sort === id && id === "random") settings.set("librarySeed", (v.librarySeed % 1_000_000) + 1);
    else if (cur.sort === id) setSort(id, !cur.desc);
    else setSort(id, cur.desc);
  }

  type FilterKey = "libraryUnreadOnly" | "libraryStartedOnly" | "libraryBookmarkedOnly" | "libraryCompletedOnly";
  const filters: { key: FilterKey; label: string }[] = [
    { key: "libraryUnreadOnly", label: "Unread" },
    { key: "libraryStartedOnly", label: "Started" },
    { key: "libraryBookmarkedOnly", label: "Bookmarked" },
    { key: "libraryCompletedOnly", label: "Completed" },
  ];

  /** The continue button: the first unread chapter in reading order, as on the details page. */
  async function continueReading(n: LibraryItem) {
    try {
      const view = await api.novelGet(n.id);
      const c = view.chapters.find((ch) => !ch.read);
      goto(c ? readerHref(n.kind, c.id) : `/novel/${n.id}`);
    } catch (e) {
      toast(errorText(e));
    }
  }

  const anyFilter = $derived(filters.some((f) => settings.values[f.key]));
  function clearFilters() {
    for (const f of filters) settings.set(f.key, false);
  }

  // Tabs: "Default" (no category) first when used, then each category, like Mihon.
  const hasUncategorized = $derived(items.some((i) => i.categoryIds.length === 0));
  const tabs = $derived([
    ...(hasUncategorized || categories.length === 0 ? [{ id: -1, name: categories.length ? "Default" : "All" }] : []),
    ...categories.map((c) => ({ id: c.id, name: c.name })),
  ]);
  $effect(() => {
    if (tabs.length && !tabs.some((t) => t.id === tab)) tab = tabs[0].id;
  });

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    let list = items.filter((i) =>
      categories.length === 0 ? true : tab === -1 ? i.categoryIds.length === 0 : i.categoryIds.includes(tab),
    );
    if (q) list = list.filter((i) => i.title.toLowerCase().includes(q) || i.author?.toLowerCase().includes(q));
    if (settings.values.libraryKind !== "all") list = list.filter((i) => i.kind === settings.values.libraryKind);
    const v = settings.values;
    list = filterLibrary(list, {
      unread: v.libraryUnreadOnly,
      downloaded: v.libraryDownloadedOnly,
      started: v.libraryStartedOnly,
      bookmarked: v.libraryBookmarkedOnly,
      completed: v.libraryCompletedOnly,
    });
    return sortLibrary(list, activeSort.sort, activeSort.desc, v.librarySeed);
  });

  // The ⋮ menu: update just the open category, or open a random title from what's shown.
  let menuOpen = $state(false);
  const tabName = $derived(tabs.find((t) => t.id === tab)?.name ?? "");
  function openRandom() {
    menuOpen = false;
    if (!shown.length) return toast("Nothing to pick from");
    goto(`/novel/${shown[Math.floor(Math.random() * shown.length)].id}`);
  }

  // The grid is virtualized by rows: work out how many columns fit (what CSS auto-fill would
  // pick from --cover-min) and hand VirtualList one row of covers at a time.
  let gridEl = $state<HTMLDivElement>();
  let cols = $state(3);
  $effect(() => {
    const el = gridEl;
    if (!el) return;
    let raf = 0;
    // Next frame: a new column count changes the grid's height, which inside the callback
    // raised "ResizeObserver loop completed with undelivered notifications".
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        const cs = getComputedStyle(el);
        const width = el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight);
        const min = parseFloat(cs.getPropertyValue("--cover-min")) || 150;
        const gap = 4;
        const fixed = settings.values.libraryColumns;
        cols = fixed > 0 ? fixed : Math.max(1, Math.floor((width + gap) / (min + gap)));
      });
    });
    ro.observe(el);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  });
  // A fixed column count applies straight away (the observer only fires on resizes).
  $effect(() => {
    const fixed = settings.values.libraryColumns;
    if (fixed > 0) cols = fixed;
  });
  const display = $derived(settings.values.libraryDisplay);
  const DISPLAYS = [["compact", "Compact grid"], ["comfortable", "Comfortable grid"], ["cover", "Covers only"], ["list", "List"]] as const;
  const rows = $derived.by(() => {
    const out: LibraryItem[][] = [];
    for (let i = 0; i < shown.length; i += cols) out.push(shown.slice(i, i + cols));
    return out;
  });

  const countFor = (id: number) =>
    items.filter((i) => (id === -1 ? (categories.length ? i.categoryIds.length === 0 : true) : i.categoryIds.includes(id))).length;
</script>

<svelte:window onkeydown={onKey} />

<div class="screen" data-selecting={selecting || undefined}>
  {#if selecting}
  <header class="top-bar">
    <button class="icon-btn" title="Clear selection" onclick={() => (selected = new Set())}><Icon name="close" /></button>
    <h1>{selected.size} selected</h1>
    <button class="icon-btn" title="Select all" onclick={selectAll}><Icon name="select_all" /></button>
    <div class="sel-actions top">{@render selActions()}</div>
  </header>
  {:else}
  <header class="top-bar">
    <h1>Library</h1>
    {#if items.some((i) => i.kind === "manga")}
      <div class="kinds">
        {#each [["all", "All"], ["novel", "Novels"], ["manga", "Manga"]] as [k, label]}
          <button class="chip" class:selected={settings.values.libraryKind === k} onclick={() => settings.set("libraryKind", k as "all" | "novel" | "manga")}>{label}</button>
        {/each}
      </div>
    {/if}
    <input class="text-field search" type="search" enterkeyhint="search" placeholder="Search library" bind:value={query} />
    <button class="icon-btn" class:active={showSort} title="Sort & filter" onclick={() => (showSort = !showSort)}><Icon name="filter_list" /></button>
    <button class="icon-btn" title="Update library" disabled={updating} onclick={() => updateLibrary()}><Icon name="refresh" class={updating ? "spin" : ""} /></button>
    <button class="icon-btn" class:active={menuOpen} title="More" onclick={() => (menuOpen = !menuOpen)}><Icon name="more_vert" /></button>
  </header>
  {/if}
  {#if menuOpen}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="menu-scrim" onclick={() => (menuOpen = false)}></div>
    <div class="menu" role="menu">
      {#if categories.length}
        <button role="menuitem" disabled={updating} onclick={() => updateLibrary(tab)}><Icon name="refresh" size={20} />Update “{tabName}”</button>
      {/if}
      <button role="menuitem" onclick={openRandom}><Icon name="shuffle" size={20} />Open a random entry</button>
    </div>
  {/if}

  {#if tabs.length > 1}
    <div class="tabs">
      {#each tabs as t (t.id)}
        <button class:on={tab === t.id} onclick={() => (tab = t.id)}>{t.name} <span class="count">{countFor(t.id)}</span></button>
      {/each}
    </div>
  {/if}

  {#if showSort}
    <div class="sortbar">
      <div class="grp">
        <span class="grp-label label-medium">Sort</span>
        {#each sorts as so}
          <button class="chip" class:selected={activeSort.sort === so.id} onclick={() => pickSort(so.id)}>
            {#if activeSort.sort === so.id}<Icon name={so.id === "random" ? "shuffle" : activeSort.desc ? "arrow_downward" : "arrow_upward"} size={16} />{/if}
            {so.label}
          </button>
        {/each}
        {#if tabs.length > 1}
          <button class="chip" class:selected={perCategory} title="Each category keeps its own sort" onclick={() => settings.set("libraryPerCategorySort", !perCategory)}>
            {#if perCategory}<Icon name="check" size={16} />{/if}Per category
          </button>
        {/if}
      </div>
      <div class="grp">
        <span class="grp-label label-medium">Filter</span>
        {#each filters as f}
          <button class="chip" class:selected={settings.values[f.key]} onclick={() => settings.set(f.key, !settings.values[f.key])}>{f.label}</button>
        {/each}
      </div>
      <div class="grp">
        <span class="grp-label label-medium">Show</span>
        <button class="chip" class:selected={settings.values.showUnreadBadge} onclick={() => settings.set("showUnreadBadge", !settings.values.showUnreadBadge)}>Unread badge</button>
        <button class="chip" class:selected={settings.values.showDownloadBadge} onclick={() => settings.set("showDownloadBadge", !settings.values.showDownloadBadge)}>Downloaded badge</button>
        <button class="chip" class:selected={settings.values.showContinueButton} onclick={() => settings.set("showContinueButton", !settings.values.showContinueButton)}>Continue button</button>
      </div>
      <div class="grp">
        <span class="grp-label label-medium">Display</span>
        {#each DISPLAYS as [d, label] (d)}
          <button class="chip" class:selected={display === d} onclick={() => settings.set("libraryDisplay", d)}>{label}</button>
        {/each}
        {#if display !== "list"}
          <Select title="Items per row" value={settings.values.libraryColumns} format={(l) => `Per row: ${l}`}
            options={[[0, "Auto"], ...[2, 3, 4, 5, 6, 8].map((n) => [n, String(n)] as const)]}
            onchange={(v) => settings.set("libraryColumns", v)} />
        {/if}
      </div>
    </div>
  {/if}

  <!-- Pull down to update the open category (the whole library without categories), as in Mihon. -->
  <div class="scroll" use:pullRefresh={{ enabled: !updating && !selecting, onRefresh: () => updateLibrary(categories.length ? tab : undefined) }}>
    {#if loaded && items.length === 0}
      <div class="empty">
        <div class="face">(´･ω･`)</div>
        <div class="body-large">Your library is empty</div>
        <a class="btn tonal" href="/browse"><Icon name="explore" size={18} />Browse sources</a>
      </div>
    {:else if loaded && shown.length === 0}
      <div class="empty">
        <div class="face">(・_・;)</div>
        {#if anyFilter}
          <div>No titles match the filters</div>
          <button class="btn tonal" onclick={clearFilters}><Icon name="filter_list" size={18} />Clear filters</button>
        {:else}
          <div>Nothing here</div>
        {/if}
      </div>
    {:else if display === "list"}
      <div class="list">
        <VirtualList items={shown} estimate={72} overscan={8}>
          {#snippet row(n: LibraryItem)}
            <a class="list-row" class:sel={selected.has(n.id)} href="/novel/{n.id}" use:longpress={() => startSelection(n.id)} onclickcapture={(e) => selectClick(e, n.id)}>
              <span class="thumb">{#if n.cover}{#key n.cover}<img src={coverSrc(n.kind, n.sourceId, n.cover)} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={(e) => ((e.currentTarget as HTMLImageElement).style.visibility = "hidden")} />{/key}{/if}</span>
              <span class="list-text">
                <span class="body-large ellipsis">{n.title}</span>
                <span class="body-small muted ellipsis">{n.author ?? ""}</span>
              </span>
              {#if settings.values.showUnreadBadge && n.unread > 0}<span class="badge">{n.unread}</span>{/if}
              {#if settings.values.showDownloadBadge && n.downloaded > 0}<span class="badge tertiary">{n.downloaded}</span>{/if}
              {#if settings.values.showContinueButton && n.unread > 0}
                <button class="icon-btn" title="Continue reading" onclick={(e) => { e.preventDefault(); e.stopPropagation(); continueReading(n); }}><Icon name="play_arrow" fill /></button>
              {/if}
            </a>
          {/snippet}
        </VirtualList>
      </div>
    {:else}
      <div class="grid" bind:this={gridEl}>
        {#key `${display}-${cols}`}
          <VirtualList items={rows} estimate={260} overscan={5}>
            {#snippet row(r: LibraryItem[])}
              <div class="grid-row" style="grid-template-columns: repeat({cols}, minmax(0, 1fr))">
                {#each r as n}
                  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                  <div class="pick" class:sel={selected.has(n.id)} use:longpress={() => startSelection(n.id)} onclickcapture={(e) => selectClick(e, n.id)}>
                  <CoverCard variant={display} href="/novel/{n.id}" title={n.title} cover={coverSrc(n.kind, n.sourceId, n.cover)} unread={settings.values.showUnreadBadge ? n.unread : 0} downloaded={settings.values.showDownloadBadge ? n.downloaded : 0} onContinue={!selecting && settings.values.showContinueButton && n.unread > 0 ? () => continueReading(n) : undefined} />
                  </div>
                {/each}
              </div>
            {/snippet}
          </VirtualList>
        {/key}
      </div>
    {/if}
  </div>
  {#if selecting}
    <div class="sel-actions bottom">{@render selActions()}</div>
  {/if}
</div>

{#snippet selActions()}
  {#if categories.length}<button class="icon-btn" title="Set categories" onclick={openCategories}><Icon name="label" /></button>{/if}
  <button class="icon-btn" title="Mark as read" onclick={() => markRead(true)}><Icon name="done_all" /></button>
  <button class="icon-btn" title="Mark as unread" onclick={() => markRead(false)}><Icon name="remove_done" /></button>
  <button class="icon-btn" title="Download unread chapters" onclick={downloadUnread}><Icon name="download" /></button>
  <button class="icon-btn" title="Remove from library" onclick={() => (removeOpen = true)}><Icon name="delete" /></button>
{/snippet}

<Dialog bind:open={catOpen} title="Set categories">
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
    <button class="btn text" onclick={() => (catOpen = false)}>Cancel</button>
    <button class="btn" onclick={applyCategories}>OK</button>
  {/snippet}
</Dialog>

<Dialog bind:open={removeOpen} title="Remove from library?">
  <p>{selected.size === 1 ? "This title leaves" : `These ${selected.size} titles leave`} your library. Downloads and reading history stay.</p>
  {#snippet actions()}
    <button class="btn text" onclick={() => (removeOpen = false)}>Cancel</button>
    <button class="btn" onclick={removeSelected}>Remove</button>
  {/snippet}
</Dialog>

<style>
  .pick { border-radius: var(--radius-s); transition: background 120ms; }
  .pick.sel, .list-row.sel { background: color-mix(in srgb, var(--primary) 28%, transparent); }
  .pick.sel :global(img) { opacity: 0.75; }
  .cat { display: flex; align-items: center; gap: 12px; min-height: 44px; }
  .sel-actions { display: flex; align-items: center; margin-left: auto; }
  .sel-actions.bottom { display: none; }
  /* Phones: the actions sit in a bar at the bottom, where the thumb is. */
  @media (max-width: 600px) {
    .sel-actions.top { display: none; }
    .sel-actions.bottom {
      display: flex;
      justify-content: space-around;
      margin: 0;
      padding: 4px 8px;
      border-top: 1px solid var(--outline-variant);
      background: var(--surface-container-high);
    }
  }
  /* The pill fills the space between the title and the icons (a fixed width left a big gap). */
  .search { flex: 1; min-width: 0; width: auto; max-width: 420px; margin-left: 12px; }
  .top-bar h1 { flex: none; margin-right: 0; }
  .kinds { display: flex; gap: 6px; margin-right: 8px; }
  /* Phones: the kind chips get their own row under the title instead of squeezing it. */
  @media (max-width: 600px) {
    .top-bar { flex-wrap: wrap; row-gap: 10px; padding-bottom: 12px; }
    .kinds { order: 10; flex-basis: 100%; margin: 0; padding-left: 4px; }
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 0 16px;
    border-bottom: 1px solid var(--outline-variant);
    overflow-x: auto;
    flex: none;
  }
  .tabs button {
    height: 48px;
    padding: 0 16px;
    border: none;
    background: none;
    color: var(--on-surface-variant);
    font-weight: 500;
    border-bottom: 3px solid transparent;
    white-space: nowrap;
  }
  .tabs button.on { color: var(--primary); border-bottom-color: var(--primary); }
  .count { opacity: 0.7; font-size: 12px; }
  .menu-scrim { position: fixed; inset: 0; z-index: 30; }
  .menu {
    position: absolute;
    top: calc(56px + var(--safe-top, 0px));
    right: 12px;
    z-index: 31;
    min-width: 220px;
    padding: 8px 0;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.25);
  }
  .menu button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    height: 48px;
    padding: 0 16px;
    border: none;
    background: none;
    color: var(--on-surface);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .menu button:hover { background: color-mix(in srgb, var(--on-surface) 8%, transparent); }
  .menu button:disabled { opacity: 0.38; }
  .sortbar {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 8px 24px 12px;
    flex: none;
  }
  .grp { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .grp-label { width: 100%; color: var(--on-surface-variant); }
  .grid {
    padding: 8px 20px 20px;
  }
  .list { padding: 4px 8px 20px; }
  .list-row {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 72px;
    padding: 0 12px;
    border-radius: var(--radius-m);
    color: var(--on-surface);
  }
  .list-row:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .thumb { flex: none; width: 40px; height: 56px; border-radius: 6px; overflow: hidden; background: var(--surface-container-high); }
  .thumb img { width: 100%; height: 100%; object-fit: cover; }
  .list-text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  /* Row gap as padding, so it counts in the row height VirtualList measures. */
  .grid-row {
    display: grid;
    gap: 4px;
    padding-bottom: 4px;
  }
</style>
