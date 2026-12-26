<script lang="ts">
  // Phones, title page: the three dots open the title's page inside the app or in the browser.
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { errorText } from "$lib/api";
  import { openWebView, pageAddress, WEB_PAGE_LABEL } from "$lib/webPage";
  import Icon from "./Icon.svelte";
  import { toast } from "./Toasts.svelte";

  let { id, url }: { id: number; url: string } = $props();
  let open = $state(false);

  async function webView() {
    open = false;
    await openWebView(await pageAddress(id, url));
  }
  async function browser() {
    open = false;
    const page = await pageAddress(id, url);
    if (!/^https?:/.test(page)) toast("This title doesn't have a web page");
    else await openUrl(page).catch((e) => toast(errorText(e)));
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (open = false)} />

<div class="wrap">
  <button class="icon-btn" title="More" aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}><Icon name="more_vert" /></button>
  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim menu-scrim" onclick={() => (open = false)}></div>
    <div class="menu" role="menu">
      <button role="menuitem" onclick={webView}><Icon name="public" size={20} />{WEB_PAGE_LABEL}</button>
      <button role="menuitem" onclick={browser}><Icon name="open_in_new" size={20} />Open in browser</button>
    </div>
  {/if}
</div>

<style>
  .wrap { position: relative; }
  .scrim { position: fixed; inset: 0; z-index: 30; }
  .menu { position: absolute; right: 0; top: 100%; z-index: 31; min-width: 208px; padding: 8px 0; border-radius: var(--radius-m); background: var(--surface-container-high); color: var(--on-surface); box-shadow: 0 4px 16px rgb(0 0 0 / 0.3); }
  .menu button { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 48px; padding: 0 16px; border: none; background: none; color: inherit; font: inherit; text-align: left; white-space: nowrap; }
  .menu button:hover { background: color-mix(in srgb, var(--on-surface) 8%, transparent); }
</style>
