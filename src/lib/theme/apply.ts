import { THEMES } from "./themes";
import type { ThemeMode } from "../settings.svelte";

export function systemPrefersDark(): boolean {
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function isDark(mode: ThemeMode): boolean {
  return mode === "dark" || (mode === "system" && systemPrefersDark());
}

/** Roles that turn grey in dark mode: every surface and background, their text, and outlines. */
const NEUTRAL_IN_DARK = /^(background|on-background|surface(?!-tint).*|on-surface.*|inverse-on-surface|outline.*)$/;

/** The grey with the colour's perceived lightness (OKLab L, chroma dropped). */
export function toGrey(hex: string): string {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const lin = (c: number) => ((c /= 255) <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  const [r, g, b] = [lin(n >> 16), lin((n >> 8) & 255), lin(n & 255)];
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const mm = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const L = 0.2104542553 * l + 0.793617785 * mm - 0.0040720468 * s;
  // A grey's linear value is L³ (OKLab is cube-root based); back to sRGB.
  const y = L ** 3;
  const v = Math.round(255 * (y <= 0.0031308 ? 12.92 * y : 1.055 * y ** (1 / 2.4) - 0.055));
  const h = Math.max(0, Math.min(255, v)).toString(16).padStart(2, "0");
  return `#${h}${h}${h}`;
}

/** Writes the theme's Material 3 roles as CSS variables (`--primary`, `--on-surface`, ...). */
export function applyTheme(themeId: string, mode: ThemeMode, pureBlack: boolean) {
  const theme = THEMES.find((t) => t.id === themeId) ?? THEMES[0];
  const dark = isDark(mode);
  const scheme = { ...(dark ? theme.dark : theme.light) };
  if (dark) {
    // Dark mode: backgrounds, panels and sheets are neutral greys (some themes' surfaces were navy
    // or purple); only accents and selections keep the theme's colour.
    for (const [k, v] of Object.entries(scheme)) if (NEUTRAL_IN_DARK.test(k)) scheme[k] = toGrey(v);
  }
  if (dark && pureBlack) {
    // Same idea as Mihon's AMOLED mode: black backgrounds, containers stay distinguishable.
    for (const k of ["background", "surface", "surface-container-lowest", "surface-container-low"]) scheme[k] = "#000000";
    scheme["surface-container"] = "#0c0c0c";
    scheme["surface-variant"] = "#0c0c0c";
  }
  const root = document.documentElement;
  for (const [k, v] of Object.entries(scheme)) root.style.setProperty(`--${k}`, v);
  root.dataset.dark = String(dark);
  root.style.colorScheme = dark ? "dark" : "light";
}
