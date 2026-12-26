<script module lang="ts">
  // The side used last, so Back from a source (or the Browse tab) doesn't return to Novels.
  let lastKind: "novels" | "manga" = "novels";
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { api, errorText, type IndexEntry } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import SourceIcon from "$lib/components/SourceIcon.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { sources } from "$lib/sources.svelte";
  import MangaBrowse from "$lib/components/MangaBrowse.svelte";
  import { page } from "$app/state";
  import type { Snapshot } from "./$types";
  import { hasMihon, isMobile } from "$lib/platform";
  import { settings } from "$lib/settings.svelte";
  import MissingSources from "$lib/components/MissingSources.svelte";
  import { isPinned, splitPinned, togglePin } from "$lib/pins";

  // Novels and manga are separate lists. The Manga side of Desktop and Android is Mihon extensions
  // (MangaBrowse); iOS can't run those, so there Manga lists the JS manga sources the same way
  // Novels lists the novel ones.
  let kind = $state<"novels" | "manga">(page.url.searchParams.get("kind") === "manga" ? "manga" : lastKind);
  $effect(() => {
    lastKind = kind;
  });
  // Back: over a ?kind= still in the address from a link followed earlier.
  export const snapshot: Snapshot<"novels" | "manga"> = {
    capture: () => kind,
    restore: (k) => (kind = k),
  };
  // A link that names a kind (an "Add repo" deep link) switches to it, also when Browse is open.
  $effect(() => {
    const k = page.url.searchParams.get("kind");
    if (k === "manga" || k === "novels") kind = k;
  });
  const sourceKind = $derived(kind === "manga" ? "manga" : "novel");

  let tab = $state<"sources" | "extensions">("sources");
  let filter = $state("");

  let index = $state<IndexEntry[] | null>(null);
  let indexError = $state<string | null>(null);
  let busy = $state<Record<string, boolean>>({});

  onMount(() => {
    sources.refresh();
  });

  $effect(() => {
    if (tab === "extensions" && index === null && indexError === null) loadIndex();
  });

  async function loadIndex() {
    indexError = null;
    try {
      index = await api.sourcesIndex();
    } catch (e) {
      indexError = errorText(e);
    }
  }

  const installedVersion = (pluginId: string) => sources.valid.find((s) => s.pluginId === pluginId)?.version;

  /** Semver-ish compare: is `a` newer than `b`? */
  function newer(a: string, b: string): boolean {
    const pa = a.split(".").map(Number), pb = b.split(".").map(Number);
    for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
      const d = (pa[i] ?? 0) - (pb[i] ?? 0);
      if (d) return d > 0;
    }
    return false;
  }

  async function install(entry: IndexEntry) {
    busy[entry.id] = true;
    try {
      const info = await api.sourceInstall(entry);
      await sources.refresh();
      toast(`Installed ${info.name} ${info.version}`);
    } catch (e) {
      toast(`Couldn't install ${entry.name}: ${errorText(e)}`, undefined, 8000);
    } finally {
      busy[entry.id] = false;
    }
  }

  async function uninstall(pluginId: string, name: string) {
    const src = sources.valid.find((s) => s.pluginId === pluginId);
    if (!src) return;
    busy[pluginId] = true;
    try {
      await api.sourceUninstall(src.id);
      await sources.refresh();
      toast(`Removed ${name}`);
    } catch (e) {
      toast(errorText(e));
    } finally {
      busy[pluginId] = false;
    }
  }

  const q = $derived(filter.trim().toLowerCase());
  const ofKind = (k: string | undefined) => (k ?? "novel") === sourceKind;
  // Manga sources A-Z (there are dozens, in index order they're hard to find); novels keep the
  // index's own order, like Android.
  const byName = (a: { name?: string }, b: { name?: string }) =>
    (a.name ?? "").localeCompare(b.name ?? "", undefined, { sensitivity: "base", numeric: true });
  const az = <T extends { name?: string }>(list: T[]) => (sourceKind === "manga" ? [...list].sort(byName) : list);
  const shownSources = $derived(az(sources.valid.filter((s) => ofKind(s.kind) && (!q || s.name.toLowerCase().includes(q)))));
  // 18+ manga sources (same "Show 18+" setting as Desktop's manga extensions) stay listed once
  // installed, so they can still be updated or removed.
  const showNsfw = $derived(settings.values.mangaShowNsfw);
  const nsfwIds = $derived(new Set((index ?? []).filter((e) => e.nsfw).map((e) => e.id)));
  const shownIndex = $derived(az(
    (index ?? []).filter(
      (e) => ofKind(e.kind) && (!q || e.name.toLowerCase().includes(q)) && (showNsfw || !e.nsfw || installedVersion(e.id) !== undefined),
    ),
  ));
  /** Installed, but taken off the list since (the site shut down): without a row of their own there was
   *  no way to uninstall them. Not when the list has nothing of this kind: then it just didn't load. */
  const delisted = $derived.by(() => {
    const listed = (index ?? []).filter((e) => ofKind(e.kind));
    return listed.length ? shownSources.filter((s) => s.pluginId && !listed.some((e) => e.id === s.pluginId)) : [];
  });
  const hiddenNsfw = $derived((index ?? []).filter((e) => ofKind(e.kind) && e.nsfw && installedVersion(e.id) === undefined).length);
  const split = $derived(splitPinned(shownSources, settings.values.pinnedSources));
  const hasSources = $derived(sources.valid.some((s) => ofKind(s.kind)));
  const broken = $derived(sources.installed.filter((s) => s.error));
  const updates = $derived(
    (index ?? []).filter((e) => {
      if (!ofKind(e.kind)) return false;
      const v = installedVersion(e.id);
      return v !== undefined && newer(e.version, v);
    }),
  );
