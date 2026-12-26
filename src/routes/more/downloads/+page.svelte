<script lang="ts">
  import { goBack } from "$lib/androidBack";
  import { isAndroid, isMobile } from "$lib/platform";
  import DownloadQueue from "$lib/components/DownloadQueue.svelte";
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import { downloads } from "$lib/downloads.svelte";
  import { downloadLocation } from "$lib/downloadLocation.svelte";
  import Dialog from "$lib/components/Dialog.svelte";
  import { bySeries, moveSeriesToTop, moveToBottom, moveToTop, reversed } from "$lib/queueOrder";
  import type { QueueItem } from "$lib/api";

  let size = $state<number | null>(null);
  onMount(async () => {
    await downloads.refresh();
    size = await api.downloadsSize();
  });
  $effect(() => {
    downloads.lastDone;
    api.downloadsSize().then((s) => (size = s));
  });

  function fmtSize(b: number) {
    if (b < 1024) return `${b} B`;
    if (b < 1024 ** 2) return `${(b / 1024).toFixed(0)} KB`;
    return `${(b / 1024 ** 2).toFixed(1)} MB`;
  }

  /** The queued chapter whose actions are open (tap a row), and the sort sheet. */
  let picked = $state<QueueItem | null>(null);
  let pickedOpen = $state(false);
  let sortOpen = $state(false);
  async function reorder(order: number[]) {
    pickedOpen = false;
    sortOpen = false;
    await api.downloadsReorder(order);
    await downloads.refresh();
  }
  function pick(q: QueueItem) {
    picked = q;
    pickedOpen = true;
  }

  async function togglePause() {
    await api.downloadsSetPaused(!downloads.paused);
    await downloads.refresh();
  }
</script>

{#if isAndroid}
<DownloadQueue size={size === null ? null : fmtSize(size)} />
{:else}
<div class="screen">
  <header class="top-bar">
    <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
    <h1>Download queue</h1>
    {#if size !== null}<span class="body-small muted size">{fmtSize(size)}{isMobile ? "" : " on disk"}</span>{/if}
    {#if !isMobile}
      <button class="icon-btn" title="Open downloads folder" onclick={() => downloadLocation.openFolder()}><Icon name="folder" /></button>
    {/if}
    <button class="icon-btn" title={downloads.paused ? "Resume" : "Pause"} disabled={!downloads.count} onclick={togglePause}>
      <Icon name={downloads.paused ? "play_arrow" : "schedule"} />
    </button>
    {#if downloads.queue.length > 1}<button class="icon-btn" title="Reorder" onclick={() => (sortOpen = true)}><Icon name="sort" /></button>{/if}
    <button class="icon-btn" title="Cancel all" disabled={!downloads.queue.length} onclick={() => api.downloadsClear()}><Icon name="delete" /></button>
  </header>
  <div class="scroll">
    {#if !downloads.count}
      <div class="empty"><div class="face">(・ω・)</div><div>No downloads</div></div>
    {:else}
      <ul>
        {#each downloads.active as a (a.chapterId)}
          <li class="active">
            <span class="mini-spin"></span>
            <div class="text">
              <div class="body-medium ellipsis">{a.chapterName}</div>
              <div class="body-small muted ellipsis">{a.novelTitle}</div>
            </div>
          </li>
        {/each}
        {#each downloads.queue as q (q.chapterId)}
          <li>
            <Icon name="schedule" size={20} />
            <button class="text pick" title="Reorder" onclick={() => pick(q)}>
              <div class="body-medium ellipsis">{q.chapterName}</div>
              <div class="body-small muted ellipsis">{q.novelTitle}</div>
            </button>
            <button class="icon-btn" title="Cancel" onclick={() => api.downloadsCancel([q.chapterId])}><Icon name="close" size={20} /></button>
          </li>
        {/each}
      </ul>
      {#if downloads.paused}<p class="body-small muted note">Paused</p>
      {:else if downloads.waitingWifi}<p class="body-small muted note">Waiting for Wi-Fi (Download only on Wi-Fi is on)</p>{/if}
    {/if}
  </div>
</div>
{/if}

<Dialog bind:open={pickedOpen} title={picked?.chapterName ?? ""}>
  {#if picked}
    {@const id = picked.chapterId}
    <div class="choices">
      <button class="choice" onclick={() => reorder(moveToTop(downloads.queue, id))}><Icon name="vertical_align_top" />Move to top</button>
      <button class="choice" onclick={() => reorder(moveToBottom(downloads.queue, id))}><Icon name="vertical_align_bottom" />Move to bottom</button>
      <button class="choice" onclick={() => reorder(moveSeriesToTop(downloads.queue, id))}><Icon name="playlist_play" />Move this series to the top</button>
      <button class="choice" onclick={() => { pickedOpen = false; api.downloadsCancel([id]); }}><Icon name="close" />Cancel download</button>
    </div>
  {/if}
</Dialog>

<Dialog bind:open={sortOpen} title="Reorder queue">
  <div class="choices">
    <button class="choice" onclick={() => reorder(bySeries(downloads.queue))}><Icon name="sort_by_alpha" />Group by series (A-Z)</button>
    <button class="choice" onclick={() => reorder(reversed(downloads.queue))}><Icon name="swap_vert" />Reverse order</button>
  </div>
</Dialog>

<style>
  .pick { border: none; background: none; padding: 0; text-align: left; font: inherit; cursor: pointer; }
  .choices { display: flex; flex-direction: column; margin: 0 -8px; }
  .choice { display: flex; align-items: center; gap: 16px; min-height: 48px; padding: 0 8px; border: none; border-radius: var(--radius-m); background: none; color: var(--on-surface); font: inherit; text-align: left; }
  .choice:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .size { white-space: nowrap; }
  ul { list-style: none; margin: 0; padding: 8px 16px; }
  li { display: flex; align-items: center; gap: 16px; padding: 8px 12px; border-radius: var(--radius-m); color: var(--on-surface-variant); }
  li.active { background: var(--secondary-container); color: var(--on-secondary-container); }
  .text { flex: 1; min-width: 0; color: var(--on-surface); }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .note { padding: 0 28px; }
  .mini-spin { width: 20px; height: 20px; border: 2px solid var(--outline-variant); border-top-color: var(--primary); border-radius: 50%; animation: spin 0.9s linear infinite; }
</style>
