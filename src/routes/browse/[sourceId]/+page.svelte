<script lang="ts">
  import { goBack } from "$lib/androidBack";
  // One source: Popular / Latest / Search, with the plugin's filters. Infinite scroll.
  import { page } from "$app/state";
  import { api, errorText, type BrowseItem, type BrowseQuery } from "$lib/api";
  import CoverCard from "$lib/components/CoverCard.svelte";
  import { settings } from "$lib/settings.svelte";
  import { coverSrc } from "$lib/manga";
  import Icon from "$lib/components/Icon.svelte";
  import CoverSkeleton from "$lib/components/CoverSkeleton.svelte";
  import Select from "$lib/components/Select.svelte";
  import Dialog from "$lib/components/Dialog.svelte";
  import { isAndroid, isIOS } from "$lib/platform";
  import { sources } from "$lib/sources.svelte";
  import { onMount, untrack } from "svelte";
  import type { Snapshot } from "./$types";
  import { restoreScrollTop } from "$lib/scrollRestore";

  const sourceId = $derived(page.params.sourceId ?? "");
  const source = $derived(sources.byId(sourceId));

  type Tab = "popular" | "latest" | "search";
  // ?q= (from global search's "more" link) opens straight into a search.
  const startQuery = page.url.searchParams.get("q") ?? "";
  let query = $state(startQuery);
  let tab = $state<Tab>(startQuery ? "search" : (page.url.searchParams.get("tab") as Tab) || "popular");
  let filterValues = $state<Record<string, string>>({});
  let showFilters = $state(false);
  // Android: a sheet with its own copy, so nothing changes until Apply.
  let draft = $state<Record<string, string>>({});
  const activeFilters = $derived(Object.values(filterValues).filter(Boolean).length);
  function openFilters() {
    draft = { ...filterValues };
    showFilters = true;
  }
  function applyFilters() {
    showFilters = false;
    filterValues = { ...draft };
    // Nothing picked and nothing typed: back to the plain list.
    if (!query.trim() && !activeFilters) {
      if (tab === "search") tab = "popular";
      return;
    }
    tab = "search";
    reset();
  }

  let items = $state<BrowseItem[]>([]);
  let pageNo = $state(0);
  let hasNext = $state(true);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let generation = 0;

  onMount(() => {
    if (!sources.loaded) sources.refresh();
  });

  function currentQuery(): BrowseQuery {
    if (tab === "latest") return { kind: "latest" };
    if (tab === "search") {
      const filters: Record<string, string> = {};
      for (const [k, v] of Object.entries(filterValues)) if (v) filters[k] = v;
      return { kind: "search", query: query.trim(), filters };
    }
    return { kind: "popular" };
  }

  function reset() {
    generation++;
    // A new list (tab switch, search) starts at the top, not at the old list's scroll offset.
    if (scrollEl) scrollEl.scrollTop = 0;
    items = [];
    pageNo = 0;
    hasNext = true;
    error = null;
    loading = false;
    loadMore();
  }

  async function loadMore() {
    if (loading || !hasNext || !sourceId) return;
    loading = true;
    const gen = generation;
    let added = 0;
    try {
      const res = await api.sourceBrowse(sourceId, currentQuery(), pageNo + 1);
      if (gen !== generation) return;
      const seen = new Set(items.map((i) => i.url));
      const fresh = res.novels.filter((n) => !seen.has(n.url));
      // A fling that began before the skeleton locked scrolling can still have moved the list.
      if (!items.length && scrollEl) scrollEl.scrollTop = 0;
      items.push(...fresh);
      added = fresh.length;
      pageNo += 1;
      hasNext = res.hasNextPage && res.novels.length > 0;
    } catch (e) {
      if (gen === generation) error = errorText(e);
    } finally {
      if (gen === generation) {
        loading = false;
        // A page that doesn't fill the screen (a big or full-screen window) leaves the sentinel
        // in view, and the observer only fires when visibility changes: keep filling.
        if (sentinelVisible && hasNext && added > 0 && !error) setTimeout(loadMore, 0);
      }
    }
  }

  // (Re)load when the source or tab changes; search reloads on submit. untrack: reset() reads
  // and writes the paging state, which would otherwise re-trigger this effect forever.
  // Back from a title: the list, its paging and the scroll position come back as they were,
  // instead of reloading page 1 at the top.
  let scrollEl: HTMLElement | undefined = $state();
  let restoredKey: string | null = null;
  type Saved = { tab: Tab; query: string; items: BrowseItem[]; pageNo: number; hasNext: boolean; top: number; filterValues?: Record<string, string> };
  export const snapshot: Snapshot<Saved> = {
    capture: () => ({ tab, query, items: $state.snapshot(items) as BrowseItem[], pageNo, hasNext, top: scrollEl?.scrollTop ?? 0, filterValues: $state.snapshot(filterValues), }),
    restore: (s) => {
      if (!s?.items?.length) return;
      generation++; // drops the page-1 load that mounting started
      restoredKey = `${sourceId}|${s.tab}`;
      setTimeout(() => (restoredKey = null), 0);
      tab = s.tab;
      query = s.query;
      filterValues = s.filterValues ?? {};
      items = s.items;
      pageNo = s.pageNo;
      hasNext = s.hasNext;
      loading = false;
      error = null;
      restoreScrollTop(scrollEl, s.top);
    },
  };

  $effect(() => {
    const id = sourceId;
    const t = tab;
    if (restoredKey === `${id}|${t}`) return void (restoredKey = null);
    if (id && (t !== "search" || untrack(() => query.trim()))) untrack(reset);
  });

  function submitSearch(e: Event) {
    e.preventDefault();
    tab = "search";
    reset();
  }

  let sentinel: HTMLElement | undefined = $state();
  let sentinelVisible = false;
  $effect(() => {
    if (!sentinel) return;
    const io = new IntersectionObserver((entries) => {
      sentinelVisible = entries[0].isIntersecting;
      if (sentinelVisible) loadMore();
    }, { rootMargin: "600px" });
    io.observe(sentinel);
    return () => io.disconnect();
  });

  /** "Any" first, unless the source has its own "all" choice (Webnovel): two empty values broke the picker. */
  function pickerOptions(options: { value: string; label: string }[]) {
    const own = options.map((o) => [o.value, o.label] as const);
    return own.some(([v]) => v === "") ? own : [["", "Any"] as const, ...own];
  }
