<script lang="ts">
  // What a phone-backup import added (mounted once in the layout; see backupImport.svelte.ts).
  import Dialog from "./Dialog.svelte";
  import { goto } from "$app/navigation";
  import { backupImport } from "$lib/backupImport.svelte";
  import { onboarding } from "$lib/onboarding.svelte";
  import { hasMihon } from "$lib/platform";

  const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
  const r = $derived(backupImport.result);
</script>

<Dialog bind:open={backupImport.dialogOpen} title="Backup imported" width={440}>
  {#if r}
    <p>
      Added {plural(r.novels, "novel")} and {r.manga} manga, with {plural(r.chapters, "chapter")}
      and {plural(r.history, "history entry", "history entries")}.
      {#if r.categoriesCreated}Created {plural(r.categoriesCreated, "category", "categories")}.{/if}
      {#if backupImport.reposAdded && hasMihon}Added {plural(backupImport.reposAdded, "extension repo")}.{/if}
    </p>
    {#if r.missingSources.length}
      <p class="body-small muted">
        Your library needs these sources. You don't have to remember them: they stay listed at the top
        of Browse{hasMihon ? " until you install them" : ""}.
      </p>
      {#snippet rows(list: typeof r.missingSources)}
      <ul class="missing">
        {#each list as m}
          <li><span>{m.name}</span><span class="muted body-small">{plural(m.entries, "title")}</span></li>
        {/each}
      </ul>
      {/snippet}
      {#each [["novel", "Novel sources"], ["manga", "Manga sources"]] as [kind, label]}
        {@const list = r.missingSources.filter((m) => m.kind === kind)}
        {#if list.length}
          <h3 class="label-large kind">{label}</h3>
          {#if kind === "manga" && !hasMihon}<p class="body-small muted">Not available on iPhone. Open one of the titles and tap Migrate to move it to another source.</p>{/if}
          {@render rows(list)}
        {/if}
      {/each}
    {/if}
  {/if}
  {#snippet actions()}
    {#if r?.missingSources.length && !onboarding.open}
      <button class="btn text" onclick={() => (backupImport.dialogOpen = false)}>Later</button>
      <button class="btn" onclick={() => { backupImport.dialogOpen = false; goto(`/browse?kind=${r.missingSources.some((m) => m.kind === "novel") ? "novels" : "manga"}`); }}>{hasMihon || r.missingSources.some((m) => m.kind === "novel") ? "Install sources" : "Show in Browse"}</button>
    {:else}
    <button class="btn" onclick={() => (backupImport.dialogOpen = false)}>Done</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .kind { margin: 16px 0 0; color: var(--primary); }
  .missing { list-style: none; margin: 8px 0 0; padding: 0; max-height: 220px; overflow: auto; }
  .missing li { display: flex; justify-content: space-between; gap: 12px; padding: 4px 0; }
</style>
