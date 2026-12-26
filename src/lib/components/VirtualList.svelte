<script lang="ts" generics="T">
  // Renders only the rows near the viewport, so 500 covers or 3000 chapters cost about as much
  // as 30. Rows must all be the same height: the first rendered row is measured and used for
  // every row. Scrolling belongs to the nearest ancestor that scrolls (which one can change with
  // the layout, e.g. the details page scrolls as a whole on phones), so the list finds it itself
  // and works out where it sits inside it.
  // The {#each} is unkeyed on purpose: the rendered rows are slots that get new items as the
  // list scrolls. Keyed, a fast fling destroyed and rebuilt every row on each update (~90 ms
  // for 50 chapter rows on the emulator, so the screen ran ahead of the rows and went blank).
  // Row components must therefore cope with their props changing to another item.
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import { isAndroid } from "$lib/platform";

  let {
    items,
    row,
    estimate = 60,
    overscan = 6,
    class: klass = "",
  }: {
    items: T[];
    row: Snippet<[T, number]>;
    /** Row height in px until the first row is measured. */
    estimate?: number;
    /** Extra rows rendered above and below the viewport. */
    overscan?: number;
    class?: string;
  } = $props();

  let root: HTMLDivElement;
  let inner = $state<HTMLDivElement>();
  let scroller: HTMLElement | null = null;
  let rowHeight = $state(0);
  let start = $state(0);
  let end = $state(0);

  // Android: a list opens with just the rows in view; the extra ones follow once the page is up, or
  // on the first scroll. Building them all first held up the app's start.
  let opening = isAndroid;
  const h = $derived(rowHeight || estimate);
  const slice = $derived(items.slice(start, end));

  function findScroller(): HTMLElement {
    for (let el = root.parentElement; el; el = el.parentElement) {
      const oy = getComputedStyle(el).overflowY;
      if (oy === "auto" || oy === "scroll") return el;
    }
    return document.scrollingElement as HTMLElement;
  }

  function update() {
    if (!root) return;
    const s = scroller ?? (scroller = findScroller());
    const isDoc = s === document.scrollingElement;
    const viewTop = isDoc ? 0 : s.getBoundingClientRect().top;
    const viewHeight = isDoc ? window.innerHeight : s.clientHeight;
    // How far the list's top is above the scroller's visible top (negative: still below it).
    const scrolledInto = viewTop - root.getBoundingClientRect().top;
    const extra = opening ? 0 : overscan;
    const first = Math.floor(scrolledInto / h) - extra;
    const last = Math.ceil((scrolledInto + viewHeight) / h) + extra;
    const n = items.length;
    const s0 = Math.max(0, Math.min(n, first));
    start = s0;
    end = Math.max(s0, Math.min(n, last));
  }

  function opened() {
    if (!opening) return;
    opening = false;
    update();
  }

  function onScroll() {
    opening = false;
    update();
  }

  function measure() {
    const first = inner?.firstElementChild as HTMLElement | null;
    const mh = first?.getBoundingClientRect().height ?? 0;
    if (mh > 0 && Math.abs(mh - rowHeight) > 0.5) {
      rowHeight = mh;
      update();
    }
  }

  function rebind() {
    scroller?.removeEventListener("scroll", onScroll);
    scroller = findScroller();
    scroller.addEventListener("scroll", onScroll, { passive: true });
    update();
  }

  onMount(() => {
    rebind();
    const rest = opening ? setTimeout(opened, 500) : undefined;
    // Width changes can change the row height (cover grids) or which ancestor scrolls (a
    // breakpoint), so look again on every resize. Next frame, not in the callback: the work
    // changes this element's height, and doing that inside the callback raised "ResizeObserver
    // loop completed with undelivered notifications".
    let raf = 0;
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        rebind();
        measure();
      });
    });
    ro.observe(root);
    return () => {
      clearTimeout(rest);
      cancelAnimationFrame(raf);
      ro.disconnect();
      scroller?.removeEventListener("scroll", onScroll);
    };
  });

  // New items (filter, sort, a refresh) or a new row height: recompute, then measure the
  // rows that rendered.
  $effect(() => {
    void items.length;
    void h;
    untrack(update);
    tick().then(measure);
  });
</script>

<div bind:this={root} class={klass} style="position: relative; height: {items.length * h}px">
  <div bind:this={inner} style="position: absolute; left: 0; right: 0; top: 0; transform: translateY({start * h}px)">
    {#each slice as item, i}
      {@render row(item, start + i)}
    {/each}
  </div>
</div>
