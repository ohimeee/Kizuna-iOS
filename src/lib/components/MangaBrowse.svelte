<script lang="ts">
  // Browse → Manga: Sources (installed extension sources) and Extensions (repos, install/update).
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { errorText } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import Dialog from "$lib/components/Dialog.svelte";
  import SourceIcon from "$lib/components/SourceIcon.svelte";
  import MissingSources from "$lib/components/MissingSources.svelte";
  import { isPinned, splitPinned, togglePin } from "$lib/pins";
  import { toast } from "$lib/components/Toasts.svelte";
  import { LOCAL_SOURCE_ID, mangaApi, mangaSourceFilter, newerVersion, type CachedSource, type InstalledExtension, type MangaEngineStatus, type RepoExtension } from "$lib/manga";
  import { settings } from "$lib/settings.svelte";
  import { isSameRepo, repoCandidates } from "$lib/repoLink";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import type { Snippet } from "svelte";
  import { isAndroid, isIOS } from "$lib/platform";
  import { page } from "$app/state";
  import { untrack } from "svelte";

  // `switcher`: phones put the Novels/Manga switch at the end of the tab row.
  let { filter = "", switcher }: { filter?: string; switcher?: Snippet } = $props();

  let tab = $state<"sources" | "extensions">("sources");
  let status = $state<MangaEngineStatus | null>(null);
  let cached = $state<Record<string, CachedSource>>({});
  let installed = $state<InstalledExtension[] | null>(null);
  let available = $state<RepoExtension[] | null>(null);
  let repoErrors = $state<string[]>([]);
  let loading = $state(false);
  let busy = $state<Record<string, boolean>>({});
  let newRepo = $state("");

  // An "Add repo" deep link (Android, MainActivity): open Extensions with the link filled in and
  // the guide's trust warning showing; adding stays the user's tap.
  let fromLink = $state(false);
  $effect(() => {
    const link = page.url.searchParams.get("addRepo");
    if (!link) return;
    untrack(() => {
      tab = "extensions";
      newRepo = link;
      fromLink = true;
      showGuide = true;
      addMsg = null;
      goto("/browse?kind=manga", { replaceState: true, keepFocus: true, noScroll: true });
    });
  });

  // "Sources to install" in the novel list opens this tab.
  $effect(() => {
    if (page.url.searchParams.get("tab") !== "extensions") return;
    untrack(() => {
      tab = "extensions";
      goto("/browse?kind=manga", { replaceState: true, keepFocus: true, noScroll: true });
    });
  });

  onMount(async () => {
    status = await mangaApi.status();
    cached = await mangaApi.sourcesCached();
  });

  $effect(() => {
    if (tab === "extensions" && status?.installed && installed === null && !loading) loadExtensions();
  });

  async function loadExtensions() {
    loading = true;
    try {
      const [inst, repo] = await Promise.all([
        mangaApi.extensions(),
        settings.values.mangaRepos.length ? mangaApi.repoList(settings.values.mangaRepos) : Promise.resolve({ extensions: [], errors: [] }),
      ]);
      installed = inst;
      available = repo.extensions;
      repoErrors = repo.errors;
      cached = await mangaApi.sourcesCached();
    } catch (e) {
      toast(errorText(e), undefined, 8000);
      installed = [];
      available = [];
    } finally {
      loading = false;
    }
  }

  // Smart paste: accept a repo's index link, its folder, its GitHub page or an "Add to Mihon"
  // link, try each likely URL, and add the first that really lists extensions.
  let adding = $state(false);
  let addMsg = $state<{ ok: boolean; text: string } | null>(null);
  let showGuide = $state(false);

  async function addRepo(e: Event) {
    e.preventDefault();
    if (adding) return;
    const candidates = repoCandidates(newRepo);
    if (!candidates.length) {
      addMsg = { ok: false, text: "That doesn't look like a link. Copy the repo's link from its website or GitHub page and paste it here." };
      return;
    }
    if (isSameRepo(newRepo, settings.values.mangaRepos)) {
      addMsg = { ok: false, text: "You've already added this repo." };
      return;
    }
    adding = true;
    addMsg = null;
    try {
      let lastError = "";
      for (const c of candidates) {
        const res = await mangaApi.repoList([c]).catch((err) => ({ extensions: [], errors: [errorText(err)] }));
        if (res.extensions.length) {
          settings.set("mangaRepos", [...settings.values.mangaRepos, c]);
          addMsg = { ok: true, text: `Added. ${res.extensions.length} extension${res.extensions.length === 1 ? "" : "s"} found: install the ones for the sites you read below.` };
          newRepo = "";
          installed = null; // reload
          return;
        }
        lastError = res.errors[0] ?? lastError;
      }
      addMsg = {
        ok: false,
        text: /dns|connect|timed? ?out|network|offline/i.test(lastError)
          ? "Couldn't reach that link. Check your internet connection and try again."
          : "That link didn't lead to an extension repo. Make sure you copied the repo's link (it often ends in index.min.json), not the address of a manga site.",
      };
    } finally {
      adding = false;
    }
  }

  function removeRepo(url: string) {
    settings.set("mangaRepos", settings.values.mangaRepos.filter((r) => r !== url));
    installed = null;
  }

  // An extension whose signing key isn't trusted yet: kept, not loaded, until the user trusts it.
  let trustAsk = $state<InstalledExtension | null>(null);
  let trustOpen = $state(false);
  async function trust() {
    const e = trustAsk;
    if (!e) return;
    trustOpen = false;
    busy[e.pkgName] = true;
    try {
      installed = await mangaApi.trust(e.pkgName);
      cached = await mangaApi.sourcesCached();
      const now = installed.find((x) => x.pkgName === e.pkgName);
      toast(now?.error ? `Couldn't load ${cleanName(e.name)}: ${now.error}` : `${cleanName(e.name)} is trusted and loaded`);
    } catch (err) {
      toast(`Couldn't trust ${cleanName(e.name)}: ${errorText(err)}`, undefined, 9000);
    } finally {
      busy[e.pkgName] = false;
    }
  }
  /** A signing key's fingerprint, short enough to read and compare. */
  const shortKey = (h: string | null) => (h ? h.slice(0, 8).match(/.{4}/g)!.join(" ") : "unknown");

  async function install(e: RepoExtension) {
    busy[e.pkg] = true;
    try {
      const ext = await mangaApi.install(e);
      toast(
        ext.trusted === false
          ? `Installed ${ext.name}, but it isn't signed by its repo's key, so it isn't loaded. Check it under Installed.`
          : `Installed ${ext.name} ${ext.versionName}`,
        undefined,
        ext.trusted === false ? 9000 : undefined,
      );
      await loadExtensions();
    } catch (err) {
      toast(`Couldn't install ${e.name}: ${errorText(err)}`, undefined, 9000);
    } finally {
      busy[e.pkg] = false;
    }
  }

  async function uninstall(pkg: string, name: string) {
    busy[pkg] = true;
    try {
      await mangaApi.uninstall(pkg);
      toast(`Removed ${name}`);
      await loadExtensions();
    } catch (err) {
      toast(errorText(err));
    } finally {
      busy[pkg] = false;
    }
  }

  const q = $derived(filter.trim().toLowerCase());

  // Languages: only sources in the chosen ones are listed (see mangaSourceFilter).
  const langs = $derived(new Set(settings.values.mangaLanguages ?? ["en"]));
  const langOk = (lang: string) => langs.has(lang.toLowerCase());
  const sourceShown = $derived(mangaSourceFilter(cached, settings.values.mangaLanguages));
  let showLangs = $state(false);
  const presentLangs = $derived(
    [...new Set([...Object.values(cached).map((s) => s.lang.toLowerCase()), ...(available ?? []).map((e) => e.lang.toLowerCase())])].sort(
      (a, b) => (a === "all" ? -1 : b === "all" ? 1 : langName(a).localeCompare(langName(b))),
    ),
  );
  const displayNames = (() => {
    try {
      return new Intl.DisplayNames([navigator.language || "en"], { type: "language" });
    } catch {
      return null;
    }
  })();
  function langName(code: string): string {
    if (code === "all") return "All languages";
    if (code === "other") return "Other";
    try {
      return displayNames?.of(code) ?? code.toUpperCase();
    } catch {
      return code.toUpperCase();
    }
  }
  function toggleLang(code: string) {
    const next = new Set(langs);
    if (next.has(code)) next.delete(code);
    else next.add(code);
    settings.set("mangaLanguages", [...next]);
  }

  const langLabel = $derived(
    presentLangs.filter((l) => langs.has(l)).map(langName).join(", ") || "Choose languages",
  );
  const sources = $derived(
    Object.entries(cached)
      .map(([id, s]) => ({ id, ...s }))
      .filter((s) => sourceShown(s))
      .filter((s) => !q || s.name.toLowerCase().includes(q))
      .sort((a, b) => a.name.localeCompare(b.name) || a.lang.localeCompare(b.lang)),
  );
  // The local source (Android) is special: always first, on its own, outside languages and pins.
  const local = $derived(sources.find((s) => s.id === LOCAL_SOURCE_ID));
  const others = $derived(sources.filter((s) => s.id !== LOCAL_SOURCE_ID));
  // The chosen folder's name, shown on the local card ("" = none chosen yet, null = not loaded)
  let localFolder = $state<string | null>(null);
  onMount(() => {
    mangaApi.localFolder().then((f) => (localFolder = f ?? "")).catch(() => (localFolder = ""));
  });
  const hasExtensionSources = $derived(Object.keys(cached).some((id) => id !== LOCAL_SOURCE_ID));
  const split = $derived(splitPinned(others, settings.values.pinnedSources));
  const installedByPkg = $derived(new Map((installed ?? []).map((e) => [e.pkgName, e])));
  const shownAvailable = $derived(
    (available ?? [])
      .filter((e) => settings.values.mangaShowNsfw || !e.nsfw)
      .filter((e) => langOk(e.lang) || e.lang.toLowerCase() === "all")
      .filter((e) => !q || e.name.toLowerCase().includes(q))
      .sort((a, b) => a.name.localeCompare(b.name)),
  );
  const updates = $derived(
    (available ?? []).filter((e) => {
      const i = installedByPkg.get(e.pkg);
      return i && newerVersion(e.version, i.versionName);
    }),
  );
  const cleanName = (n: string) => n.replace(/^Tachiyomi:\s*/, "");
