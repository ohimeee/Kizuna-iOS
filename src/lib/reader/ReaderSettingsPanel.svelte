<script lang="ts">
  // Reader settings, LNReader-style Reader / General tabs (same options as the Android sheet;
  // no TTS by request). A side drawer on desktop; on Android phones a bottom sheet that leaves the
  // page in view, to see what a change does (like the manga reader's, ReaderSheets.kt).
  import Icon from "$lib/components/Icon.svelte";
  import ColourSliders from "$lib/components/ColourSliders.svelte";
  import { toast } from "$lib/components/Toasts.svelte";
  import { errorText } from "$lib/api";
  import { customFontCss, customFontFile, customFonts, fontName } from "$lib/reader/customFonts.svelte";
  import { contrast, isHex } from "$lib/colour";
  import { READER_LIMITS, READER_THEMES, readerColours, settings, type ReaderFont, type ReaderTheme, type TextAlign } from "$lib/settings.svelte";
  import { isAndroid, isIOS } from "$lib/platform";
  import { sheetDrag } from "$lib/sheetDrag";

  let { onClose }: { onClose: () => void } = $props();
  let tab = $state<"reader" | "general">("reader");
  const v = $derived(settings.values);

  const themes: { id: ReaderTheme; label: string; bg: string; fg: string }[] = [
    { id: "follow", label: "System", bg: "var(--background)", fg: "var(--on-background)" },
    ...Object.entries(READER_THEMES).map(([id, c]) => ({ id: id as ReaderTheme, label: id[0].toUpperCase() + id.slice(1), ...c })),
  ];

  // ---- your own colours (Android only for now) ----
  let editing = $state<"readerCustomBg" | "readerCustomFg">("readerCustomBg");
  const custom = $derived(readerColours({ ...v, readerTheme: "custom" }));
  const hardToRead = $derived(contrast(custom.bg, custom.fg) < 3);

  function pickCustom() {
    if (v.readerTheme === "custom") return;
    if (!v.readerCustomBg) {
      // The first time, start from the colours on screen.
      const css = getComputedStyle(document.documentElement);
      const now = readerColours(v);
      const hex = (c: string, name: string, or: string) => [c, css.getPropertyValue(name).trim()].find(isHex) ?? or;
      settings.set("readerCustomBg", hex(now.bg, "--background", custom.bg));
      settings.set("readerCustomFg", hex(now.fg, "--on-background", custom.fg));
    }
    settings.set("readerTheme", "custom");
  }

  // ---- your own fonts (not on iOS yet) ----
  let fontInput = $state<HTMLInputElement>();
  let addingFont = $state(false);
  const customFont = $derived(customFontFile(v.fontFamily));
  if (!isIOS) customFonts.refresh().catch((e) => console.error("listing the reader fonts", e));

  async function addFont() {
    const file = fontInput?.files?.[0];
    if (!fontInput || !file) return;
    fontInput.value = ""; // so the same file can be picked again
    addingFont = true;
    try {
      settings.set("fontFamily", (await customFonts.add(file)) as ReaderFont);
    } catch (e) {
      toast(errorText(e));
    } finally {
      addingFont = false;
    }
  }

  async function removeFont(file: string) {
    settings.set("fontFamily", "original");
    try {
      await customFonts.remove(file);
      toast(`Removed ${fontName(file)}`);
    } catch (e) {
      toast(errorText(e));
    }
  }

  const aligns: { id: TextAlign; icon: string }[] = [
    { id: "left", icon: "format_align_left" },
    { id: "center", icon: "format_align_center" },
    { id: "justify", icon: "format_align_justify" },
    { id: "right", icon: "format_align_right" },
  ];
  const fonts: { id: ReaderFont; label: string; css: string }[] = [
    { id: "original", label: "Original", css: "var(--font-ui)" },
    { id: "serif", label: "Serif", css: "Georgia, serif" },
    { id: "sans", label: "Sans Serif", css: "Arial, sans-serif" },
    { id: "mono", label: "Monospace", css: "Consolas, monospace" },
    { id: "lora", label: "Lora", css: "Lora, serif" },
    { id: "nunito", label: "Nunito", css: "Nunito, sans-serif" },
    // Not on iOS yet.
    ...(!isIOS
      ? ([
          { id: "literata", label: "Literata", css: "Literata, serif" },
          { id: "bitter", label: "Bitter", css: "Bitter, serif" },
          { id: "atkinson", label: "Atkinson", css: "'Atkinson Hyperlegible', sans-serif" },
          { id: "dyslexic", label: "Dyslexic", css: "OpenDyslexic, sans-serif" },
        ] as const)
      : []),
  ];

  type NumKey = "fontSize" | "lineSpacing" | "contentPadding" | "autoScrollSpeed" | "columnWidth";
  function step(key: NumKey, delta: number) {
    const [min, max] = READER_LIMITS[key];
    const next = Math.round((v[key] + delta) * 10) / 10;
    settings.set(key, Math.min(max, Math.max(min, next)));
  }

  type BoolKey = "fullscreen" | "showBatteryAndTime" | "showVerticalSeekbar" | "removeExtraSpacing" | "bionicReading" | "autoScroll" | "volumeKeys" | "volumeKeysInverted" | "readerSkipRead" | "readerSkipFiltered" | "readerSkipDuplicates";
  const allToggles: { key: BoolKey; label: string; sub?: string; android?: boolean }[] = [
    { key: "fullscreen", label: "Fullscreen", sub: isAndroid ? undefined : "F11 also toggles it" },
    { key: "showBatteryAndTime", label: "Battery & time", sub: "Battery, progress and clock strip at the bottom" },
    { key: "showVerticalSeekbar", label: "Vertical seekbar" },
    { key: "removeExtraSpacing", label: "Remove extra spacing" },
    { key: "bionicReading", label: "Bionic reading" },
    { key: "autoScroll", label: "Auto-scroll", sub: isAndroid ? "Tap the page to pause and resume" : "Space pauses and resumes" },
    { key: "volumeKeys", label: "Volume keys scroll", sub: "Volume down goes down a screen", android: true },
    { key: "volumeKeysInverted", label: "Invert volume keys", android: true },
    { key: "readerSkipRead", label: "Skip read chapters", sub: "Next and previous pass over chapters you've read" },
    { key: "readerSkipFiltered", label: "Skip filtered chapters", sub: "Pass over chapters the title's chapter filters hide" },
    { key: "readerSkipDuplicates", label: "Skip duplicate chapters", sub: "Pass over other releases of the same chapter number" },
  ];
  const toggles = $derived(allToggles.filter((t) => (!t.android || isAndroid) && (t.key !== "volumeKeysInverted" || v.volumeKeys)));
