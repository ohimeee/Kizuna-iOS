// Manga reader tap zones, after Mihon's navigation layouts. x and y are 0..1 across the screen.
// "prev" / "next" mean earlier / later in the chapter whatever the reading direction; "left" /
// "right" are sides of the screen, which the paged reader maps through its direction.

export type TapLayout = "lshaped" | "kindle" | "edge" | "rightLeft" | "off";
export type TapInvert = "none" | "horizontal" | "vertical" | "both";
export type TapRegion = "prev" | "next" | "left" | "right" | "menu";

export const TAP_LAYOUTS: [TapLayout, string][] = [
  ["rightLeft", "Left and right"],
  ["lshaped", "L-shaped"],
  ["kindle", "Kindle-ish"],
  ["edge", "Edge"],
  ["off", "Off"],
];

type Rect = [x0: number, y0: number, x1: number, y1: number, region: TapRegion];
const T = 1 / 3;
const T2 = 2 / 3;

const LAYOUTS: Record<TapLayout, Rect[]> = {
  // Top band and left middle go back; right middle and bottom band go on; the centre opens the menu.
  lshaped: [[0, 0, 1, T, "prev"], [0, T, T, T2, "prev"], [T2, T, 1, T2, "next"], [0, T2, 1, 1, "next"]],
  // Top band opens the menu; below it, the left third goes back and the rest goes on.
  kindle: [[0, 0, 1, T, "menu"], [0, T, T, 1, "prev"], [T, T, 1, 1, "next"]],
  // Both side edges go on; the bottom of the middle column goes back.
  edge: [[0, 0, T, 1, "next"], [T2, 0, 1, 1, "next"], [T, T2, T2, 1, "prev"]],
  rightLeft: [[0, 0, T, 1, "left"], [T2, 0, 1, 1, "right"]],
  off: [],
};

export function tapRegion(layout: TapLayout, invert: TapInvert, x: number, y: number): TapRegion {
  if (invert === "horizontal" || invert === "both") x = 1 - x;
  if (invert === "vertical" || invert === "both") y = 1 - y;
  for (const [x0, y0, x1, y1, r] of LAYOUTS[layout] ?? []) if (x >= x0 && x < x1 && y >= y0 && y < y1) return r;
  return "menu";
}

/** The layout's regions for drawing the overlay that shows where to tap (inversion applied). */
export function tapRects(layout: TapLayout, invert: TapInvert): Rect[] {
  const h = invert === "horizontal" || invert === "both";
  const v = invert === "vertical" || invert === "both";
  return (LAYOUTS[layout] ?? []).map(([x0, y0, x1, y1, r]) => [h ? 1 - x1 : x0, v ? 1 - y1 : y0, h ? 1 - x0 : x1, v ? 1 - y0 : y1, r]);
}
