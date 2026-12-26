<script lang="ts">
  // The hint shown while pulling past a chapter's start or end (both readers): which way to pull,
  // and the chapter it opens. Turns into the accent colour past the soft limit.
  import Icon from "$lib/components/Icon.svelte";
  import { PULL_SOFT } from "./chapterPull";

  let {
    side,
    dir,
    px,
    target,
    bottomOffset = 0,
  }: {
    /** Edge being pulled past: top/bottom (scrolling), left/right (horizontal paged manga). */
    side: "top" | "bottom" | "left" | "right";
    /** 1 = next chapter, -1 = previous. */
    dir: 1 | -1;
    /** How far the page has followed the finger (resisted px). */
    px: number;
    /** Name of the chapter it opens, or null when there isn't one that way. */
    target: string | null;
    /** Extra px above the bottom edge, to clear a bar there (the novel reader's battery strip). */
    bottomOffset?: number;
  } = $props();

  const way = $derived({ bottom: "up", top: "down", right: "left", left: "right" }[side]);
  const which = $derived(dir > 0 ? "next" : "previous");
  const near = $derived(!!target && px >= PULL_SOFT);
  const icon = $derived({ bottom: "arrow_upward", top: "arrow_downward", right: "chevron_left", left: "chevron_right" }[side]);
</script>

<div class="pull-hint {side}" style:--bottom-offset="{bottomOffset}px" class:near style:opacity={Math.min(1, px / (PULL_SOFT * 0.75))} role="status">
  <Icon name={icon} size={20} />
  <div class="pull-text">
    <div class="label-medium">{!target ? `No ${which} chapter` : near ? `Keep pulling for the ${which} chapter` : `Pull ${way} for the ${which} chapter`}</div>
    {#if target}<div class="body-small ellipsis">{target}</div>{/if}
  </div>
</div>

<style>
  .pull-hint {
    position: absolute;
    z-index: 6;
    display: flex;
    width: max-content;
    box-sizing: border-box;
    align-items: center;
    gap: 10px;
    max-width: min(78vw, 420px);
    padding: 8px 14px;
    border-radius: 18px;
    background: rgb(30 30 30 / 0.92);
    color: #eee;
    pointer-events: none;
    font-family: var(--font-ui, inherit);
    transition: background 120ms, color 120ms;
  }
  .pull-hint.near { background: var(--primary); color: var(--on-primary); }
  .pull-hint.bottom { bottom: calc(18px + var(--bottom-offset, 0px) + var(--safe-bottom, 0px)); left: 50%; transform: translateX(-50%); }
  .pull-hint.top { top: calc(18px + var(--safe-top, 0px)); left: 50%; transform: translateX(-50%); }
  .pull-hint.left, .pull-hint.right { top: 50%; transform: translateY(-50%); max-width: 60vw; }
  .pull-hint.right { right: 12px; }
  .pull-hint.left { left: 12px; }
  .pull-text { min-width: 0; }
  .ellipsis { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
</style>
