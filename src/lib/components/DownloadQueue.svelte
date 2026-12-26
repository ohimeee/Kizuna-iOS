<script lang="ts">
  // Android's download queue: one row per title. Drag a row by its handle to change what downloads
  // first, tap it for its chapters, hold it to select titles and delete them.
  import { tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { goBack } from "$lib/androidBack";
  import { api } from "$lib/api";
  import { downloads } from "$lib/downloads.svelte";
  import * as haptics from "$lib/haptics";
  import { longpress } from "$lib/longpress";
  import { groupQueue, moveGroup, type QueueGroup } from "$lib/queueOrder";
  import Icon from "./Icon.svelte";

  let { size }: { size: string | null } = $props();

  const groups = $derived(groupQueue(downloads.active, downloads.queue));
  const open = new SvelteSet<number>();
  const selected = new SvelteSet<number>();
  // A title that finished meanwhile isn't selected any more.
  const picked = $derived(groups.filter((g) => selected.has(g.novelId)));
  const selecting = $derived(picked.length > 0);

  const idsOf = (g: QueueGroup) => [...g.active, ...g.queued].map((q) => q.chapterId);
  const plural = (n: number) => `${n} chapter${n === 1 ? "" : "s"}`;
  function status(g: QueueGroup): string {
    const left = plural(g.active.length + g.queued.length);
    const a = g.active[0];
    if (!a) return left;
    const p = downloads.progress[a.chapterId];
    return `${left} · ${a.chapterName}${p ? ` ${Math.round(p * 100)}%` : ""}`;
  }

  const toggle = (set: SvelteSet<number>, id: number) => void (set.delete(id) || set.add(id));
  function tap(g: QueueGroup) {
    toggle(selecting ? selected : open, g.novelId);
  }
  function hold(g: QueueGroup) {
    haptics.impact("medium");
    toggle(selected, g.novelId);
  }
  async function cancel(ids: number[]) {
    selected.clear();
    await api.downloadsCancel(ids);
    await downloads.refresh();
  }
  async function togglePause() {
    await api.downloadsSetPaused(!downloads.paused);
    await downloads.refresh();
  }

  async function move(list: QueueGroup[], from: number, to: number) {
    if (from === to) return;
    const order = moveGroup(list, from, to);
    const at = new Map(order.map((id, i) => [id, i]));
    downloads.queue = [...downloads.queue].sort((a, b) => (at.get(a.chapterId) ?? Infinity) - (at.get(b.chapterId) ?? Infinity));
    await api.downloadsReorder(order);
    await downloads.refresh();
  }

  // Dragging: the list is frozen and collapsed (every row the same height) until the finger lifts.
  let scroller = $state<HTMLElement>();
  let drag = $state<{ list: QueueGroup[]; from: number; to: number; dy: number; row: number } | null>(null);
  const shown = $derived(drag ? drag.list : groups);

  async function grab(e: PointerEvent, from: number) {
    if (drag || !scroller) return;
    e.preventDefault();
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const box = scroller;
    let y = e.clientY;
    let up = false;
    const onMove = (m: PointerEvent) => (y = m.clientY);
    const onUp = () => (up = true);
    handle.addEventListener("pointermove", onMove);
    for (const t of ["pointerup", "pointercancel"]) handle.addEventListener(t, onUp);
    open.clear();
    drag = { list: groups, from, to: from, dy: 0, row: 0 };
    await tick();
    const rows = [...box.querySelectorAll<HTMLElement>("[data-group]")];
    const top = rows[0].getBoundingClientRect().top + box.scrollTop;
    const row = rows.length > 1 ? rows[1].getBoundingClientRect().top - rows[0].getBoundingClientRect().top : rows[0].offsetHeight;
    haptics.impact("light");
    const frame = () => {
      if (!drag) return;
      const edge = box.getBoundingClientRect();
      if (y < edge.top + 48) box.scrollTop -= 8;
      else if (y > edge.bottom - 48) box.scrollTop += 8;
      // The row's middle follows the finger, inside the list.
      const at = Math.min(Math.max(y + box.scrollTop - top - row / 2, 0), row * (drag.list.length - 1));
      const to = Math.round(at / row);
      if (to !== drag.to) haptics.impact("light");
      drag = { ...drag, dy: at - from * row, to, row };
      if (!up) return void requestAnimationFrame(frame);
      handle.removeEventListener("pointermove", onMove);
      for (const t of ["pointerup", "pointercancel"]) handle.removeEventListener(t, onUp);
      const { list } = drag;
      drag = null;
      void move(list, from, to);
    };
    frame();
  }
  function shift(i: number): string | undefined {
    if (!drag) return;
    if (i === drag.from) return `translateY(${drag.dy}px)`;
    if (i > drag.from && i <= drag.to) return `translateY(${-drag.row}px)`;
    if (i < drag.from && i >= drag.to) return `translateY(${drag.row}px)`;
  }
  function key(e: KeyboardEvent, i: number) {
    const to = e.key === "ArrowUp" ? i - 1 : e.key === "ArrowDown" ? i + 1 : -1;
    if (to < 0 || to >= groups.length) return;
    e.preventDefault();
    void move(groups, i, to);
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && selected.clear()} />

<div class="screen" data-selecting={selecting || undefined}>
  <header class="top-bar">
    {#if selecting}
      <button class="icon-btn" title="Clear selection" onclick={() => selected.clear()}><Icon name="close" /></button>
      <h1>{picked.length} selected</h1>
      <span class="space"></span>
      <button class="icon-btn" title="Select all" onclick={() => groups.forEach((g) => selected.add(g.novelId))}><Icon name="select_all" /></button>
      <button class="icon-btn" title="Delete from the queue" onclick={() => cancel(picked.flatMap(idsOf))}><Icon name="delete" /></button>
    {:else}
      <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
      <h1>Download queue</h1>
      <span class="space"></span>
      {#if size}<span class="body-small muted size">{size}</span>{/if}
      <button class="icon-btn" title="Cancel all" disabled={!groups.length} onclick={() => cancel(groups.flatMap(idsOf))}><Icon name="delete" /></button>
    {/if}
  </header>
  <div class="scroll" bind:this={scroller}>
    {#if !groups.length}
      <div class="empty"><div class="face">(・ω・)</div><div>No downloads</div></div>
    {:else}
      {#if downloads.paused}<p class="body-small muted note">Paused</p>
      {:else if downloads.waitingWifi}<p class="body-small muted note">Waiting for Wi-Fi (Download only on Wi-Fi is on)</p>
      {:else if groups.length > 1}<p class="body-small muted note">The title on top downloads first. Drag to change the order.</p>{/if}
      <ul>
        {#each shown as g, i (g.novelId)}
          <li data-group class:sel={selected.has(g.novelId)} class:lifted={drag?.from === i} class:sliding={drag && drag.from !== i} style:transform={shift(i)}>
            <div class="head">
              <button class="title" aria-expanded={open.has(g.novelId)} use:longpress={() => hold(g)} onclick={() => tap(g)}>
                {#if selected.has(g.novelId)}<Icon name="check_circle" fill />
                {:else if g.active.length && !downloads.paused}<span class="mini-spin"></span>
                {:else}<Icon name={open.has(g.novelId) ? "keyboard_arrow_up" : "keyboard_arrow_down"} />{/if}
                <span class="text">
                  <span class="body-large ellipsis">{g.title}</span>
                  <span class="body-small muted ellipsis">{status(g)}</span>
                </span>
              </button>
              {#if !selecting && groups.length > 1}
                <button class="icon-btn handle" title="Drag to reorder" aria-label="Reorder {g.title}" onpointerdown={(e) => grab(e, i)} onkeydown={(e) => key(e, i)}><Icon name="drag_handle" /></button>
              {/if}
            </div>
            {#if open.has(g.novelId) && !drag}
              <ul class="chapters">
                {#each [...g.active, ...g.queued] as q (q.chapterId)}
                  {@const p = downloads.progress[q.chapterId]}
                  <li>
                    <span class="text body-medium ellipsis">{q.chapterName}</span>
                    {#if downloads.status[q.chapterId] === "downloading"}<span class="body-small now">{p ? `${Math.round(p * 100)}%` : "Downloading"}</span>{/if}
                    <button class="icon-btn" title="Cancel {q.chapterName}" onclick={() => cancel([q.chapterId])}><Icon name="close" size={20} /></button>
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
  {#if groups.length && !selecting}
    <button class="pause" title={downloads.paused ? "Resume" : "Pause"} aria-label={downloads.paused ? "Resume downloads" : "Pause downloads"} onclick={togglePause}>
      <Icon name={downloads.paused ? "play_arrow" : "pause"} fill />
    </button>
  {/if}
</div>

<style>
  .screen { position: relative; }
  .pause { position: absolute; z-index: 3; right: 16px; bottom: 16px; display: grid; place-items: center; width: 56px; height: 56px; padding: 0; border: none; border-radius: 16px; background: var(--primary-container); color: var(--on-primary-container); box-shadow: 0 3px 8px rgb(0 0 0 / 0.3); }
  .pause:active { filter: brightness(1.1); }
  /* The last title can scroll clear of the button. */
  .scroll { padding-bottom: 80px; }
  .space { flex: 1; }
  .size { white-space: nowrap; }
  .note { margin: 0; padding: 4px 24px 8px; }
  ul { list-style: none; margin: 0; padding: 0 12px 16px; }
  [data-group] { position: relative; margin-bottom: 8px; border-radius: var(--radius-l); background: var(--surface-container-low); color: var(--on-surface); }
  .sel { background: var(--secondary-container); color: var(--on-secondary-container); }
  .lifted { z-index: 2; background: var(--surface-container-highest); box-shadow: 0 4px 12px rgb(0 0 0 / 0.3); }
  .sliding { transition: transform 160ms var(--ease); }
  .head { display: flex; align-items: center; padding-right: 4px; }
  .title { flex: 1; min-width: 0; display: flex; align-items: center; gap: 16px; min-height: 64px; padding: 8px 8px 8px 16px; border: none; border-radius: inherit; background: none; color: inherit; font: inherit; text-align: left; }
  .text { flex: 1; min-width: 0; }
  .title .text { display: flex; flex-direction: column; gap: 2px; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .handle { touch-action: none; color: var(--on-surface-variant); }
  .chapters { padding: 0 4px 8px 56px; }
  .chapters li { display: flex; align-items: center; gap: 8px; min-height: 44px; }
  .now { flex: none; color: var(--primary); }
  .mini-spin { flex: none; width: 20px; height: 20px; margin: 0 2px; box-sizing: border-box; border: 2px solid var(--outline-variant); border-top-color: var(--primary); border-radius: 50%; animation: spin 0.9s linear infinite; }
</style>
