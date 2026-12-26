import { describe, expect, it } from "vitest";
import { findCrop, halfViewBox, viewBox } from "./cropBorders";

/** A w x h image filled with `bg`, with a `fg` box from (x0, y0) to (x1, y1) exclusive. */
function img(w: number, h: number, bg: number, fg: number, box?: [number, number, number, number]) {
  const d = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const inBox = box && x >= box[0] && x < box[2] && y >= box[1] && y < box[3];
      const v = inBox ? fg : bg;
      d.set([v, v, v, 255], (y * w + x) * 4);
    }
  return d;
}

describe("findCrop", () => {
  it("finds white margins", () => {
    const c = findCrop(img(100, 200, 255, 60, [10, 20, 90, 180]), 100, 200);
    expect(c).toEqual({ top: 0.1, bottom: 0.1, left: 0.1, right: 0.1 });
  });
  it("finds black margins", () => {
    const c = findCrop(img(100, 100, 0, 200, [0, 30, 100, 100]), 100, 100);
    expect(c).toEqual({ top: 0.3, bottom: 0, left: 0, right: 0 });
  });
  it("leaves pages without a plain border alone", () => {
    expect(findCrop(img(50, 50, 128, 0, [10, 10, 40, 40]), 50, 50)).toEqual({ top: 0, right: 0, bottom: 0, left: 0 });
  });
  it("leaves blank pages and tiny margins alone, and caps big ones", () => {
    expect(findCrop(img(50, 50, 255, 255), 50, 50).top).toBe(0);
    expect(findCrop(img(200, 200, 255, 0, [1, 1, 199, 199]), 200, 200).left).toBe(0);
    expect(findCrop(img(100, 100, 255, 0, [45, 45, 55, 55]), 100, 100).left).toBe(0.35);
  });
});

describe("viewBox", () => {
  it("formats the crop for CSS", () => {
    expect(viewBox({ top: 0.1, right: 0, bottom: 0.05, left: 0.125 })).toBe("inset(10% 0% 5% 12.5%)");
    expect(viewBox({ top: 0, right: 0, bottom: 0, left: 0 })).toBeNull();
    expect(viewBox(undefined)).toBeNull();
  });
});

describe("halfViewBox", () => {
  it("splits the whole page down the middle", () => {
    expect(halfViewBox(undefined, "left")).toBe("inset(0% 50% 0% 0%)");
    expect(halfViewBox(undefined, "right")).toBe("inset(0% 0% 0% 50%)");
  });
  it("splits the cropped content, keeping the crop", () => {
    const c = { top: 0.1, right: 0.2, bottom: 0.05, left: 0 };
    expect(halfViewBox(c, "left")).toBe("inset(10% 60% 5% 0%)");
    expect(halfViewBox(c, "right")).toBe("inset(10% 20% 5% 40%)");
  });
});
