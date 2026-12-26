<script lang="ts">
  import type { Snippet } from "svelte";
  import { isIOS } from "$lib/platform";
  import { sheetDrag } from "$lib/sheetDrag";

  let {
    open = $bindable(false),
    title,
    children,
    actions,
    width = 400,
  }: { open: boolean; title: string; children: Snippet; actions?: Snippet; width?: number } = $props();

  function onKey(e: KeyboardEvent) {
    if (!open || e.key !== "Escape") return;
    // A picker opened from this dialog closes by itself first.
    const all = document.querySelectorAll('[role="dialog"][aria-modal="true"]');
    if (!isIOS && el && all[all.length - 1] !== el) return;
    open = false;
  }
  let el = $state<HTMLElement>();
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={() => (open = false)}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="dialog" bind:this={el} style:width="{width}px" use:sheetDrag={() => (open = false)} onclick={(e) => e.stopPropagation()} role="dialog" tabindex="-1" aria-modal="true" aria-label={title}>
      <h2 class="title-large">{title}</h2>
      <div class="content body-medium">{@render children()}</div>
      {#if actions}<div class="actions">{@render actions()}</div>{/if}
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 500;
    display: grid;
    place-items: center;
    background: rgb(0 0 0 / 0.4);
    animation: fade 150ms;
  }
  .dialog {
    max-width: calc(100vw - 48px);
    max-height: calc(100vh - 48px);
    max-height: calc(100dvh - 48px - var(--safe-top) - var(--safe-bottom));
    display: flex;
    flex-direction: column;
    padding: 24px;
    border-radius: var(--radius-xl);
    background: var(--surface-container-high);
    color: var(--on-surface);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.3);
    animation: pop 200ms var(--ease);
  }
  h2 {
    margin: 0 0 16px;
  }
  .content {
    min-height: 0; /* lets the content shrink and scroll inside the dialog's max-height */
    overflow-y: auto;
    color: var(--on-surface-variant);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 24px;
  }
  @keyframes fade { from { opacity: 0; } }
  @keyframes pop { from { opacity: 0; transform: scale(0.95); } }

  /* Phones: a bottom sheet (full width, slides up, above the home indicator). */
  @media (max-width: 600px) {
    .scrim {
      place-items: end stretch;
    }
    .dialog {
      width: auto !important;
      max-width: none;
      max-height: calc(100dvh - 48px - var(--safe-top));
      padding: 12px 24px calc(24px + var(--safe-bottom));
      border-radius: var(--radius-xl) var(--radius-xl) 0 0;
      animation: sheet 260ms var(--ease);
    }
    .dialog::before {
      content: "";
      align-self: center;
      width: 32px;
      height: 4px;
      margin-bottom: 16px;
      border-radius: 2px;
      background: var(--on-surface-variant);
      opacity: 0.4;
    }
    .actions {
      flex-wrap: wrap;
    }
  }
  @keyframes sheet { from { transform: translateY(100%); } }
  @media (prefers-reduced-motion: reduce) {
    .dialog { animation: none; }
  }
</style>
