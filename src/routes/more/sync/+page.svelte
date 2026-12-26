<script lang="ts">
  import { goBack } from "$lib/androidBack";
  import { onMount } from "svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Dialog from "$lib/components/Dialog.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { errorText } from "$lib/api";
  import { formatDate, formatTime } from "$lib/format";
  import { sync } from "$lib/sync.svelte";
  import { isAndroid } from "$lib/platform";

  let confirmOut = $state(false);

  onMount(() => void sync.refresh());

  const status = $derived(sync.status);

  function when(ms: number | null | undefined): string {
    if (!ms) return "Not synced yet";
    const today = new Date().toDateString() === new Date(ms).toDateString();
    return today ? `Today, ${formatTime(ms)}` : `${formatDate(ms)}, ${formatTime(ms)}`;
  }

  function summary(): string | null {
    const o = sync.last;
    if (!o) return null;
    const m = o.merged;
    const got = m.titles + m.chapters + m.categories;
    if (o.devices === 0) return "Sign in on your other device with the same account";
    if (got === 0) return `Up to date with ${o.devices} other ${o.devices === 1 ? "device" : "devices"}`;
    const parts = [
      m.titles && `${m.titles} ${m.titles === 1 ? "title" : "titles"}`,
      m.chapters && `${m.chapters} ${m.chapters === 1 ? "chapter" : "chapters"}`,
      m.categories && `${m.categories} ${m.categories === 1 ? "category" : "categories"}`,
    ].filter(Boolean);
    return `Updated ${parts.join(", ")}`;
  }

  async function signIn() {
    try {
      await sync.signIn();
      toast("Sync is on");
    } catch (e) {
      if (!/cancelled/i.test(errorText(e))) toast(`Sign-in failed: ${errorText(e)}`, undefined, 8000);
    }
  }

  async function now() {
    try {
      await sync.now();
    } catch (e) {
      toast(`Sync failed: ${errorText(e)}`, undefined, 8000);
    }
  }

  async function signOut() {
    confirmOut = false;
    await sync.signOut();
    toast("Sync is off on this device");
  }
</script>

<div class="screen">
  <header class="top-bar">
    <button class="icon-btn" title="Back" onclick={goBack}><Icon name="arrow_back" /></button>
    <h1>Sync</h1>
  </header>
  <div class="scroll">
    {#if status}
      <div class="hero">
        <div class="badge" class:on={status.enabled}>
          <Icon name={status.enabled ? "cloud_done" : "sync"} size={40} />
        </div>
        {#if !status.available}
          <h2 class="title-large">Sync isn't set up in this build</h2>
        {:else if !status.enabled}
          <h2 class="title-large">Sync your library</h2>
          <p class="body-medium muted">Library, progress and history on all your devices, through your Google Drive.</p>
          <button class="btn big" disabled={sync.running} onclick={signIn}>
            <Icon name="login" size={20} />{sync.running ? "Signing in…" : "Sign in with Google"}
          </button>
          {#if sync.running && !isAndroid}<p class="body-small muted">Finish in your browser</p>{/if}
        {:else}
          <h2 class="title-large">{sync.running ? "Syncing…" : "Synced"}</h2>
          <p class="body-medium muted">{when(status.lastSync)}</p>
          {#if sync.error}
            <p class="body-medium err">{sync.error}</p>
          {:else if summary()}
            <p class="body-small muted">{summary()}</p>
          {/if}
          <button class="btn big tonal" disabled={sync.running} onclick={now}>
            <Icon name="sync" size={20} />Sync now
          </button>
          <button class="btn text" disabled={sync.running} onclick={() => (confirmOut = true)}>Stop syncing</button>
        {/if}
      </div>
    {/if}
  </div>
</div>

<Dialog bind:open={confirmOut} title="Stop syncing?">
  Your library stays on this device.
  {#snippet actions()}
    <button class="btn text" onclick={() => (confirmOut = false)}>Cancel</button>
    <button class="btn" onclick={signOut}>Stop syncing</button>
  {/snippet}
</Dialog>

<style>
  .hero { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 48px 32px 24px; }
  .badge {
    width: 88px; height: 88px; border-radius: 50%; display: grid; place-items: center; margin-bottom: 12px;
    background: var(--surface-container-high); color: var(--on-surface-variant);
  }
  .badge.on { background: var(--primary-container); color: var(--on-primary-container); }
  h2 { margin: 0; }
  p { margin: 0; max-width: 320px; }
  .err { color: var(--error); }
  .big { height: 48px; padding: 0 28px; margin-top: 20px; gap: 8px; }
  .text { margin-top: 4px; }
</style>