</script>

{#snippet scrollSpeed()}
  <div class="row" class:under={!isIOS}>
    <span>Auto-scroll speed</span>
    <div class="stepper">
      <button class="icon-btn" onclick={() => step("autoScrollSpeed", -1)}>−</button>
      <span class="val">{v.autoScrollSpeed}</span>
      <button class="icon-btn" onclick={() => step("autoScrollSpeed", 1)}>+</button>
    </div>
  </div>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={onClose}></div>
<aside class="panel" use:sheetDrag={onClose}>
  <header>
    <div class="tabs">
      <button class:on={tab === "reader"} onclick={() => (tab = "reader")}>Reader</button>
      <button class:on={tab === "general"} onclick={() => (tab = "general")}>General</button>
    </div>
    <button class="icon-btn" title="Close" onclick={onClose}><Icon name="close" /></button>
  </header>

  <div class="body">
    {#if tab === "reader"}
      <div class="row">
        <span>Text size</span>
        <div class="stepper">
          <button class="icon-btn" onclick={() => step("fontSize", -1)}>−</button>
          <span class="val">{v.fontSize}</span>
          <button class="icon-btn" onclick={() => step("fontSize", 1)}>+</button>
        </div>
      </div>

      <div class="block">
        <span>Color</span>
        <div class="swatches">
          {#each themes as t}
            <button class="swatch" class:on={v.readerTheme === t.id} style:background={t.bg} style:color={t.fg} title={t.label} onclick={() => settings.set("readerTheme", t.id)}>
              {#if v.readerTheme === t.id}<Icon name="check" size={20} />{:else if !isIOS && t.id === "follow"}<Icon name="contrast" size={22} />{:else}Aa{/if}
            </button>
          {/each}
          {#if !isIOS}
            <button class="swatch rainbow" class:on={v.readerTheme === "custom"} title="Your own colours" aria-label="Your own colours" onclick={pickCustom}>
              <span style:background={custom.bg} style:color={custom.fg}>{#if v.readerTheme === "custom"}<Icon name="check" size={20} />{:else}Aa{/if}</span>
            </button>
          {/if}
        </div>
        {#if !isIOS && v.readerTheme === "custom"}
          <div class="seg words">
            <button class:on={editing === "readerCustomBg"} onclick={() => (editing = "readerCustomBg")}>Background</button>
            <button class:on={editing === "readerCustomFg"} onclick={() => (editing = "readerCustomFg")}>Text</button>
          </div>
          {#key editing}
            <ColourSliders
              value={editing === "readerCustomBg" ? custom.bg : custom.fg}
              ontry={(c) => (settings.values[editing] = c)}
              onpick={(c) => settings.set(editing, c)}
            />
          {/key}
          {#if hardToRead}
            <div class="body-small warn"><Icon name="warning" size={16} />These two colours are close, so the text is hard to read</div>
          {/if}
        {/if}
      </div>

      <div class="row">
        <span>Text align</span>
        <div class="seg">
          {#each aligns as a}
            <button class:on={v.textAlign === a.id} title={a.id} onclick={() => settings.set("textAlign", a.id)}><Icon name={a.icon} size={20} /></button>
          {/each}
        </div>
      </div>

      <div class="row">
        <span>Line height</span>
        <div class="stepper">
          <button class="icon-btn" onclick={() => step("lineSpacing", -0.1)}>−</button>
          <span class="val">{v.lineSpacing.toFixed(1)}</span>
          <button class="icon-btn" onclick={() => step("lineSpacing", 0.1)}>+</button>
        </div>
      </div>

      <div class="row">
        <span>Padding</span>
        <div class="stepper">
          <button class="icon-btn" onclick={() => step("contentPadding", -2)}>−</button>
          <span class="val">{v.contentPadding}</span>
          <button class="icon-btn" onclick={() => step("contentPadding", 2)}>+</button>
        </div>
      </div>

      <!-- Only does something where the column is narrower than the screen: hidden on phones. -->
      <div class="row wide-only">
        <span>Text width <span class="body-small muted">(wide screens)</span></span>
        <div class="stepper">
          <button class="icon-btn" onclick={() => step("columnWidth", -40)}>−</button>
          <span class="val">{v.columnWidth}</span>
          <button class="icon-btn" onclick={() => step("columnWidth", 40)}>+</button>
        </div>
      </div>

      <div class="block">
        <span>Font style</span>
        <div class="fonts">
          {#each fonts as f}
            <button class="chip" class:selected={v.fontFamily === f.id} style:font-family={f.css} onclick={() => settings.set("fontFamily", f.id)}><span class="font-name">{f.label}</span></button>
          {/each}
          {#if !isIOS}
            {#each customFonts.files as file (file)}
              <button class="chip" class:selected={customFont === file} style:font-family={customFontCss(file)} onclick={() => settings.set("fontFamily", `custom:${file}`)}><span class="font-name">{fontName(file)}</span></button>
            {/each}
            <button class="chip" disabled={addingFont} onclick={() => fontInput?.click()}><Icon name="add" size={16} />{addingFont ? "Adding…" : "Add font"}</button>
            <!-- No `accept`: Android's picker grays out fonts whose type the phone doesn't know. -->
            <input bind:this={fontInput} type="file" hidden onchange={addFont} />
          {/if}
        </div>
        {#if !isIOS && customFont}
          <button class="btn text remove-font" onclick={() => removeFont(customFont)}><Icon name="delete" size={18} />Remove {fontName(customFont)}</button>
        {/if}
      </div>
    {:else}
      {#each toggles as t}
        <label class="toggle">
          <span class="lbl">
            <span>{t.label}</span>
            {#if t.sub}<span class="body-small muted">{t.sub}</span>{/if}
          </span>
          <input type="checkbox" checked={v[t.key]} onchange={(e) => settings.set(t.key, (e.target as HTMLInputElement).checked)} />
          <span class="switch"></span>
        </label>
        {#if !isIOS && t.key === "autoScroll" && v.autoScroll}{@render scrollSpeed()}{/if}
      {/each}
      {#if isIOS && v.autoScroll}{@render scrollSpeed()}{/if}
      <div class="keys desktop-only">
        <div class="label-medium keys-title">Keyboard shortcuts</div>
        <dl class="body-small">
          <dt><kbd>↑</kbd><kbd>↓</kbd></dt><dd>Scroll (or the mouse wheel)</dd>
          <dt><kbd>PgUp</kbd><kbd>PgDn</kbd></dt><dd>Page up / down</dd>
          <dt><kbd>Space</kbd></dt><dd>Page down{v.autoScroll ? "; pauses auto-scroll" : ""}</dd>
          <dt><kbd>←</kbd><kbd>→</kbd></dt><dd>Previous / next chapter</dd>
          <dt><kbd>Home</kbd><kbd>End</kbd></dt><dd>Top / end of the chapter</dd>
          <dt><kbd>C</kbd></dt><dd>Chapter list</dd>
          <dt><kbd>S</kbd></dt><dd>Reader settings</dd>
          <dt><kbd>B</kbd></dt><dd>Bookmark this chapter</dd>
          <dt><kbd>F11</kbd></dt><dd>Fullscreen</dd>
          <dt><kbd>Esc</kbd></dt><dd>Close a panel, or go back</dd>
        </dl>
      </div>
    {/if}
  </div>
</aside>

<style>
  /* Belongs to the switch above it. */
  .row.under { padding-left: 16px; }
  .scrim {
    position: absolute;
    inset: 0;
    z-index: 40;
    background: rgb(0 0 0 / 0.3);
  }
  .panel {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 41;
    width: min(400px, 90vw);
    display: flex;
    flex-direction: column;
    background: var(--surface-container-low);
    color: var(--on-surface);
    box-shadow: -4px 0 16px rgb(0 0 0 / 0.3);
    animation: slide 220ms var(--ease);
  }
  /* Below the status bar / Dynamic Island on iPhones, and clear of the home indicator and the
     rounded corners in landscape (env() is 0 on desktop). */
  header {
    display: flex;
    align-items: center;
    padding: calc(8px + var(--safe-top)) calc(8px + var(--safe-right)) 8px 8px;
    border-bottom: 1px solid var(--outline-variant);
  }
  .tabs { display: flex; flex: 1; }
  .tabs button {
    flex: 1;
    height: 44px;
    border: none;
    background: none;
    font-weight: 500;
    color: var(--on-surface-variant);
    border-bottom: 3px solid transparent;
  }
  .tabs button.on { color: var(--primary); border-bottom-color: var(--primary); }
  .body {
    flex: 1;
    overflow-y: auto;
    padding: 8px calc(20px + var(--safe-right)) calc(20px + var(--safe-bottom)) 20px;
  }
  /* .row.wide-only: beats `.row { display: flex }`, which comes later in this sheet. */
  @media (max-width: 600px) {
    .row.wide-only { display: none; }
  }
  .row, .toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 56px;
  }
  .block { display: flex; flex-direction: column; gap: 10px; padding: 10px 0; }
  .stepper { display: flex; align-items: center; gap: 4px; }
  .stepper .icon-btn { font-size: 20px; color: var(--on-surface); }
  .val { min-width: 40px; text-align: center; font-variant-numeric: tabular-nums; }
  .swatches { display: flex; flex-wrap: wrap; gap: 10px; }
  .swatch {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    border-radius: 50%;
    border: 1px solid var(--outline-variant);
    font-weight: 600;
  }
  .swatch.on { box-shadow: 0 0 0 3px var(--primary); }
  /* An even, compact grid: every font button the same size, four to a row on most phones. */
  :global(html.android) .fonts { display: grid; grid-template-columns: repeat(auto-fill, minmax(74px, 1fr)); gap: 6px; }
  :global(html.android) .fonts .chip { justify-content: center; width: 100%; height: 34px; min-width: 0; padding: 0 4px; gap: 2px; font-size: 12px; }
  .font-name { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .remove-font { align-self: flex-start; }
  .rainbow { padding: 0; border: none; background: conic-gradient(#f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00); }
  .rainbow span { display: grid; place-items: center; width: 75%; height: 75%; border-radius: 50%; }
  /* Seven of them on one row, down to a 320 px wide phone. */
  /* Android and desktop: all seven swatches (with "your own") on one row. */
  :global(html.android) .swatches, :global(html:not(.mobile)) .swatches { flex-wrap: nowrap; gap: 8px; }
  :global(html.android) .swatch, :global(html:not(.mobile)) .swatch { flex: 1 1 0; min-width: 0; max-width: 48px; height: auto; aspect-ratio: 1; padding: 0; }
  .warn { display: flex; align-items: center; gap: 6px; color: var(--error); }
  .seg { display: flex; border: 1px solid var(--outline); border-radius: 20px; overflow: hidden; }
  .seg button {
    display: grid;
    place-items: center;
    width: 48px;
    height: 36px;
    border: none;
    background: none;
    color: var(--on-surface-variant);
  }
  .seg.words { align-self: flex-start; }
  .seg.words button { width: auto; padding: 0 16px; font-weight: 500; }
  .seg button + button { border-left: 1px solid var(--outline); }
  .seg button.on { background: var(--secondary-container); color: var(--on-secondary-container); }
  .fonts { display: flex; flex-wrap: wrap; gap: 8px; }
  .toggle { cursor: pointer; }
  .lbl { display: flex; flex-direction: column; }
  .toggle input { position: absolute; opacity: 0; pointer-events: none; }
  .switch {
    position: relative;
    width: 52px;
    height: 32px;
    flex: none;
    border-radius: 16px;
    background: var(--surface-container-highest);
    border: 2px solid var(--outline);
    transition: background 150ms;
  }
  .switch::after {
    content: "";
    position: absolute;
    top: 6px;
    left: 6px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--outline);
    transition: all 150ms var(--ease);
  }
  .toggle input:checked + .switch { background: var(--primary); border-color: var(--primary); }
  .toggle input:checked + .switch::after { left: 22px; top: 2px; width: 24px; height: 24px; background: var(--on-primary); }
  .keys { margin-top: 20px; padding: 14px 16px; border-radius: var(--radius-m); background: var(--surface-container); }
  .keys-title { margin-bottom: 10px; color: var(--on-surface); }
  .keys dl { display: grid; grid-template-columns: auto 1fr; gap: 9px 14px; align-items: center; margin: 0; }
  .keys dt { display: flex; gap: 4px; }
  .keys dd { margin: 0; color: var(--on-surface-variant); }
  @media (max-width: 600px) {
    :global(html.android) .scrim { background: none; }
    :global(html.android) .panel {
      top: auto;
      left: 0;
      width: auto;
      max-height: 55%;
      border-radius: var(--radius-xl) var(--radius-xl) 0 0;
      box-shadow: 0 -4px 16px rgb(0 0 0 / 0.3);
      animation-name: slide-up;
    }
    /* The same handle as Dialog.svelte. */
    :global(html.android) .panel::before {
      content: "";
      flex: none;
      align-self: center;
      width: 32px;
      height: 4px;
      margin-top: 12px;
      border-radius: 2px;
      background: var(--on-surface-variant);
      opacity: 0.4;
    }
    :global(html.android) header { padding-top: 0; }
  }
  @keyframes slide-up { from { transform: translateY(100%); } }
  @keyframes slide { from { transform: translateX(100%); } }
</style>
