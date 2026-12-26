<script lang="ts">
  // Android: how far a running restore is (mounted once in the layout). Closing it doesn't stop
  // the restore; the summary (BackupImportDialog) opens when it's done.
  import Dialog from "./Dialog.svelte";
  import { backupImport } from "$lib/backupImport.svelte";

  const p = $derived(backupImport.progress);
  const percent = $derived(p?.total ? Math.round((p.done / p.total) * 100) : 0);
</script>

<Dialog bind:open={backupImport.progressOpen} title="Restoring backup" width={440}>
  <div class="bar" role="progressbar" aria-label="Restoring backup" aria-valuemin={0} aria-valuemax={100} aria-valuenow={p ? percent : undefined}>
    <div class="fill" class:waiting={!p} style:width={p ? `${percent}%` : undefined}></div>
  </div>
  <p class="line">
    {#if !p}<span>Reading the backup…</span>
    {:else if p.done >= p.total}<span>Finishing…</span>
    {:else}<span>{p.done} of {p.total} titles</span><span>{percent}%</span>{/if}
  </p>
  <p class="body-small muted">Keep Kizuna open until it's done.</p>
  {#snippet actions()}
    <button class="btn text" onclick={() => (backupImport.progressOpen = false)}>Hide</button>
  {/snippet}
</Dialog>

<style>
  .bar { height: 6px; overflow: hidden; border-radius: 3px; background: var(--surface-container-highest); }
  .fill { height: 100%; border-radius: 3px; background: var(--primary); transition: width 120ms linear; }
  .waiting { width: 35%; animation: slide 1.2s ease-in-out infinite; }
  .line { display: flex; justify-content: space-between; margin: 12px 0 4px; color: var(--on-surface); }
  p { margin: 0; }
  @keyframes slide { from { transform: translateX(-100%); } to { transform: translateX(290%); } }
</style>
