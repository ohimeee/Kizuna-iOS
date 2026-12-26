<script module lang="ts">
  // On-device error log for mobile builds: there is no Safari web inspector without a Mac, so
  // uncaught errors, rejected promises and console.error show up as a banner (also visible in
  // the CI Simulator screenshots). Tap the banner for the full list.
  import { isMobile } from "$lib/platform";

  type Entry = { at: string; text: string };
  const entries = $state<Entry[]>([]);

  function push(text: string) {
    entries.push({ at: new Date().toLocaleTimeString(), text: text.slice(0, 2000) });
    if (entries.length > 50) entries.shift();
  }

  function describe(v: unknown): string {
    if (v instanceof Error) return `${v.name}: ${v.message}${v.stack ? `\n${v.stack}` : ""}`;
    if (typeof v === "string") return v;
    try {
      return JSON.stringify(v);
    } catch {
      return String(v);
    }
  }

  if (typeof window !== "undefined" && isMobile) {
    window.addEventListener("error", (e) => push(describe(e.error ?? e.message)));
    window.addEventListener("unhandledrejection", (e) => push(`Unhandled: ${describe(e.reason)}`));
    const orig = console.error.bind(console);
    console.error = (...args: unknown[]) => {
      push(args.map(describe).join(" "));
      orig(...args);
    };
  }
</script>

<script lang="ts">
  let open = $state(false);
  const last = $derived(entries[entries.length - 1]);
</script>

{#if last}
  <div class="errlog" class:open>
    {#if open}
      <div class="head">
        <b>Errors ({entries.length})</b>
        <span>
          <button onclick={() => entries.splice(0)}>Clear</button>
          <button onclick={() => (open = false)}>Close</button>
        </span>
      </div>
      <ol>
        {#each entries as e, i (i)}
          <li><span class="at">{e.at}</span><pre>{e.text}</pre></li>
        {/each}
      </ol>
    {:else}
      <button class="bar" onclick={() => (open = true)}>
        <b>Error</b> <span class="msg">{last.text.split("\n")[0]}</span>
        {#if entries.length > 1}<span class="count">+{entries.length - 1}</span>{/if}
      </button>
    {/if}
  </div>
{/if}

<style>
  .errlog {
    position: fixed;
    left: 8px;
    right: 8px;
    bottom: calc(8px + var(--safe-bottom));
    z-index: 10000;
    background: #b3261e;
    color: #fff;
    border-radius: 12px;
    font: 12px/1.4 ui-monospace, Menlo, monospace;
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.35);
  }
  .errlog.open {
    top: calc(8px + var(--safe-top));
    display: flex;
    flex-direction: column;
  }
  .bar {
    all: unset;
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    width: calc(100% - 24px);
    cursor: pointer;
  }
  .msg {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .head {
    display: flex;
    justify-content: space-between;
    padding: 10px 12px;
    border-bottom: 1px solid rgb(255 255 255 / 0.3);
  }
  .head button {
    all: unset;
    margin-left: 12px;
    text-decoration: underline;
    cursor: pointer;
  }
  ol {
    margin: 0;
    padding: 8px 12px 12px 28px;
    overflow: auto;
    flex: 1;
  }
  li {
    margin-bottom: 8px;
  }
  .at {
    opacity: 0.75;
  }
  pre {
    margin: 2px 0 0;
    white-space: pre-wrap;
    word-break: break-word;
  }
</style>
