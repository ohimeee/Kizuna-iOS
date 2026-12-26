<script lang="ts">
  // Skeleton screen for a list that is still loading (chapters): grey title and date bars where
  // the rows will appear, with the same shimmer as CoverSkeleton.
  let { count = 8 }: { count?: number } = $props();
</script>

<div class="sk-list" aria-busy="true" aria-label="Loading">
  {#each { length: count } as _, i (i)}
    <div class="sk-row">
      <div class="sk-bar" style:width="{40 + ((i * 17) % 35)}%"></div>
      <div class="sk-bar small"></div>
    </div>
  {/each}
</div>

<style>
  .sk-list {
    position: relative;
    overflow: hidden;
    padding: 4px 0;
  }
  .sk-list::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(100deg, transparent 20%, color-mix(in srgb, var(--on-surface) 7%, transparent) 50%, transparent 80%);
    transform: translateX(-100%);
    animation: shimmer 1.4s ease-in-out infinite;
  }
  .sk-row {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px 16px;
  }
  .sk-bar {
    height: 12px;
    border-radius: 6px;
    background: var(--surface-container-highest);
  }
  .sk-bar.small {
    width: 22%;
    height: 9px;
  }
  @keyframes shimmer {
    to { transform: translateX(100%); }
  }
  @media (prefers-reduced-motion: reduce) {
    .sk-list::after { animation: none; }
  }
</style>
