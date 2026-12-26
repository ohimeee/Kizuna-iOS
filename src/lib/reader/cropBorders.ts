// Crop borders (paged manga reader): finds the plain white or black margins around a scanned
// page so the page can be shown without them (CSS object-view-box). Works on a small downscaled
// copy of the page; the result is fractions of the page's width / height.

export interface Crop {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

const NONE: Crop = { top: 0, right: 0, bottom: 0, left: 0 };
/** How far a pixel may stray from the border colour (0-255 per channel). */
const TOLERANCE = 28;
/** Never take more than this off one side (a mostly-blank page stays a page). */
const MAX_SIDE = 0.35;
/** Below this, a margin isn't worth cropping. */
const MIN_SIDE = 0.01;

/** The margins of an RGBA image (`data` is width * height * 4 bytes). */
export function findCrop(data: Uint8ClampedArray | Uint8Array, width: number, height: number): Crop {
  if (width < 8 || height < 8) return NONE;
  const at = (x: number, y: number) => (y * width + x) * 4;
  // The border colour: the top-left pixel, if it's near white or near black.
  const c = at(0, 0);
  const [r, g, b] = [data[c], data[c + 1], data[c + 2]];
  const light = r > 220 && g > 220 && b > 220;
  const dark = r < 35 && g < 35 && b < 35;
  if (!light && !dark) return NONE;
  const plain = (x: number, y: number) => {
    const i = at(x, y);
    return Math.abs(data[i] - r) <= TOLERANCE && Math.abs(data[i + 1] - g) <= TOLERANCE && Math.abs(data[i + 2] - b) <= TOLERANCE;
  };
  // A row / column counts as border when at most 0.5 % of it strays (scanner dust, jpeg noise).
  const rowPlain = (y: number) => {
    let off = 0;
    for (let x = 0; x < width; x++) if (!plain(x, y) && ++off > width * 0.005) return false;
    return true;
  };
  const colPlain = (x: number, y0: number, y1: number) => {
    let off = 0;
    for (let y = y0; y < y1; y++) if (!plain(x, y) && ++off > (y1 - y0) * 0.005) return false;
    return true;
  };
  let top = 0;
  while (top < height && rowPlain(top)) top++;
  if (top === height) return NONE; // a blank page
  let bottom = height - 1;
  while (bottom > top && rowPlain(bottom)) bottom--;
  let left = 0;
  while (left < width && colPlain(left, top, bottom + 1)) left++;
  let right = width - 1;
  while (right > left && colPlain(right, top, bottom + 1)) right--;
  const side = (px: number, size: number) => {
    const f = px / size;
    return f < MIN_SIDE ? 0 : Math.min(MAX_SIDE, f);
  };
  return {
    top: side(top, height),
    bottom: side(height - 1 - bottom, height),
    left: side(left, width),
    right: side(width - 1 - right, width),
  };
}

/** The CSS `object-view-box` for a crop ("none" when there's nothing to take off). */
export function viewBox(c: Crop | undefined): string | null {
  if (!c || (!c.top && !c.right && !c.bottom && !c.left)) return null;
  const p = (f: number) => `${+(f * 100).toFixed(2)}%`;
  return `inset(${p(c.top)} ${p(c.right)} ${p(c.bottom)} ${p(c.left)})`;
}

/** One half of a wide page (Split wide pages), within its crop: `side` "left" or "right" of the
 *  cropped content, as an object-view-box inset. */
export function halfViewBox(c: Crop | undefined, side: "left" | "right"): string {
  const { top, right, bottom, left } = c ?? { top: 0, right: 0, bottom: 0, left: 0 };
  const mid = left + (1 - left - right) / 2;
  const p = (f: number) => `${+(f * 100).toFixed(2)}%`;
  return side === "left" ? `inset(${p(top)} ${p(1 - mid)} ${p(bottom)} ${p(left)})` : `inset(${p(top)} ${p(right)} ${p(bottom)} ${p(mid)})`;
}