</script>

{#snippet sourceRow(s: (typeof sources)[number])}
          <li>
            <a class="row" href="/browse/manga/{s.id}">
              {#if s.id === LOCAL_SOURCE_ID}
                <span class="local-icon"><Icon name="folder" size={22} /></span>
              {:else}
                <SourceIcon url={s.baseUrl ? `https://www.google.com/s2/favicons?sz=64&domain=${new URL(s.baseUrl).hostname}` : null} />
              {/if}
              <div class="text">
                <div class="body-large">{s.name}</div>
                <div class="body-small muted">{s.id === LOCAL_SOURCE_ID ? "Manga files on this phone" : s.lang.toUpperCase()}</div>
              </div>
              <div class="actions">
                {#if s.id !== LOCAL_SOURCE_ID}<button
                  class="icon-btn pin"
                  class:on={isPinned(s.id)}
                  title={isPinned(s.id) ? "Unpin" : "Pin to the top"}
                  onclick={(e) => { e.preventDefault(); e.stopPropagation(); togglePin(s.id); }}
                ><Icon name="keep" size={20} fill={isPinned(s.id)} /></button>{/if}
                <button class="btn text" onclick={(e) => { e.preventDefault(); e.stopPropagation(); goto(`/browse/manga/${s.id}?tab=popular`); }}>Popular</button>
                {#if s.supportsLatest}
                  <button class="btn text" onclick={(e) => { e.preventDefault(); e.stopPropagation(); goto(`/browse/manga/${s.id}?tab=latest`); }}>Latest</button>
                {/if}
              </div>
            </a>
          </li>
{/snippet}

<div class="tabs">
  <button class:on={tab === "sources"} onclick={() => (tab = "sources")}>Sources</button>
  <button class:on={tab === "extensions"} onclick={() => (tab = "extensions")}>
    Extensions {#if updates.length}<span class="badge">{updates.length}</span>{/if}
  </button>
  {#if switcher}{@render switcher()}{/if}
</div>

{#snippet langBar()}
  <div class="lang-bar">
    <button class="lang-pill" class:open={showLangs} onclick={() => (showLangs = !showLangs)} aria-expanded={showLangs}>
      <Icon name="language" size={16} />
      <span class="lang-label">{langLabel}</span>
      <Icon name={showLangs ? "keyboard_arrow_up" : "keyboard_arrow_down"} size={18} />
    </button>
  </div>
  {#if showLangs}
    <div class="lang-chips">
      {#each presentLangs as l (l)}
        <button class="chip" class:on={langs.has(l)} onclick={() => toggleLang(l)}>{#if langs.has(l)}<Icon name="check" size={16} />{/if}{langName(l)}</button>
      {/each}
    </div>
  {/if}
{/snippet}

<div class="scroll">
  {#if status && !status.installed}
    <div class="empty">
      <div class="face">(・o・)</div>
      <div class="body-large">The manga add-on isn't installed</div>
      <div class="body-small">Manga uses Mihon extensions, which need the manga engine. Turn it on in More → Manga.</div>
      <a class="btn tonal" href="/more">Open More</a>
    </div>
  {:else if tab === "sources"}
    {#if !isIOS && status}
      <MissingSources
        kind="manga"
        installed={cached}
        onchange={async () => { cached = await mangaApi.sourcesCached(); installed = null; }}
        onextensions={() => (tab = "extensions")}
      />
    {/if}
    {#if local}
      <a class="local-card" href="/browse/manga/{local.id}">
        <span class="local-tile"><Icon name="folder" size={26} fill /></span>
        <span class="local-text">
          <span class="label-small local-kicker">On this phone</span>
          <span class="title-medium">{local.name}</span>
          <span class="body-small muted local-sub">
            {#if localFolder}<Icon name="folder_open" size={14} />{localFolder}{:else if localFolder === ""}Choose a folder with your manga files{:else}&nbsp;{/if}
          </span>
        </span>
        <Icon name="chevron_right" size={24} />
      </a>
    {/if}
    {#if hasExtensionSources}{@render langBar()}{/if}
    {#if others.length === 0 && hasExtensionSources}
      <div class="empty">
        <div class="face">(・o・;)</div>
        <div class="body-large">No sources in the chosen languages</div>
        <button class="btn tonal" onclick={() => (showLangs = true)}><Icon name="language" size={18} />Choose languages</button>
      </div>
    {:else if others.length === 0}
      <div class="empty">
        <div class="face">(・o・;)</div>
        <div class="body-large">No manga sources yet</div>
        <button class="btn tonal" onclick={() => (tab = "extensions")}><Icon name="extension" size={18} />Get extensions</button>
      </div>
    {:else}
      {#if split.pinned.length}
        <h2 class="section label-large">Pinned</h2>
        <ul class="list">
          {#each split.pinned as s (s.id)}{@render sourceRow(s)}{/each}
        </ul>
        <h2 class="section label-large">All sources</h2>
      {/if}
      <ul class="list">
        {#each split.rest as s (s.id)}{@render sourceRow(s)}{/each}
      </ul>
    {/if}
  {:else}
    <section class="repos">
      <div class="repos-head">
        <h2 class="label-large">Extension repos</h2>
        {#if settings.values.mangaRepos.length}
          <button class="btn text small" onclick={() => (showGuide = !showGuide)}>{showGuide ? "Hide help" : "How does this work?"}</button>
        {/if}
      </div>

      {#if !settings.values.mangaRepos.length || showGuide}
        <div class="guide">
          <p class="body-medium lead">Manga in Kizuna comes from <b>extensions</b>: small add-ons, one per manga site. Extensions are shared in <b>repos</b>, lists made by the community. Kizuna doesn't come with any, so you add the ones you trust.</p>
          <ol class="steps body-medium">
            <li><span class="num">1</span><div><b>Find a repo.</b> {isAndroid ? "Repos are made for Mihon, and Kizuna uses the same ones." : "Repos are made for Mihon, the manga app for Android, and Kizuna uses the same ones."} Each has a website or GitHub page with its link; the community or friends you read with can point you to one. New to this? <button class="link" onclick={() => openUrl("https://mihon.app/docs/guides/getting-started#adding-sources")}>Mihon's getting-started guide</button> explains how repos work.</div></li>
            <li><span class="num">2</span><div><b>Copy its link and paste it below.</b> The repo's link, its GitHub page or its "Add to Mihon" link all work. Kizuna checks it before adding it.</div></li>
            <li><span class="num">3</span><div><b>Install an extension</b> for each site you read from the list that appears, then find it under <b>Sources</b>.</div></li>
          </ol>
          <p class="body-small warn"><Icon name="info" size={16} /> Only add repos you trust: an extension runs inside the app and could contain malware. Repos and extensions are made by other people, not by Kizuna.</p>
          {#if isAndroid}
            <p class="body-small muted">Coming from Mihon? Add the same repo links (in Mihon: More → Settings → Browse → Extension repos), or import a backup from More → Library.</p>
          {:else}
            <p class="body-small muted">Already use Mihon or Kizuna on your phone? Use the same repo links (Mihon: More → Settings → Browse → Extension repos), or import your phone backup from More → Library.</p>
          {/if}
        </div>
      {/if}

      {#each settings.values.mangaRepos as r}
        <div class="repo-row body-small"><Icon name="folder" size={18} /><span class="url">{r}</span>
          <button class="icon-btn" title="Remove repo" onclick={() => removeRepo(r)}><Icon name="delete" size={18} /></button></div>
      {/each}
      <form class="add" onsubmit={addRepo}>
        <input class="text-field" placeholder="Paste a repo link" bind:value={newRepo} oninput={() => (addMsg = null)} disabled={adding} />
        <button class="btn tonal" type="submit" disabled={adding || !newRepo.trim()}>
          {#if adding}<Icon name="refresh" size={18} class="spin" />Checking…{:else}<Icon name="add" size={18} />Add{/if}
        </button>
      </form>
      {#if fromLink && newRepo && !addMsg}<p class="body-small add-msg">A link asked to add this repo. Tap Add if you trust it.</p>{/if}
      {#if addMsg}<p class="body-small add-msg" class:ok={addMsg.ok} class:err={!addMsg.ok}>{addMsg.text}</p>{/if}
      {#each repoErrors as err}<p class="body-small err">{err}</p>{/each}
    </section>

    {#if loading}
      <div class="empty small"><div class="spinner"></div><div class="body-small">{isAndroid ? "Loading extensions…" : "Starting the manga engine…"}</div></div>
    {:else}
      {#if installed?.length}
        <h2 class="section label-large">Installed</h2>
        <ul class="list">
          {#each installed as e (e.pkgName)}
            {@const repoEntry = (available ?? []).find((a) => a.pkg === e.pkgName)}
            {@const hasUpdate = repoEntry && newerVersion(repoEntry.version, e.versionName)}
            <li class="row" class:problem={e.trusted === false || !!e.error}>
              <SourceIcon url={repoEntry?.iconUrl} />
              <div class="text">
                <div class="body-large">{cleanName(e.name)} {#if e.nsfw}<span class="nsfw label-small">18+</span>{/if}</div>
                {#if e.error}
                  <div class="body-small status err"><Icon name="error" size={16} /><span>Couldn't load: {e.error}</span></div>
                {:else if e.trusted === false}
                  <div class="body-small status untrusted"><Icon name="security" size={16} /><span>Untrusted · signed by an unknown key ({shortKey(e.signatureHash)})</span></div>
                {:else}
                  <div class="body-small muted">{e.lang.toUpperCase()} · {e.versionName}{hasUpdate ? ` → ${repoEntry?.version}` : ""} · {e.sources.length} source{e.sources.length === 1 ? "" : "s"}</div>
                {/if}
              </div>
              {#if busy[e.pkgName]}<div class="spinner tiny"></div>
              {:else}
                {#if e.trusted === false && !e.error}<button class="btn tonal" onclick={() => { trustAsk = e; trustOpen = true; }}>Trust</button>
                {:else if hasUpdate && repoEntry}<button class="btn" onclick={() => install(repoEntry)}>Update</button>{/if}
                <button class="icon-btn" title="Uninstall" onclick={() => uninstall(e.pkgName, cleanName(e.name))}><Icon name="delete" /></button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}

      {#if available?.length}{@render langBar()}{/if}
      <h2 class="section label-large">
        Available
        <label class="nsfw-toggle body-small"><input type="checkbox" checked={settings.values.mangaShowNsfw}
          onchange={(ev) => settings.set("mangaShowNsfw", (ev.target as HTMLInputElement).checked)} /> Show 18+</label>
      </h2>
      {#if !settings.values.mangaRepos.length}
        <p class="body-small muted pad">Add a repo above to see extensions.</p>
      {/if}
      <ul class="list">
        {#each shownAvailable.filter((e) => !installedByPkg.has(e.pkg)) as e (e.pkg)}
          <li class="row">
            <SourceIcon url={e.iconUrl} />
            <div class="text">
              <div class="body-large">{cleanName(e.name)} {#if e.nsfw}<span class="nsfw label-small">18+</span>{/if}</div>
              <div class="body-small muted">{e.lang.toUpperCase()} · {e.version}</div>
            </div>
            {#if busy[e.pkg]}<div class="spinner tiny"></div>
            {:else}<button class="btn tonal" onclick={() => install(e)}><Icon name="download" size={18} />Install</button>{/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<Dialog bind:open={trustOpen} title="Trust {trustAsk ? cleanName(trustAsk.name) : ''}?">
  <p class="body-medium">Extensions run code inside Kizuna. This one is signed by a key that isn't from a repo you added, so it hasn't been loaded.</p>
  <p class="body-medium">Trust it only if you know where it came from. Other extensions signed with the same key will be trusted too.</p>
  <p class="body-small trust-key">Signing key: {trustAsk?.signatureHash ?? "none"}</p>
  {#snippet actions()}
    <button class="btn text" onclick={() => (trustOpen = false)}>Cancel</button>
    <button class="btn" onclick={trust}>Trust</button>
  {/snippet}
</Dialog>

<style>
  .tabs { display: flex; gap: 8px; padding: 0 24px; border-bottom: 1px solid var(--outline-variant); flex: none; }
  .tabs button { display: flex; align-items: center; gap: 8px; height: 48px; padding: 0 16px; border: none; background: none; color: var(--on-surface-variant); font-weight: 500; border-bottom: 3px solid transparent; }
  .tabs button.on { color: var(--primary); border-bottom-color: var(--primary); }
  .lang-bar { display: flex; padding: 12px 24px 4px; }
  .lang-pill { display: inline-flex; align-items: center; gap: 6px; max-width: 100%; height: 32px; padding: 0 8px 0 12px; border-radius: 8px; border: 1px solid var(--outline); background: none; color: var(--on-surface-variant); font-weight: 500; font-size: 14px; }
  .lang-pill.open { background: var(--secondary-container); border-color: transparent; color: var(--on-secondary-container); }
  .lang-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lang-chips { display: flex; flex-wrap: wrap; gap: 8px; padding: 8px 24px 12px; }
  .chip { display: inline-flex; align-items: center; gap: 4px; height: 32px; padding: 0 12px; border-radius: 8px; border: 1px solid var(--outline); background: none; color: var(--on-surface-variant); font-weight: 500; }
  .chip.on { background: var(--secondary-container); border-color: transparent; color: var(--on-secondary-container); }
  /* Phones: same compact row as the novel tabs, with the Novels/Manga switch at the end. */
  @media (max-width: 600px) {
    .tabs { gap: 0; padding: 0 12px 0 8px; align-items: center; }
    .tabs > button { padding: 0 10px; gap: 6px; }
  }
  .list { list-style: none; margin: 0; padding: 8px 12px; }
  .row { display: flex; align-items: center; gap: 16px; padding: 10px 12px; border-radius: var(--radius-m); }
  a.row:hover { background: color-mix(in srgb, var(--on-surface) 6%, transparent); }
  .text:not(.btn) { flex: 1; min-width: 0; }
  .status { display: flex; align-items: flex-start; gap: 4px; margin-top: 2px; }
  .status :global(.icon) { flex: none; margin-top: 1px; }
  .status.untrusted { color: var(--tertiary, var(--primary)); }
  .status.err { color: var(--error); }
  .trust-key { font-family: ui-monospace, monospace; overflow-wrap: anywhere; color: var(--on-surface-variant); }
  .actions { display: flex; flex: none; gap: 4px; align-items: center; }
  .pin { color: var(--on-surface-variant); }
  .pin.on { color: var(--primary); }
  .actions .btn { flex: none; width: auto; }
  .repos { margin: 16px 24px 0; padding: 16px; border-radius: var(--radius-l); background: var(--surface-container-low); }
  .repos h2 { margin: 0 0 4px; }
  .repos p { margin: 0 0 8px; }
  .repo-row { display: flex; align-items: center; gap: 8px; color: var(--on-surface); }
  .repos-head { display: grid; grid-template-columns: 1fr auto; align-items: center; gap: 8px; margin-bottom: 4px; }
  .repos-head h2 { margin: 0; }
  .btn.small { padding: 4px 10px; min-height: 0; margin-left: auto; }
  .guide { margin: 8px 0 14px; padding: 16px 18px; border-radius: var(--radius-m); background: var(--surface-container); }
  .guide b { color: var(--on-surface); font-weight: 600; }
  .guide .lead { margin: 0 0 12px; color: var(--on-surface-variant); line-height: 1.5; }
  .steps { list-style: none; margin: 0 0 12px; padding: 0; display: grid; gap: 10px; color: var(--on-surface-variant); line-height: 1.5; }
  .steps li { display: flex; gap: 12px; align-items: flex-start; }
  .num {
    flex: none; display: grid; place-items: center; width: 26px; height: 26px; border-radius: 50%;
    background: var(--primary-container); color: var(--on-primary-container); font-weight: 700; font-size: 0.8rem;
  }
  .guide p.muted { margin: 0; }
  .guide .warn { display: flex; gap: 8px; align-items: flex-start; margin: 0 0 10px; color: var(--on-surface-variant); }
  .guide .warn :global(.icon) { flex: none; margin-top: 1px; color: var(--primary); }
  .link { border: none; background: none; padding: 0; font: inherit; color: var(--primary); text-decoration: underline; cursor: pointer; }
  .add-msg { margin: 8px 0 0; }
  .add-msg.ok { color: var(--primary); }
  .url { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .add { display: flex; gap: 8px; margin-top: 8px; }
  .add .text-field { flex: 1; }
  .err { color: var(--error); word-break: break-word; }
  .section { display: flex; align-items: center; gap: 16px; margin: 20px 24px 0; color: var(--primary); }
  .nsfw-toggle { display: flex; align-items: center; gap: 6px; color: var(--on-surface-variant); font-weight: 400; }
  .nsfw { padding: 1px 6px; border-radius: 4px; background: var(--error-container); color: var(--on-error-container); vertical-align: 2px; }
  .pad { padding: 0 24px; }
  .empty.small { height: auto; padding: 24px; }
  .spinner.tiny { width: 24px; height: 24px; border-width: 3px; margin: 0 16px; }
  .local-icon { width: 40px; height: 40px; flex: none; display: grid; place-items: center; border-radius: 50%; background: var(--secondary-container); color: var(--on-secondary-container); }
  .local-card { display: flex; align-items: center; gap: 16px; margin: 12px 16px 4px; padding: 14px 12px 14px 14px; border-radius: var(--radius-l, 16px); background: var(--surface-container); color: var(--on-surface); text-decoration: none; }
  .local-card:active { background: var(--surface-container-high); }
  .local-tile { width: 48px; height: 48px; flex: none; display: grid; place-items: center; border-radius: 14px; background: var(--primary-container); color: var(--on-primary-container); }
  .local-text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .local-kicker { color: var(--primary); text-transform: uppercase; letter-spacing: 0.06em; }
  .local-sub { display: flex; align-items: center; gap: 4px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
</style>
