<script lang="ts">
  // Pick a colour with hue, saturation and brightness sliders, like the manga reader's filter
  // colour (ReaderSheets.kt). `ontry` runs while a slider moves, `onpick` once it's let go.
  import { untrack } from "svelte";
  import { hexToHsv, hsvToHex, type Hsv } from "$lib/colour";

  let { value, ontry, onpick }: { value: string; ontry: (hex: string) => void; onpick: (hex: string) => void } = $props();

  // Kept here and not worked out from `value` each time: black and grays have no hue to go back to.
  let hsv = $state(untrack(() => hexToHsv(value)));

  const RAINBOW = "#f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00";
  const parts = $derived<{ key: keyof Hsv; label: string; max: number; track: string }[]>([
    { key: "h", label: "Hue", max: 360, track: RAINBOW },
    { key: "s", label: "Saturation", max: 1, track: `${hsvToHex({ ...hsv, s: 0 })}, ${hsvToHex({ ...hsv, s: 1 })}` },
    { key: "v", label: "Brightness", max: 1, track: `#000, ${hsvToHex({ ...hsv, v: 1 })}` },
  ]);
</script>

{#each parts as p (p.key)}
  <label class="part">
    <span>{p.label}</span>
    <input
      type="range"
      min="0"
      max={p.max}
      step={p.max / 360}
      value={hsv[p.key]}
      style:--track="linear-gradient(to right, {p.track})"
      oninput={(e) => {
        hsv[p.key] = Number(e.currentTarget.value);
        ontry(hsvToHex(hsv));
      }}
      onchange={() => onpick(hsvToHex(hsv))}
    />
  </label>
{/each}

<style>
  .part {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
  }
  .part span {
    flex: none;
    width: 80px;
  }
  input {
    flex: 1;
    min-width: 0;
    height: 32px;
    margin: 0;
    background: none;
    -webkit-appearance: none;
    appearance: none;
    touch-action: pan-y; /* sideways moves the slider, up and down still scrolls the panel */
  }
  input::-webkit-slider-runnable-track {
    height: 12px;
    border: 1px solid var(--outline-variant);
    border-radius: 6px;
    background: var(--track);
  }
  input::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 24px;
    height: 24px;
    margin-top: -7px;
    border: 3px solid var(--surface-container-low);
    border-radius: 50%;
    background: var(--primary);
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.4);
  }
</style>
