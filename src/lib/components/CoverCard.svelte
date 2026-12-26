<script module lang="ts">
  import { isIOS, isMobile } from "$lib/platform";
  import { api } from "$lib/api";
  import { queueCover } from "$lib/coverQueue";

  // Phones have no web inspector: the first few covers that fail to load put the reason
  // (the image route's status and message) into the on-screen error log.
  let reported = 0;
  function reportFailure(src: string) {
    if (!isMobile || reported >= 3) return;
    reported++;
    const short = src.length > 160 ? src.slice(0, 160) + "…" : src;
    fetch(src)
      .then(async (r) => {
        const body = r.ok ? `${(await r.blob()).size} bytes, ${r.headers.get("content-type")}` : await r.text();
        console.error(`Cover failed: ${short}
→ fetch ${r.status}: ${body.slice(0, 400)}`);
      })
      .catch((e) => console.error(`Cover failed: ${short}
→ fetch error: ${e}`));
  }
</script>

<script lang="ts">
  // A cover in a grid, Mihon's "compact grid" style: title over a gradient at the bottom,
  // badges in the top-left corner.
  import Icon from "./Icon.svelte";
  import { coverRetry } from "$lib/coverRetry.svelte";

  let {
    href,
    title,
    cover,
    unread = 0,
    downloaded = 0,
    inLibrary = false,
    dimmed = false,
    onContinue,
    variant = "compact",
  }: {
    href: string;
    title: string;
    cover: string | null;
    unread?: number;
    downloaded?: number;
    inLibrary?: boolean;
    dimmed?: boolean;
    /** Shows Mihon's continue-reading button in the corner; the card itself still opens details. */
    onContinue?: () => void;
    /** Mihon's grids: title over the cover (compact), under it (comfortable), or none (cover). */
    variant?: "compact" | "comfortable" | "cover";
  } = $props();

  let failed = $state(false);
  let retried = $state(false);
  /** Android, manga covers: the URL only answers from the image cache (`&q=1`) until the app has
   *  fetched the cover, so a download never holds up the covers that are ready (images.rs). */
  let fetched = $state(false);
  let card = $state<HTMLElement>();
  const viaApp = $derived(!isIOS && !!cover?.includes("kimg.localhost/i?s=") && cover.endsWith("&t=1"));
  // Virtualized grids reuse a card for another title: start over when the cover changes.
  let lastCover: string | null = null;
  $effect.pre(() => {
    if (cover !== lastCover) {
      lastCover = cover;
      failed = false;
      retried = false;
      fetched = false;
    }
  });
  // A failed cover tries again when an extension gets installed (its source may be the reason).
  let epochSeen = coverRetry.epoch;
  let bust = $state(0);
  $effect.pre(() => {
    const epoch = coverRetry.epoch;
    if (epoch !== epochSeen) {
      epochSeen = epoch;
      if (failed || retried) {
        failed = false;
        retried = false;
        fetched = false;
        bust = epoch;
      }
    }
  });
  // One retry after a short wait (a page of covers arrives at once and one may time out), then
  // the placeholder.
  const src = $derived.by(() => {
    if (!cover) return cover;
    const extra = [viaApp && !fetched && "q=1", retried && "retry=1", bust && `r=${bust}`].filter(Boolean).join("&");
    return extra ? cover + (cover.includes("?") ? "&" : "?") + extra : cover;
  });
  /** Shows a cover only once it's fully decoded (a short fade), instead of letting it paint in
   *  piece by piece; one already in memory shows straight away. */
  function reveal(img: HTMLImageElement) {
    const show = () => img.classList.add("shown");
    if (img.complete && img.naturalWidth) return show();
    const onLoad = () => img.decode().catch(() => {}).then(show);
    img.addEventListener("load", onLoad, { once: true });
    return { destroy: () => img.removeEventListener("load", onLoad) };
  }
  async function fetchCover(of: string) {
    const q = new URL(of).searchParams;
    const load = () => api.coverLoad(q.get("s")!, q.get("u")!);
    try {
      await load().catch(() => new Promise((r) => setTimeout(r, 1500)).then(load));
      if (cover === of) fetched = true;
    } catch {
      if (cover !== of) return;
      failed = true;
      reportFailure(of);
    }
  }
  function onError() {
    if (viaApp && !fetched) {
      const of = cover!;
      // A tile reused for another title meanwhile asks for its own.
      return queueCover(card, () => (cover === of ? fetchCover(of) : Promise.resolve()));
    }
    if (!retried && cover?.includes("kimg")) {
      setTimeout(() => (retried = true), 1500);
      return;
    }
    failed = true;
    reportFailure(cover!);
  }
</script>

<a {href} bind:this={card} class="card" class:dimmed title={title}>
  <div class="cover">
    {#if cover && !failed}
      {#key src}<img use:reveal src={src} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" onerror={onError} />{/key}
    {:else}
      <div class="placeholder"><Icon name="menu_book" size={40} /></div>
    {/if}
    <div class="badges">
      {#if inLibrary}<span class="badge in-lib label-small">In library</span>{/if}
      {#if unread > 0}<span class="badge">{unread}</span>{/if}
      {#if downloaded > 0}<span class="badge tertiary" title="{downloaded} downloaded">{downloaded}</span>{/if}
    </div>
    {#if variant === "compact"}
      <div class="shade"></div>
      <div class="title title-small" class:with-continue={onContinue}>{title}</div>
    {/if}
    {#if onContinue}
      <button
        class="continue"
        title="Continue reading"
        onclick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onContinue();
        }}><Icon name="play_arrow" size={20} fill /></button>
    {/if}
  </div>
  {#if variant === "comfortable"}<div class="below title-small">{title}</div>{/if}
</a>

<style>
  .card {
    display: block;
    border-radius: var(--radius-s);
    padding: 4px;
    transition: background 150ms;
  }
  .card:hover {
    background: color-mix(in srgb, var(--on-surface) 8%, transparent);
  }
  .card.dimmed .cover {
    opacity: 0.38;
  }
  .cover {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-s);
    overflow: hidden;
    background: var(--surface-container-high);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity 160ms;
  }
  img:global(.shown) {
    opacity: 1;
  }
  .placeholder {
    display: grid;
    place-items: center;
    height: 100%;
    color: var(--on-surface-variant);
    opacity: 0.6;
  }
  .continue {
    position: absolute;
    right: 6px;
    bottom: 6px;
    width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
    border: none;
    border-radius: 50%;
    background: var(--primary-container);
    color: var(--on-primary-container);
    cursor: pointer;
  }
  .title.with-continue { padding-right: 42px; }
  /* Comfortable grid: two lines under the cover, always two lines tall so rows line up. */
  .below {
    height: 2.6em;
    margin-top: 4px;
    padding: 0 2px;
    line-height: 1.3em;
    color: var(--on-surface);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .badges {
    position: absolute;
    top: 6px;
    left: 6px;
    display: flex;
    gap: 4px;
  }
  .badge.in-lib {
    background: var(--primary);
    color: var(--on-primary);
  }
  .shade {
    position: absolute;
    inset: 55% 0 0 0;
    background: linear-gradient(transparent, rgb(0 0 0 / 0.75));
  }
  .title {
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: 8px;
    color: #fff;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    text-shadow: 0 1px 2px rgb(0 0 0 / 0.6);
  }
</style>
