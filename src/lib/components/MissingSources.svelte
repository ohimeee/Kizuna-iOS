<script lang="ts">
  // Browse -> "Sources to install": see missingSources.svelte.ts. Novels and
  // Manga each list their own, with a link to the other when it still needs some too.
  import { untrack } from "svelte";
  import { goto } from "$app/navigation";
  import Icon from "./Icon.svelte";
  import SourceIcon from "./SourceIcon.svelte";
  import { hasMihon } from "$lib/platform";
  import { missingSources as store } from "$lib/missingSources.svelte";

  // `installed`: anything that changes when sources are installed or removed. `onchange`: after an
  // install here, so the list below can reload. `onextensions`: opens the manga Extensions tab.
  let { kind, installed, onchange, onextensions }: { kind: "novel" | "manga"; installed: unknown; onchange?: () => void; onextensions?: () => void } = $props();

  $effect(() => {
    void installed;
    untrack(() => store.refresh());
  });

  const FEW = 4;
  let all = $state(false);
  const mine = $derived(store.of(kind));
  const list = $derived(all ? mine : mine.slice(0, FEW));
  const other = $derived(kind === "novel" ? "manga" : "novel");
  const others = $derived(store.of(other).length);
  /** iPhone: a manga source from an Android backup can't be installed, only moved away from. */
  const lost = (k: string) => k === "manga" && !hasMihon;
  const openExtensions = () => (onextensions ? onextensions() : goto("/browse?kind=manga&tab=extensions"));

  /** A source restored before its name was kept shows as "Source <id>": the repo or source list
   *  that offers it knows the real name. */
  function nameOf(m: (typeof mine)[number]): string {
    if (!/^Source \d+$/.test(m.name)) return m.name;
    const offer = store.offers[m.id];
    if (offer?.type === "manga") return offer.entry.sources.find((s) => s.id === m.id)?.name ?? offer.entry.name;
    if (offer?.type === "novel") return offer.entry.name;
    return m.name;
  }

  async function install(m: (typeof mine)[number]) {
    await store.install(m);
    onchange?.();
  }
</script>

{#if mine.length || others}
  <section class="missing" aria-label="Sources to install">
    {#if mine.length}
    <h2 class="title-medium">{lost(kind) ? "Missing manga sources" : kind === "novel" ? "Novel sources to install" : "Manga sources to install"} <span class="count label-small">{mine.length}</span></h2>
    <p class="body-small muted">Titles in your library need these to open and update.</p>
    <ul>
      {#each list as m (m.id)}
        {@const offer = store.offers[m.id]}
        <li>
          <SourceIcon url={offer?.type === "novel" || offer?.type === "manga" ? offer.entry.iconUrl : null} />
          <div class="text">
            <div class="body-large name">{nameOf(m)}</div>
            <div class="body-small muted">
              {m.titles} title{m.titles === 1 ? "" : "s"}{#if offer?.type === "none"}<br />{m.kind === "manga" ? "Not in the repos you've added" : "No longer available"}{:else if offer?.type === "unavailable"}<br />Not available on iPhone. Open one of its titles and tap Migrate to move it to another source.{:else if offer?.type === "installed"}<br />Installed, but not loaded{:else if offer?.type === "unknown"}<br />Couldn't load the source list{/if}
            </div>
          </div>
          {#if store.busy[m.id] || (!offer && store.looking)}
            <div class="spinner small"></div>
          {:else if offer?.type === "novel" || offer?.type === "manga"}
            <button class="btn tonal" onclick={() => install(m)}>Install</button>
          {:else if offer?.type === "installed"}
            <button class="btn tonal" onclick={openExtensions}>Check</button>
          {:else if offer?.type === "none" && m.kind === "manga"}
            <button class="btn tonal" onclick={openExtensions}>Add repo</button>
          {:else if offer?.type === "unknown"}
            <button class="btn tonal" disabled={store.looking} onclick={() => store.refresh()}>Retry</button>
          {/if}
          <button class="icon-btn" title="Remove {nameOf(m)} from this list" aria-label="Remove {nameOf(m)} from this list" onclick={() => store.dismiss(m)}><Icon name="close" size={20} /></button>
        </li>
      {/each}
    </ul>
    {#if mine.length > FEW}
      <button class="btn text" onclick={() => (all = !all)}>{all ? "Show fewer" : `Show all ${mine.length}`}</button>
    {/if}
    {/if}
    {#if others}
      <a class="btn text other" href="/browse?kind={other === "novel" ? "novels" : "manga"}">{others} {lost(other) ? "missing " : ""}{other} source{others === 1 ? "" : "s"}{lost(other) ? "" : ` to install${mine.length ? " too" : ""}`}<Icon name="chevron_right" size={18} /></a>
    {/if}
  </section>
{/if}

<style>
  .missing { margin: 12px 16px 4px; padding: 16px 8px 8px 16px; border-radius: var(--radius-l, 16px); background: var(--surface-container); }
  h2 { display: flex; align-items: center; gap: 8px; margin: 0; }
  .count { min-width: 20px; padding: 2px 6px; border-radius: 10px; text-align: center; background: var(--primary); color: var(--on-primary); }
  p { margin: 4px 0 0; }
  ul { list-style: none; margin: 8px 0 0; padding: 0; }
  li { display: flex; align-items: center; gap: 12px; min-height: 56px; padding: 4px 0; }
  .text { flex: 1; min-width: 0; }
  .name { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .btn { flex: none; }
  .spinner.small { width: 24px; height: 24px; margin: 0 12px; border-width: 3px; }
</style>
