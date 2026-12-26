<script lang="ts">
  // Covers the app while App lock is locked; asks for the fingerprint / screen lock right away.
  import { onMount } from "svelte";
  import { appLock } from "$lib/appLock.svelte";
  import { onReturn } from "$lib/onReturn";
  import Icon from "./Icon.svelte";

  onMount(() => {
    appLock.unlock();
  });
  // Left from the lock screen and back again: ask again. Closing the prompt itself can report a
  // return too; authenticate() ignores that one.
  onReturn(() => appLock.unlock());
</script>

<div class="lock" role="dialog" aria-modal="true" aria-label="Kizuna is locked">
  <img src="/logo.png" alt="" width="72" height="72" />
  <div class="title-medium">Kizuna is locked</div>
  <button class="btn" onclick={() => appLock.unlock()}><Icon name="lock" size={18} />Unlock</button>
</div>

<style>
  .lock {
    position: fixed;
    inset: 0;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 20px;
    background: var(--surface);
    color: var(--on-surface);
  }
</style>
