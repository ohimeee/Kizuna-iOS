<script lang="ts">
  import { isMobile } from "$lib/platform";
  // Report a problem / suggest an idea, filled in inside the app. "Send" posts it to the feedback
  // relay (feedback-worker/, a Cloudflare Worker that holds the GitHub token and opens the issue),
  // so no GitHub account is needed and no key ships in the app. If the relay can't be reached,
  // the form offers the old path (open the prefilled issue on GitHub) and "Copy report".
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import { toast } from "./Toasts.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";

  let {
    open = $bindable(false),
    kind = $bindable<"bug" | "idea">("bug"),
    env,
    repo,
  }: { open: boolean; kind: "bug" | "idea"; env: string; repo: string } = $props();

  const RELAY = "https://kizuna-feedback.ohimeee-kizuna.workers.dev/report";

  let title = $state("");
  let website = $state(""); // honeypot: hidden from people, bots fill it in
  let sending = $state(false);
  let failed = $state<string | null>(null);
  let what = $state("");
  let extra = $state("");

  const labels = $derived(
    kind === "bug"
      ? { what: "What happened?", whatHint: "What did you see, and what did you expect instead?", extra: "How can we make it happen?", extraHint: `Which source, novel or chapter? What did you ${isMobile ? "tap" : "click"}?` }
      : { what: "Your idea", whatHint: "A feature, a change, or a site you'd like to read from", extra: "Why would it help?", extraHint: "Optional" },
  );
  const ready = $derived(title.trim().length > 0 && what.trim().length > 0);

  function report(): string {
    const [h1, h2] = kind === "bug" ? ["What happened?", "Steps"] : ["The idea", "Why it would help"];
    return `**${h1}**\n${what.trim()}\n\n**${h2}**\n${extra.trim() || "_not given_"}\n\n---\n${env}`;
  }

  async function send() {
    if (sending) return;
    sending = true;
    failed = null;
    try {
      const r = await fetch(RELAY, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ kind, title: title.trim(), what: what.trim(), extra: extra.trim(), env, website }),
      });
      const data = (await r.json().catch(() => ({}))) as { ok?: boolean; number?: number; url?: string; error?: string };
      if (!r.ok || !data.ok) throw new Error(data.error || `The report service answered ${r.status}.`);
      toast(data.number ? `Sent! Thanks, it's report #${data.number}` : "Sent! Thanks for the report", data.url ? { label: "View", run: () => void openUrl(data.url!) } : undefined, 7000);
      reset();
    } catch (e) {
      failed = e instanceof TypeError ? "Couldn't reach the report service. Check your internet connection." : (e as Error).message;
    } finally {
      sending = false;
    }
  }

  function sendOnGitHub() {
    const params = new URLSearchParams({ labels: kind === "bug" ? "bug" : "enhancement", title: title.trim(), body: report() });
    openUrl(`${repo}/issues/new?${params}`);
    toast("Opened in your browser: press Submit new issue there to send it");
    reset();
  }

  async function copy() {
    await navigator.clipboard.writeText(`${title.trim()}\n\n${report()}`);
    toast("Report copied");
  }

  function reset() {
    title = ""; what = ""; extra = ""; failed = null;
    open = false;
  }
</script>

<Dialog bind:open title={kind === "bug" ? "Report a problem" : "Suggest an idea"} width={560}>
  <div class="seg">
    <button class:on={kind === "bug"} onclick={() => (kind = "bug")}><Icon name="bug_report" size={18} />Problem</button>
    <button class:on={kind === "idea"} onclick={() => (kind = "idea")}><Icon name="lightbulb" size={18} />Idea</button>
  </div>

  <label class="field">
    <span class="label-medium">Title</span>
    <input class="text-field" bind:value={title} maxlength="120"
      placeholder={kind === "bug" ? "e.g. Webnovel chapters don't load" : "e.g. Add a sepia theme for the whole app"} />
  </label>
  <label class="field">
    <span class="label-medium">{labels.what}</span>
    <textarea class="text-field area" rows="4" bind:value={what} placeholder={labels.whatHint}></textarea>
  </label>
  <label class="field">
    <span class="label-medium">{labels.extra}</span>
    <textarea class="text-field area" rows="3" bind:value={extra} placeholder={labels.extraHint}></textarea>
  </label>

  <!-- honeypot: off-screen and skipped by Tab, so only bots fill it -->
  <input class="hp" tabindex="-1" autocomplete="off" aria-hidden="true" bind:value={website} />

  <p class="body-small env"><Icon name="info" size={16} /> Added automatically: {env}</p>
  {#if failed}
    <p class="body-small fail">{failed} You can <button class="link" onclick={sendOnGitHub}>send it on GitHub instead</button> or copy it.</p>
  {:else}
    <p class="body-small muted how">It goes straight to the developer as a public GitHub issue; no account needed. Don't include personal details.</p>
  {/if}

  {#snippet actions()}
    <button class="btn text" onclick={() => (open = false)}>Cancel</button>
    <button class="btn tonal" disabled={!ready} onclick={copy}>Copy report</button>
    <button class="btn" disabled={!ready || sending} onclick={send}>{sending ? "Sending…" : "Send"}</button>
  {/snippet}
</Dialog>

<style>
  .seg { display: inline-flex; margin-bottom: 16px; border: 1px solid var(--outline); border-radius: 20px; overflow: hidden; }
  .seg button {
    display: inline-flex; align-items: center; gap: 6px; padding: 7px 16px; border: none;
    background: none; color: var(--on-surface-variant); font: inherit; font-weight: 500; cursor: pointer;
  }
  .seg button + button { border-left: 1px solid var(--outline); }
  .seg button.on { background: var(--secondary-container); color: var(--on-secondary-container); }
  .field { display: flex; flex-direction: column; gap: 6px; margin-bottom: 14px; color: var(--on-surface); }
  /* the dialog is surface-container-high too: lift the fields so they read as boxes */
  .field .text-field { background: var(--surface-container-highest); }
  .area { height: auto; min-height: 0; padding-top: 10px; padding-bottom: 10px; resize: vertical; font: inherit; line-height: 1.45; }
  .env { display: flex; align-items: center; gap: 6px; margin: 2px 0 6px; color: var(--on-surface-variant); }
  .env :global(.icon) { color: var(--primary); }
  .how { margin: 0; }
  .fail { margin: 0; color: var(--error); }
  .link { border: none; background: none; padding: 0; font: inherit; color: var(--primary); text-decoration: underline; cursor: pointer; }
  .hp { position: absolute; left: -9999px; width: 1px; height: 1px; opacity: 0; }
</style>
