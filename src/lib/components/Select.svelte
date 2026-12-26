<script lang="ts" generics="T extends string | number">
  // The app's picker, in place of the native <select> (whose WebView popup has no title and
  // doesn't follow the theme). Tapping opens a titled sheet (a dialog on wide screens) with radio
  // rows; picking one closes it.
  //   variant "row": a whole settings row (icon, title, current value underneath), Mihon-style.
  //   variant "compact": a small pill showing the current value, for panels and toolbars.
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";

  let {
    value,
    options,
    title,
    onchange,
    variant = "compact",
    icon,
    description,
    format,
  }: {
    value: T;
    options: readonly (readonly [T, string])[];
    /** The sheet's title (and the row's title). */
    title: string;
    onchange: (v: T) => void;
    variant?: "row" | "compact";
    icon?: string;
    /** Extra explanation, shown in the sheet under the title. */
    description?: string;
    /** How the current value reads on the pill / row (defaults to its option label). */
    format?: (label: string) => string;
  } = $props();

  let open = $state(false);
  const label = $derived(options.find(([v]) => v === value)?.[1] ?? String(value));
  const shown = $derived(format ? format(label) : label);

  /** Moves the sheet to <body>, so a panel or dialog around the picker can't clip or cover it. */
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  function pick(v: T) {
    open = false;
    if (v !== value) onchange(v);
  }
</script>

{#if variant === "row"}
  <button type="button" class="sel-row" onclick={() => (open = true)}>
    {#if icon}<Icon name={icon} />{/if}
    <span class="sel-text">
      <span class="body-large">{title}</span>
      <span class="body-small value">{shown}</span>
    </span>
  </button>
{:else}
  <button type="button" class="sel-pill" aria-label={title} onclick={() => (open = true)}>
    <span class="ellipsis">{shown}</span>
    <Icon name="keyboard_arrow_down" size={18} />
  </button>
{/if}

{#if open}
<div use:portal>
<Dialog bind:open {title}>
  {#if description}<p class="body-medium desc">{description}</p>{/if}
  <div class="options" role="radiogroup" aria-label={title}>
    {#each options as [v, l] (v)}
      <button type="button" class="opt" class:on={v === value} role="radio" aria-checked={v === value} onclick={() => pick(v)}>
        <span class="radio"></span>
        <span class="body-large">{l}</span>
      </button>
    {/each}
  </div>
</Dialog>
</div>
{/if}

<style>
  .sel-row {
    display: flex;
    align-items: center;
    gap: 16px;
    width: 100%;
    min-height: 56px;
    padding: 0 8px;
    border: none;
    border-radius: var(--radius-m);
    background: none;
    color: var(--on-surface);
    text-align: left;
  }
  .sel-row:hover {
    background: color-mix(in srgb, var(--on-surface) 6%, transparent);
  }
  .sel-row :global(.icon) {
    flex: none;
  }
  .sel-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
    padding: 8px 0;
  }
  .value {
    color: var(--primary);
  }
  .sel-pill {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
    height: 36px;
    padding: 0 6px 0 12px;
    border: 1px solid var(--outline-variant, var(--outline));
    border-radius: 18px;
    background: var(--surface-container-high);
    color: var(--on-surface);
    font-size: 14px;
    font-weight: 500;
  }
  .sel-pill:hover {
    background: var(--surface-container-highest);
  }
  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .desc {
    margin: 0 0 12px;
    color: var(--on-surface-variant);
  }
  .options {
    display: flex;
    flex-direction: column;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 52px;
    padding: 0 12px;
    border: none;
    border-radius: var(--radius-m);
    background: none;
    color: var(--on-surface);
    text-align: left;
  }
  .opt:hover {
    background: color-mix(in srgb, var(--on-surface) 6%, transparent);
  }
  .opt.on {
    background: var(--secondary-container);
    color: var(--on-secondary-container);
  }
  .radio {
    position: relative;
    flex: none;
    width: 20px;
    height: 20px;
    border: 2px solid var(--on-surface-variant);
    border-radius: 50%;
  }
  .opt.on .radio {
    border-color: var(--primary);
  }
  .opt.on .radio::after {
    content: "";
    position: absolute;
    inset: 3px;
    border-radius: 50%;
    background: var(--primary);
  }
</style>