</script>

{#snippet sourceRow(s: (typeof shownSources)[number])}
            <li>
              <a class="row" href="/browse/{s.id}">
                <SourceIcon url={s.iconUrl} />
                <div class="text">
                  <div class="body-large">{s.name} {#if s.pluginId && nsfwIds.has(s.pluginId)}<span class="nsfw label-small">18+</span>{/if}</div>
                  <div class="body-small muted">{s.lang.toUpperCase()}</div>
                </div>
                <div class="actions">
                  <button
                    class="icon-btn pin"
                    class:on={isPinned(s.id)}
                    title={isPinned(s.id) ? "Unpin" : "Pin to the top"}
                    onclick={(e) => { e.preventDefault(); e.stopPropagation(); togglePin(s.id); }}
                  ><Icon name="keep" size={20} fill={isPinned(s.id)} /></button>
                  <button
                    class="btn text popular"
                    onclick={(e) => { e.preventDefault(); e.stopPropagation(); goto(`/browse/${s.id}?tab=popular`); }}
                  >Popular</button>
                  {#if s.supportsLatest}
                    <button
                      class="btn text"
                      onclick={(e) => { e.preventDefault(); e.stopPropagation(); goto(`/browse/${s.id}?tab=latest`); }}
                    >Latest</button>
                  {/if}
                </div>
              </a>
            </li>
{/snippet}

{#snippet kindSwitch()}
  <div class="seg">
    <button class:on={kind === "novels"} onclick={() => (kind = "novels")} aria-label="Novels"><Icon name="menu_book" size={18} /><span>Novels</span></button>
    <button class:on={kind === "manga"} onclick={() => (kind = "manga")} aria-label="Manga"><Icon name="auto_stories" size={18} /><span>Manga</span></button>
  </div>
{/snippet}

<div class="screen">
  <header class="top-bar browse-bar">
    <h1>Browse</h1>
    {#if !isMobile}{@render kindSwitch()}{/if}
    <input class="text-field search" placeholder="Search sources" bind:value={filter} />
    <button class="icon-btn" title="Search all sources" onclick={() => goto(`/browse/search?kind=${kind}${filter.trim() ? `&q=${encodeURIComponent(filter.trim())}` : ""}`)}>
      <Icon name="travel_explore" />
    </button>
  </header>

  {#if kind === "manga" && hasMihon}
    <MangaBrowse {filter} switcher={isMobile ? kindSwitch : undefined} />
  {:else}
  <div class="tabs">
    <button class:on={tab === "sources"} onclick={() => (tab = "sources")}>Sources</button>
    <button class:on={tab === "extensions"} onclick={() => (tab = "extensions")}>
      Extensions
      {#if updates.length}<span class="badge">{updates.length}</span>{/if}
    </button>
    {#if isMobile}{@render kindSwitch()}{/if}
  </div>

  <div class="scroll">
    {#if tab === "sources"}
      {#if sources.loaded}<MissingSources kind={sourceKind} installed={sources.installed} />{/if}
      {#if sources.loaded && !hasSources}
        <div class="empty">
          <div class="face">(・o・;)</div>
          <div class="body-large">No {kind === "manga" ? "manga" : "novel"} sources installed</div>
          <button class="btn tonal" onclick={() => (tab = "extensions")}><Icon name="extension" size={18} />Get sources</button>
        </div>
      {:else}
        {#if split.pinned.length}
          <h2 class="section label-large">Pinned</h2>
          <ul class="list">
            {#each split.pinned as s (s.id)}{@render sourceRow(s)}{/each}
          </ul>
          <h2 class="section label-large">All sources</h2>
        {/if}
        <ul class="list">
          {#each split.rest as s (s.id)}{@render sourceRow(s)}{/each}
        </ul>
      {/if}
      {#if broken.length}
        <h2 class="section label-large">Failed to load</h2>
        <ul class="list">
          {#each broken as b}
            <li class="row"><Icon name="error" /><div class="text"><div>{b.file}</div><div class="body-small muted">{b.error}</div></div></li>
          {/each}
        </ul>
      {/if}
    {:else if indexError}
      <div class="empty">
        <div class="face">(╥﹏╥)</div>
        <div>Couldn't load the source list: {indexError}</div>
        <button class="btn tonal" onclick={loadIndex}><Icon name="refresh" size={18} />Retry</button>
      </div>
    {:else if index === null}
      <div class="empty"><div class="spinner"></div></div>
    {:else}
      {#if hiddenNsfw || showNsfw}
        <label class="nsfw-toggle body-medium">
          <input type="checkbox" checked={showNsfw} onchange={(ev) => settings.set("mangaShowNsfw", (ev.target as HTMLInputElement).checked)} />
          Show 18+
          {#if !showNsfw}<span class="muted body-small">({hiddenNsfw} hidden)</span>{/if}
        </label>
      {/if}
      {#if delisted.length}
        <h2 class="section label-large">No longer available</h2>
        <p class="body-small muted gone">These sites shut down or stopped working. To keep following a title, open it and {isMobile ? "tap" : "click"} Migrate.</p>
        <ul class="list">
          {#each delisted as s (s.id)}
            <li class="row">
              <SourceIcon url={s.iconUrl} />
              <div class="text">
                <div class="body-large">{s.name}</div>
                <div class="body-small muted">{s.lang.toUpperCase()} · {s.version}</div>
              </div>
              {#if busy[s.pluginId]}
                <div class="spinner small"></div>
              {:else}
                <button class="icon-btn" title="Uninstall" onclick={() => uninstall(s.pluginId, s.name)}><Icon name="delete" /></button>
              {/if}
            </li>
          {/each}
        </ul>
        <h2 class="section label-large">All sources</h2>
      {/if}
      <ul class="list">
        {#each shownIndex as e (e.id)}
          {@const v = installedVersion(e.id)}
          {@const hasUpdate = v !== undefined && newer(e.version, v)}
          <li class="row">
            <SourceIcon url={e.iconUrl} />
            <div class="text">
              <div class="body-large">{e.name} {#if e.nsfw}<span class="nsfw label-small">18+</span>{/if}</div>
              <div class="body-small muted">
                {e.lang.toUpperCase()} · {v ? (hasUpdate ? `${v} → ${e.version}` : v) : e.version}
              </div>
            </div>
            {#if busy[e.id]}
              <div class="spinner small"></div>
            {:else if v === undefined}
              <button class="btn tonal" onclick={() => install(e)}><Icon name="download" size={18} />Install</button>
            {:else}
              {#if hasUpdate}<button class="btn" onclick={() => install(e)}>Update</button>{/if}
              <button class="icon-btn" title="Uninstall" onclick={() => uninstall(e.id, e.name)}><Icon name="delete" /></button>
            {/if}
          </li>
        {/each}
      </ul>
      {#if kind === "novels" && !isMobile}
        <p class="body-small muted note">Royal Road and Webnovel are behind a Cloudflare check that the desktop app can't pass yet.</p>
      {/if}
    {/if}
  </div>
  {/if}
</div>

<style>
  .gone { margin: 0; padding: 0 24px 4px; }
  .search {
    width: min(320px, 40vw);
  }
  .seg { display: flex; border: 1px solid var(--outline); border-radius: 20px; overflow: hidden; margin-right: 8px; }
  .seg button { display: flex; align-items: center; gap: 6px; height: 36px; padding: 0 14px; border: none; background: none; color: var(--on-surface-variant); font-weight: 500; }
  .seg button + button { border-left: 1px solid var(--outline); }
  /* :global(.tabs): MangaBrowse renders this switch in its own tab row. */
  :global(.tabs) .seg { align-self: center; margin: 0 0 0 auto; }
  .seg button.on { background: var(--secondary-container); color: var(--on-secondary-container); }
  .tabs {
    display: flex;
    gap: 8px;
    padding: 0 24px;
    border-bottom: 1px solid var(--outline-variant);
    flex: none;
  }
  .tabs > button {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 48px;
    padding: 0 16px;
    border: none;
    background: none;
    color: var(--on-surface-variant);
    font-weight: 500;
    border-bottom: 3px solid transparent;
  }
  .tabs > button.on {
    color: var(--primary);
    border-bottom-color: var(--primary);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 8px 12px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 10px 12px;
    border-radius: var(--radius-m);
  }
  a.row:hover {
    background: color-mix(in srgb, var(--on-surface) 6%, transparent);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .pin { color: var(--on-surface-variant); }
  .pin.on { color: var(--primary); }
  .actions {
    display: flex;
    flex: none;
    gap: 4px;
  }
  .actions .btn {
    flex: none;
    width: auto;
  }
  /* Phones: the Novels/Manga switch is a compact pill at the right end of the tabs row. */
  @media (max-width: 600px) {
    .browse-bar .search { flex: 1; width: auto; min-width: 0; }
    .tabs { padding: 0 12px 0 8px; align-items: center; }
    .tabs { gap: 0; }
    .tabs > button { padding: 0 10px; gap: 6px; }
    :global(.tabs) .seg button { height: 32px; padding: 0 10px; font-size: 13px; }
    :global(.tabs) .seg :global(.icon) { display: none; }
  }
  @media (max-width: 360px) {
    :global(.tabs) .seg button span { display: none; }
  }
  /* Phones: like Android, the row itself opens Popular and only "Latest" stays as a button. */
  @media (max-width: 600px) {
    .row { gap: 12px; }
    .actions .popular { display: none; }
    .text .body-large { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  }
  .nsfw-toggle { display: flex; align-items: center; gap: 8px; padding: 12px 24px 0; color: var(--on-surface-variant); }
  .nsfw-toggle input { width: 18px; height: 18px; accent-color: var(--primary); margin: 0; }
  .nsfw { display: inline-block; padding: 0 6px; border-radius: 6px; vertical-align: 2px; background: var(--error-container); color: var(--on-error-container); }
  .section {
    margin: 16px 24px 0;
    color: var(--error);
  }
  .note {
    padding: 0 24px 24px;
  }
  .spinner.small {
    width: 24px;
    height: 24px;
    border-width: 3px;
    margin: 0 16px;
  }
</style>
