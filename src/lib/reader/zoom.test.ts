import { describe, expect, it } from "vitest";
import { clampPan, scrollAfterZoom, settleStrip, stripDoubleTap, stripPinch, stripShift, swipeCommits, zoomAt } from "./zoom";

describe("zoomAt", () => {
  it("keeps the focal point fixed", () => {
    const v = zoomAt({ s: 1, x: 0, y: 0 }, 2, { x: 100, y: -50 });
    // the page point that was under (100, -50) is page offset (100, -50); now drawn at x + s*p
    expect(v.x + v.s * 100).toBeCloseTo(100);
    expect(v.y + v.s * -50).toBeCloseTo(-50);
  });
  it("is reversible", () => {
    const a = zoomAt({ s: 1, x: 0, y: 0 }, 3, { x: 40, y: 70 });
    const b = zoomAt(a, 1, { x: 40, y: 70 });
    expect(b.x).toBeCloseTo(0);
    expect(b.y).toBeCloseTo(0);
  });
  it("zooming at the centre doesn't pan", () => {
    expect(zoomAt({ s: 1, x: 0, y: 0 }, 2, { x: 0, y: 0 })).toEqual({ s: 2, x: 0, y: 0 });
  });
});

describe("clampPan", () => {
  const vp = { w: 400, h: 800 };
  it("centres a page that fits", () => {
    expect(clampPan({ s: 1, x: 50, y: -30 }, { w: 400, h: 600 }, vp)).toEqual({ s: 1, x: 0, y: 0 });
  });
  it("stops at the edges of a zoomed page", () => {
    // 400x600 at 2x = 800x1200: 200 px of slack each side horizontally, 200 vertically
    expect(clampPan({ s: 2, x: 999, y: -999 }, { w: 400, h: 600 }, vp)).toEqual({ s: 2, x: 200, y: -200 });
  });
});

describe("scrollAfterZoom", () => {
  it("keeps the content under the finger", () => {
    // content y 1000 under viewport y 200 (scrollTop 800); doubled: content y 2000 → scrollTop 1800
    expect(scrollAfterZoom(0, 800, 100, 200, 2)).toEqual({ left: 100, top: 1800 });
  });
  it("never scrolls negative", () => {
    expect(scrollAfterZoom(0, 0, 100, 100, 0.5)).toEqual({ left: 0, top: 0 });
  });
});

describe("webtoon strip zoom", () => {
  it("goes out to half size and in to 3x", () => {
    expect(stripPinch(1, 0.7)).toBeCloseTo(0.7);
    expect(stripPinch(1, 0.2)).toBe(0.5);
    expect(stripPinch(0.5, 0.5)).toBe(0.5);
    expect(stripPinch(2, 4)).toBe(3);
  });
  it("settles on exactly 1 when nearly there, and stays zoomed out otherwise", () => {
    expect(settleStrip(0.96)).toBe(1);
    expect(settleStrip(1.04)).toBe(1);
    expect(settleStrip(0.9)).toBe(0.9);
    expect(settleStrip(0.5)).toBe(0.5);
  });
  it("double tap returns to 1 from both sides, and zooms in from 1", () => {
    expect(stripDoubleTap(0.5)).toBe(1);
    expect(stripDoubleTap(2)).toBe(1);
    expect(stripDoubleTap(1)).toBe(2);
  });
});

describe("stripShift", () => {
  // Where the strip's left edge ends up with the shift applied.
  const left = (l: number, w: number, ox: number, r: number, view: number) => l + ox * (1 - r) + stripShift(l, w, ox, r, view);
  it("centres a strip narrower than the screen wherever the fingers are", () => {
    expect(left(0, 400, 50, 0.5, 400)).toBeCloseTo(100);
    expect(left(0, 400, 390, 0.5, 400)).toBeCloseTo(100);
  });
  it("follows the fingers when zooming in, without a gap at the edges", () => {
    expect(stripShift(0, 400, 100, 2, 400)).toBeCloseTo(0);
    expect(left(0, 400, 0, 2, 400)).toBeCloseTo(0);
    expect(left(-400, 800, 700, 0.6, 400)).toBeCloseTo(-80); // 480 wide: its right edge stays at the screen's
  });
  it("doesn't jump as the strip becomes narrower than the screen", () => {
    expect(left(-200, 800, 300, 0.5001, 400)).toBeCloseTo(left(-200, 800, 300, 0.4999, 400), 0);
  });
});

describe("swipeCommits", () => {
  it("commits a long drag or a flick, not a nudge", () => {
    expect(swipeCommits(120, 0.1, 400)).toBe(true);
    expect(swipeCommits(-40, 0.8, 400)).toBe(true);
    expect(swipeCommits(20, 0.8, 400)).toBe(false);
    expect(swipeCommits(60, 0.2, 400)).toBe(false);
  });
});
