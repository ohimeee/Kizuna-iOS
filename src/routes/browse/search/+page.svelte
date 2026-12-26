<script lang="ts">
  import { goBack } from "$lib/androidBack";
  // Global search: one query sent to every installed source of a kind (novels or manga), results
  // in a row per source, like Mihon. Sources with results come first; ones without collapse into
  // a line at the bottom. A new search drops the old one's late answers.
  // With ?migrate=<id> it picks where a library title moves to (Mihon's Migrate): the title's own
  // source is left out, and tapping a result asks what to bring over instead of opening it.
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
  import { onMount, tick, untrack } from "svelte";
  import { api, errorText, type BrowseItem, type NovelView } from "$lib/api";
  import Dialog from "$lib/components/Dialog.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import CoverCard from "$lib/components/CoverCard.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { sources } from "$lib/sources.svelte";
  import { settings } from "$lib/settings.svelte";
  import { mangaApi, mangaCover, mangaSourceFilter, type CachedSource } from "$lib/manga";
  import { hasMihon, isAndroid, isIOS } from "$lib/platform";
  import { splitPinned } from "$lib/pins";
  import { log } from "$lib/applog";

  /** At most this many sources are searched at once (some sites are slow; Mihon runs 5). Each
   * source's results show as soon as it answers. Android goes wider (beat-Mihon work). */
  const PARALLEL = isAndroid ? 8 : 5;

  type Row = { id: string; name: string; lang: string; state: "waiting" | "loading" | "done" | "error"; items: BrowseItem[]; error?: string };

  let kind = $state<"novels" | "manga">(page.url.searchParams.get("kind") === "manga" ? "manga" : "novels");
  let query = $state(page.url.searchParams.get("q") ?? "");
  let searched = $state("");
  let rows = $state<Row[]>([]);
  let cached = $state<Record<string, CachedSource>>({});
  let generation = 0;
  let input: HTMLInputElement | undefined = $state();
  // A site link (shared from a browser, or pasted) opens its title through the source on that site
  // instead of searching for the link's text.
  let link = $state<{ host: string; state: "opening" | "none" | "error"; error?: string } | null>(null);
  const linkHost = (q: string) => {
    if (!/^https?:\/\/\S+$/i.test(q)) return null;
    try {
      return new URL(q).hostname.replace(/^www\./, "");
    } catch {
      return null;
    }
  };

  // ---- migrate mode ----
  const migrateId = Number(page.url.searchParams.get("migrate")) || null;
  let from = $state<NovelView | null>(null);
  let pick = $state<{ row: Row; item: BrowseItem } | null>(null);
  let pickOpen = $state(false);
  let migrating = $state(false);
  let optChapters = $state(true);
  let optCategories = $state(true);
  let optDeleteDownloads = $state(false);

  async function startMigrate(row: Row, item: BrowseItem) {
    pick = { row, item };
    pickOpen = true;
  }

  async function doMigrate(removeOld: boolean) {
    if (!pick || !from || migrating) return;
    migrating = true;
    const to = pick.item.id;
    const oldId = from.novel.id;
    try {
      const r = await api.novelMigrate(oldId, to, {
        chapters: optChapters,
        categories: optCategories,
        removeOld,
        deleteDownloads: removeOld && optDeleteDownloads,
      });
      // Per-title settings follow the title.
      const v = settings.values;
      if (v.mangaModeBySeries[oldId]) settings.set("mangaModeBySeries", { ...v.mangaModeBySeries, [to]: v.mangaModeBySeries[oldId] });
      const groups = v.excludedScanlators[String(oldId)];
      if (groups?.length) settings.set("excludedScanlators", { ...v.excludedScanlators, [String(to)]: groups });
      toast(`${removeOld ? "Migrated" : "Copied"} to ${pick.row.name}${optChapters ? ` · ${r.read} chapter${r.read === 1 ? "" : "s"} marked read` : ""}`);
      pickOpen = false;
      goto(`/novel/${to}`, { replaceState: true });
    } catch (e) {
      toast(`Couldn't migrate: ${errorText(e)}`);
    } finally {
      migrating = false;
    }
  }

  onMount(async () => {
    if (migrateId) from = await api.novelGet(migrateId).catch(() => null);
    if (!sources.loaded) await sources.refresh();
    if (hasMihon) cached = await mangaApi.sourcesCached().catch(() => ({}));
    // Opened without a kind (text shared from another app): search manga when that's all there is.
    if (!page.url.searchParams.get("kind") && targets().length === 0) {
      kind = "manga";
      await tick(); // let the kind effect pass first (nothing searched yet), then search once
    }
    if (query.trim()) run();
    else input?.focus();
  });

  /** The sources one search goes to, A-Z within the kind; pinned ones first (searched first and
   * listed first, like Mihon), except on iOS. */
  function targets(): { id: string; name: string; lang: string }[] {
    if (isIOS) return allTargets();
    const { pinned, rest } = splitPinned(allTargets(), settings.values.pinnedSources);
    return [...pinned, ...rest];
  }

  function allTargets(): { id: string; name: string; lang: string }[] {
    const byName = (a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
    const own = from?.novel.sourceId;
    if (kind === "manga" && hasMihon) {
      const shown = mangaSourceFilter(cached, settings.values.mangaLanguages);
      return Object.entries(cached)
        .filter(([id, s]) => shown(s) && id !== own)
        .map(([id, s]) => ({ id, name: s.name, lang: s.lang }))
        .sort(byName);
    }
    const want = kind === "manga" ? "manga" : "novel";
    return sources.valid.filter((s) => (s.kind ?? "novel") === want && s.id !== own).map((s) => ({ id: s.id, name: s.name, lang: s.lang })).sort(byName);
  }

  async function searchOne(row: Row, q: string, gen: number) {
    row.state = "loading";
    try {
      const res =
        kind === "manga" && hasMihon
          ? await mangaApi.browse(row.id, "search", 1, q)
          : await api.sourceBrowse(row.id, { kind: "search", query: q, filters: {} }, 1);
      if (gen !== generation) return;
      row.items = res.novels;
      row.state = "done";
    } catch (e) {
      if (gen !== generation) return;
      row.error = errorText(e);
      row.state = "error";
    }
  }

  async function run() {
    const q = query.trim();
    if (!q) return;
    const gen = ++generation;
    searched = q;
    link = null;
    const host = migrateId ? null : linkHost(q);
    if (host) {
      rows = [];
      link = { host, state: "opening" };
      try {
        const id = await api.openUrl(q);
        if (gen !== generation) return;
        if (id != null) {
          goto(`/novel/${id}`, { replaceState: true });
          return;
        }
        link = { host, state: "none" };
      } catch (e) {
        if (gen !== generation) return;
        link = { host, state: "error", error: errorText(e) };
      }
      return;
    }
    rows = targets().map((t) => ({ ...t, state: "waiting", items: [] }));
    // Keep the URL in step, so going back to this page shows the same search.
    goto(`?kind=${kind}&q=${encodeURIComponent(q)}${migrateId ? `&migrate=${migrateId}` : ""}`, { replaceState: true, keepFocus: true, noScroll: true });
    let next = 0;
    // Timing for the log (with Verbose logging on): first source with results, and all done.
    const t0 = performance.now();
    let first = 0;
    const worker = async () => {
      while (gen === generation && next < rows.length) {
        const row = rows[next++];
        await searchOne(row, q, gen);
        if (!first && row.items.length) first = performance.now() - t0;
      }
    };
    await Promise.all(Array.from({ length: PARALLEL }, worker));
    if (gen === generation && rows.length) {
      const failed = rows.filter((r) => r.state === "error").length;
      log("info", `global search (${kind}): ${rows.length} sources, first results in ${Math.round(first)} ms, all in ${Math.round(performance.now() - t0)} ms, ${failed} failed`);
    }
  }

  function submit(e: Event) {
    e.preventDefault();
    input?.blur(); // closes the phone keyboard
    run();
  }

  // A new ?q= from outside (more text shared while this page is open) starts that search.
  $effect(() => {
    const q = page.url.searchParams.get("q") ?? "";
    untrack(() => {
      if (q && searched && q !== searched) {
        query = q;
        run();
      }
    });
  });

  // Switching Novels/Manga searches the other kind with the same words.
  $effect(() => {
    void kind;
    untrack(() => {
      if (searched) run();
    });
  });

  const withResults = $derived(rows.filter((r) => r.state === "done" && r.items.length > 0));
  const pending = $derived(rows.filter((r) => r.state === "waiting" || r.state === "loading"));
  const empty = $derived(rows.filter((r) => (r.state === "done" && r.items.length === 0) || r.state === "error"));
  const moreHref = (r: Row) =>
    (kind === "manga" && hasMihon ? `/browse/manga/${r.id}` : `/browse/${r.id}`) + `?q=${encodeURIComponent(searched)}`;
  const cover = (r: Row, n: BrowseItem) => (kind === "manga" && hasMihon ? mangaCover(r.id, n.cover) : n.cover);
</script>

<div class="screen">
  <header class="top-bar">
    <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
    <form class="search-form" onsubmit={submit}>
      <input bind:this={input} class="text-field search" type="search" enterkeyhint="search" placeholder={migrateId ? "Search for the new source" : "Search all sources"} bind:value={query} />
    </form>
  </header>
  {#if migrateId}
    <div class="migrate-banner body-medium">
      <Icon name="sync" size={18} />
      <span>Migrating <b>{from?.novel.title ?? "…"}</b>{from?.sourceName ? ` from ${from.sourceName}` : ""}. Pick where it moves to.</span>
    </div>
  {/if}
  <div class="kinds">
    {#if !migrateId}
      <button class="chip" class:selected={kind === "novels"} onclick={() => (kind = "novels")}><Icon name="menu_book" size={16} />Novels</button>
      <button class="chip" class:selected={kind === "manga"} onclick={() => (kind = "manga")}><Icon name="auto_stories" size={16} />Manga</button>
    {/if}
    {#if rows.length}
      <span class="progress body-small muted">{rows.length - pending.length} / {rows.length} sources</span>
    {/if}
  </div>

  <div class="scroll">
    {#if link?.state === "opening"}
      <div class="empty"><div class="spinner"></div><div class="body-large">Opening the link on {link.host}…</div></div>
    {:else if link}
      <div class="empty">
        <div class="face">(・o・;)</div>
        {#if link.state === "none"}
          <div class="body-large">No installed source is on {link.host}</div>
          <a class="btn tonal" href="/browse?kind={kind}"><Icon name="extension" size={18} />Get sources</a>
        {:else}
          <div class="body-large">Couldn't open this link</div>
          <div class="body-small muted link-error">{link.error}</div>
          <button class="btn tonal" onclick={run}><Icon name="refresh" size={18} />Try again</button>
        {/if}
      </div>
    {:else if !searched}
      <div class="empty"><Icon name="travel_explore" size={48} /><div class="body-large">Search every installed source at once</div></div>
    {:else if rows.length === 0}
      <div class="empty">
        <div class="face">(・o・;)</div>
        <div class="body-large">No {kind === "manga" ? "manga" : "novel"} sources installed</div>
        <a class="btn tonal" href="/browse?kind={kind}"><Icon name="extension" size={18} />Get sources</a>
      </div>
    {:else}
      {#each withResults as r (r.id)}
        <section>
          <a class="src" href={moreHref(r)}>
            <span class="title-small">{r.name}</span>
            <span class="label-small muted">{r.lang.toUpperCase()}</span>
            <span class="spacer"></span>
            <Icon name="chevron_right" />
          </a>
          <div class="strip">
            {#each r.items as n (n.url)}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div
                class="cell"
                onclickcapture={(e) => {
                  if (!migrateId) return;
                  e.preventDefault();
                  e.stopPropagation();
                  startMigrate(r, n);
                }}
              ><CoverCard href="/novel/{n.id}" title={n.title} cover={cover(r, n)} inLibrary={n.favorite} /></div>
            {/each}
          </div>
        </section>
      {/each}
      {#each pending as r (r.id)}
        <section>
          <div class="src"><span class="title-small">{r.name}</span><span class="label-small muted">{r.lang.toUpperCase()}</span></div>
          <div class="strip loading"><div class="spinner small"></div></div>
        </section>
      {/each}
      {#if empty.length}
        <div class="none body-small muted">
          No results in {empty.map((r) => (r.state === "error" ? `${r.name} (failed)` : r.name)).join(", ")}
        </div>
      {/if}
    {/if}
  </div>
</div>

<Dialog bind:open={pickOpen} title="Migrate to {pick?.row.name ?? ''}?">
  {#if pick && from}
    <p class="pick-line"><b>{from.novel.title}</b> → <b>{pick.item.title}</b></p>
    <label class="opt"><input type="checkbox" bind:checked={optChapters} /> Read chapters, bookmarks and history</label>
    <label class="opt"><input type="checkbox" bind:checked={optCategories} /> Categories</label>
    {#if from.downloaded.length}
      <label class="opt"><input type="checkbox" bind:checked={optDeleteDownloads} /> Delete the old downloads ({from.downloaded.length}) when migrating</label>
    {/if}
    <p class="body-small muted">Migrate takes the old entry out of your library; Copy keeps both.</p>
  {/if}
  {#snippet actions()}
    <button class="btn text" disabled={migrating} onclick={() => pick && goto(`/novel/${pick.item.id}`)}>View</button>
    <span style="flex: 1"></span>
    <button class="btn text" disabled={migrating} onclick={() => doMigrate(false)}>Copy</button>
    <button class="btn" disabled={migrating} onclick={() => doMigrate(true)}>
      {#if migrating}<span class="spinner tiny"></span>{/if}Migrate
    </button>
  {/snippet}
</Dialog>

<style>
  .migrate-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 16px 8px;
    padding: 8px 12px;
    border-radius: var(--radius-m);
    background: var(--secondary-container);
    color: var(--on-secondary-container);
    flex: none;
  }
  .pick-line { margin: 0 0 12px; }
  .opt { display: flex; align-items: center; gap: 10px; padding: 6px 0; }
  .spinner.tiny { width: 14px; height: 14px; border-width: 2px; margin-right: 6px; }
  .search-form { flex: 1; display: flex; }
  .search { flex: 1; width: auto; }
  .kinds { display: flex; align-items: center; gap: 8px; padding: 0 16px 8px; flex: none; }
  .progress { margin-left: auto; }
  section { padding: 4px 0 8px; }
  .src {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px 4px 20px;
    color: var(--on-surface);
  }
  .spacer { flex: 1; }
  .strip {
    display: flex;
    gap: 2px;
    overflow-x: auto;
    padding: 0 14px;
    scrollbar-width: none;
    overscroll-behavior-x: contain;
  }
  .strip::-webkit-scrollbar { display: none; }
  .cell { flex: none; width: 112px; }
  .strip.loading { height: 60px; align-items: center; padding-left: 20px; }
  .spinner.small { width: 22px; height: 22px; border-width: 3px; }
  .none { padding: 12px 20px 24px; }
  .link-error { max-width: 320px; text-align: center; overflow-wrap: anywhere; }
  .empty :global(.icon) { color: var(--on-surface-variant); }
</style>
