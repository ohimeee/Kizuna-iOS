// Touch zoom math for the manga reader (pure, so it can be unit-tested).
//
// Paged mode transforms the page with `translate(x, y) scale(s)` around the element's centre,
// so a point at offset p from the centre is drawn at centre + (x, y) + s * p.

export interface View {
  s: number;
  x: number;
  y: number;
}

export const MIN_SCALE = 1;
export const MAX_SCALE = 4;
export const DOUBLE_TAP_SCALE = 2.5;

export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/**
 * Zooms to scale `s` keeping the screen point `f` (offset from the element's untransformed
 * centre) over the same spot of the page.
 */
export function zoomAt(v: View, s: number, f: { x: number; y: number }): View {
  const k = s / v.s;
  return { s, x: f.x - k * (f.x - v.x), y: f.y - k * (f.y - v.y) };
}

/** Keeps a zoomed page covering the viewport: no panning past its edges, centred when smaller. */
export function clampPan(v: View, content: { w: number; h: number }, viewport: { w: number; h: number }): View {
  const mx = Math.max(0, (content.w * v.s - viewport.w) / 2);
  const my = Math.max(0, (content.h * v.s - viewport.h) / 2);
  return { s: v.s, x: clamp(v.x, -mx, mx) || 0, y: clamp(v.y, -my, my) || 0 }; // || 0: no -0
}

/**
 * Webtoon: after the strip's layout grows by factor `k`, the scroll position that keeps the
 * content under the viewport point (mx, my) in place.
 */
export function scrollAfterZoom(left: number, top: number, mx: number, my: number, k: number) {
  return { left: Math.max(0, (left + mx) * k - mx), top: Math.max(0, (top + my) * k - my) };
}

/** How far the webtoon strip zooms: out to half size, as in Android's own reader, and in to 3x. */
export const STRIP_MIN = 0.5;
export const STRIP_MAX = 3;

/** The strip's zoom while a pinch that began at `from` has spread the fingers `ratio` times. */
export const stripPinch = (from: number, ratio: number) => clamp(from * ratio, STRIP_MIN, STRIP_MAX);

/** The zoom a pinch settles on: nearly the normal size is exactly it. */
export const settleStrip = (z: number) => (Math.abs(z - 1) <= 0.05 ? 1 : z);

/** A double tap: back to the normal size from any zoom, in or out, else 2x. */
export const stripDoubleTap = (z: number) => (Math.abs(z - 1) > 0.01 ? 1 : 2);

/**
 * How far to move the strip sideways while it's drawn `r` times larger around its own x `originX`,
 * so it looks as it will once laid out: centred when narrower than the screen, else covering it.
 * `left` and `width` are the strip's before the pinch, on a screen `view` px wide.
 */
export function stripShift(left: number, width: number, originX: number, r: number, view: number): number {
  const w = width * r;
  const at = left + originX * (1 - r);
  return (w <= view ? (view - w) / 2 : clamp(at, view - w, 0)) - at;
}

/** Whether a horizontal drag of `dx` px at `speed` px/ms should turn the page. */
export function swipeCommits(dx: number, speed: number, width: number): boolean {
  return Math.abs(dx) > width * 0.25 || (Math.abs(speed) > 0.45 && Math.abs(dx) > 30);
}
