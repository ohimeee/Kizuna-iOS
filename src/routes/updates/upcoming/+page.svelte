<script lang="ts">
  // Upcoming (Mihon's): library titles that aren't completed, under the day their next chapter is
  // expected. Predicted from when past chapters came out (src-tauri/src/schedule.rs), or every so
  // many days when the title's own interval is set (its page → the hourglass button).
  import { onMount } from "svelte";
  import { api, errorText, type UpcomingItem } from "$lib/api";
  import { goBack } from "$lib/androidBack";
  import Icon from "$lib/components/Icon.svelte";
  import ListSkeleton from "$lib/components/ListSkeleton.svelte";
  import { coverSrc } from "$lib/manga";
  import { upcomingDay } from "$lib/format";

  let items = $state<UpcomingItem[]>([]);
  let loaded = $state(false);
  let error = $state("");

  onMount(async () => {
    try {
      items = await api.libraryUpcoming();
    } catch (e) {
      error = errorText(e);
    }
    loaded = true;
  });

  const groups = $derived.by(() => {
    const out: { day: string; items: UpcomingItem[] }[] = [];
    for (const it of items) {
      const day = upcomingDay(it.next);
      const last = out[out.length - 1];
      if (last && last.day === day) last.items.push(it);
      else out.push({ day, items: [it] });
    }
    return out;
  });

  const every = (d: number) => (d === 1 ? "Every day" : `Every ${d} days`);
</script>

<div class="screen">
  <header class="top-bar">
    <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
    <h1>Upcoming</h1>
  </header>
  <div class="scroll">
    {#if !loaded}
      <ListSkeleton />
    {:else if error}
      <div class="empty"><div class="face">(×_×)</div><div>{error}</div></div>
    {:else if items.length === 0}
      <div class="empty">
        <div class="face">(・_・)</div>
        <div class="body-large">Nothing expected</div>
        <div class="body-small">Titles in your library that are still coming out show up here, under the day their next chapter is likely.</div>
      </div>
    {:else}
      <p class="hint body-small">Predicted from when past chapters came out. A title's own schedule can be set from its page.</p>
      {#each groups as g (g.day)}
        <h2 class="day label-large">{g.day}</h2>
        <ul>
          {#each g.items as u (u.id)}
            <li>
              <a class="row" href="/novel/{u.id}">
                <div class="thumb">{#if u.cover}<img src={coverSrc(u.kind, u.sourceId, u.cover)} alt="" referrerpolicy="no-referrer" onerror={(e) => ((e.currentTarget as HTMLImageElement).style.visibility = "hidden")} />{/if}</div>
                <div class="text">
                  <div class="body-medium ellipsis">{u.title}</div>
                  <div class="body-small muted ellipsis">{#if u.custom}<Icon name="hourglass_empty" size={14} />{/if}{every(u.interval)}{u.custom ? " · set by you" : ""}</div>
                </div>
              </a>
            </li>
          {/each}
        </ul>
      {/each}
    {/if}
  </div>
</div>

<style>
  .hint { margin: 4px 24px 0; color: var(--on-surface-variant); }
  .day { margin: 16px 24px 4px; color: var(--on-surface-variant); }
  ul { list-style: none; margin: 0; padding: 0 12px; }
  li { display: flex; align-items: center; border-radius: var(--radius-m); }
  li:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .row { flex: 1; min-width: 0; display: flex; align-items: center; gap: 16px; padding: 8px 12px; }
  .thumb { width: 40px; height: 56px; flex: none; border-radius: 6px; overflow: hidden; background: var(--surface-container-high); }
  .thumb img { width: 100%; height: 100%; object-fit: cover; }
  .text { min-width: 0; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .text :global(.icon) { vertical-align: -2px; color: var(--primary); margin-right: 2px; }
</style>
