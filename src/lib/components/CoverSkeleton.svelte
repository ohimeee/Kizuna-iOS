<script lang="ts">
  // Skeleton screen for a cover grid that is still loading: grey cover-shaped tiles (with a soft
  // shimmer) where the covers will appear, instead of a spinner and a message.
  let { count = 12 }: { count?: number } = $props();
</script>

<div class="sk-grid" aria-busy="true" aria-label="Loading">
  {#each { length: count } as _, i (i)}
    <div class="sk-card">
      <div class="sk-cover">
        <div class="sk-line"></div>
        <div class="sk-line short"></div>
      </div>
    </div>
  {/each}
</div>

<style>
  .sk-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--cover-min, 150px), 1fr));
    gap: 4px;
    padding: 0 20px 20px;
  }
  /* The same 4 px inset as CoverCard's .card, so each grey tile is exactly the size of the
     cover that replaces it. */
  .sk-card {
    padding: 4px;
  }
  .sk-cover {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-s);
    overflow: hidden;
    background: var(--surface-container-high);
  }
  /* The shimmer: a light band sweeping across every tile at once. */
  .sk-cover::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(100deg, transparent 20%, color-mix(in srgb, var(--on-surface) 7%, transparent) 50%, transparent 80%);
    transform: translateX(-100%);
    animation: shimmer 1.4s ease-in-out infinite;
  }
  .sk-line {
    position: absolute;
    left: 8px;
    right: 24px;
    bottom: 26px;
    height: 10px;
    border-radius: 5px;
    background: var(--surface-container-highest);
  }
  .sk-line.short {
    right: 50%;
    bottom: 10px;
  }
  @keyframes shimmer {
    to { transform: translateX(100%); }
  }
  @media (prefers-reduced-motion: reduce) {
    .sk-cover::after { animation: none; }
  }
</style>