</script>

<div class="screen">
  <header class="top-bar">
    <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
    <h1>{source?.name ?? "Source"}</h1>
    <form class="search" onsubmit={submitSearch}>
      <input class="text-field" placeholder="Search {source?.name ?? ''}" bind:value={query} />
    </form>
    {#if source?.baseUrl}
      <a class="icon-btn" href={source.baseUrl} target="_blank" rel="noreferrer" title="Open site in browser"><Icon name="open_in_new" /></a>
    {/if}
  </header>

  <div class="chips">
    <button class="chip" class:selected={tab === "popular"} onclick={() => (tab = "popular")}><Icon name="favorite" size={18} />Popular</button>
    {#if source?.supportsLatest !== false}
      <button class="chip" class:selected={tab === "latest"} onclick={() => (tab = "latest")}><Icon name="new_label" size={18} />Latest</button>
    {/if}
    {#if source?.filters.length}
      {#if isAndroid}
        <button class="chip" class:selected={activeFilters > 0} onclick={openFilters}><Icon name="filter_list" size={18} />Filter{activeFilters ? ` (${activeFilters})` : ""}</button>
      {:else}
        <button class="chip" class:selected={showFilters} onclick={() => (showFilters = !showFilters)}><Icon name="filter_list" size={18} />Filter</button>
      {/if}
    {/if}
    {#if tab === "search" && (!isAndroid || query)}<span class="chip selected"><Icon name="search" size={18} />{query || "Filtered"}</span>{/if}
  </div>

  {#if isAndroid && source}
    <Dialog bind:open={showFilters} title="Filter">
      <div class="sheet-filters">
        {#each source.filters as f (f.id)}
          <div class="sheet-filter" class:set={!!draft[f.id]}>
            <span class="label-medium">{f.name}</span>
            <Select title={f.name} value={draft[f.id] ?? ""} onchange={(v) => (draft[f.id] = v)}
              options={pickerOptions(f.options)} />
          </div>
        {/each}
      </div>
      {#snippet actions()}
        <button class="btn text" disabled={!Object.values(draft).some(Boolean)} onclick={() => (draft = {})}>Reset</button>
        <button class="btn apply" onclick={applyFilters}>Apply</button>
      {/snippet}
    </Dialog>
  {:else if showFilters && source}
    <div class="filters">
      {#each source.filters as f (f.id)}
        <div class="filter">
          <span class="label-medium muted">{f.name}</span>
          <Select title={f.name} value={filterValues[f.id] ?? ""} onchange={(v) => (filterValues[f.id] = v)}
            options={isIOS ? [["", "Any"], ...f.options.map((o) => [o.value, o.label] as const)] : pickerOptions(f.options)} />
        </div>
      {/each}
      <button class="btn" onclick={() => { tab = "search"; reset(); }}>Apply</button>
      <button class="btn text" onclick={() => (filterValues = {})}>Reset</button>
    </div>
  {/if}

  <div class="scroll" class:locked={loading && !items.length} bind:this={scrollEl}>
    {#if items.length}
      <div class="grid">
        {#each settings.values.browseHideInLibrary ? items.filter((n) => !n.favorite) : items as n (n.url)}
          <CoverCard href="/novel/{n.id}" title={n.title} cover={coverSrc(source?.kind, sourceId, n.cover)} inLibrary={n.favorite} />
        {/each}
      </div>
    {/if}

    {#if error}
      <div class="empty">
        <div class="face">(╥﹏╥)</div>
        <div class="error-text">{error}</div>
        <button class="btn tonal" onclick={() => { error = null; loadMore(); }}><Icon name="refresh" size={18} />Retry</button>
      </div>
    {:else if loading && !items.length}
      <CoverSkeleton />
    {:else if loading}
      <div class="loading"><div class="spinner"></div></div>
    {:else if !items.length && !hasNext}
      <div class="empty"><div class="face">(・_・;)</div><div>No results found</div></div>
    {/if}
    <div bind:this={sentinel} class="sentinel"></div>
  </div>
</div>

<style>
  /* Only the skeleton is showing: scrolling it would leave the results at that offset. */
  .scroll.locked { overflow: hidden; }
  .search {
    display: flex;
    margin-left: auto;
  }
  .search .text-field {
    width: min(360px, 40vw);
  }
  .chips {
    display: flex;
    gap: 8px;
    padding: 0 24px 12px;
    flex-wrap: wrap;
    flex: none;
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 16px;
    margin: 0 24px 12px;
    padding: 16px;
    border-radius: var(--radius-l);
    background: var(--surface-container-low);
    flex: none;
  }
  .filter {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .filter :global(.sel-pill) {
    min-width: 180px;
    justify-content: space-between;
  }
  .sheet-filters {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px 12px;
  }
  .sheet-filter {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  /* An odd one out takes the whole row instead of leaving a gap. */
  .sheet-filter:last-child:nth-child(odd) { grid-column: 1 / -1; }
  .sheet-filter :global(.sel-pill) {
    width: 100%;
    height: 48px;
    padding: 0 10px 0 16px;
    border-radius: var(--radius-m);
    justify-content: space-between;
  }
  .sheet-filter.set :global(.sel-pill) {
    border-color: var(--primary);
    color: var(--primary);
  }
  .apply { flex: 1; }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--cover-min, 150px), 1fr));
    gap: 4px;
    padding: 0 20px 20px;
  }
  .loading {
    display: grid;
    place-items: center;
    padding: 32px;
  }
  .error-text {
    max-width: 640px;
    word-break: break-word;
  }
  .sentinel {
    height: 1px;
  }
</style>
