import { describe, expect, it } from "vitest";
import { tapRects, tapRegion } from "./tapZones";

describe("tapRegion", () => {
  it("L-shaped: top and left go back, right and bottom go on, centre is the menu", () => {
    expect(tapRegion("lshaped", "none", 0.5, 0.1)).toBe("prev");
    expect(tapRegion("lshaped", "none", 0.1, 0.5)).toBe("prev");
    expect(tapRegion("lshaped", "none", 0.9, 0.5)).toBe("next");
    expect(tapRegion("lshaped", "none", 0.5, 0.9)).toBe("next");
    expect(tapRegion("lshaped", "none", 0.5, 0.5)).toBe("menu");
  });

  it("left and right keeps the sides for the reader to map", () => {
    expect(tapRegion("rightLeft", "none", 0.1, 0.9)).toBe("left");
    expect(tapRegion("rightLeft", "none", 0.9, 0.1)).toBe("right");
    expect(tapRegion("rightLeft", "none", 0.5, 0.1)).toBe("menu");
  });

  it("kindle, edge and off", () => {
    expect(tapRegion("kindle", "none", 0.1, 0.1)).toBe("menu");
    expect(tapRegion("kindle", "none", 0.1, 0.6)).toBe("prev");
    expect(tapRegion("kindle", "none", 0.5, 0.6)).toBe("next");
    expect(tapRegion("edge", "none", 0.05, 0.5)).toBe("next");
    expect(tapRegion("edge", "none", 0.5, 0.9)).toBe("prev");
    expect(tapRegion("edge", "none", 0.5, 0.2)).toBe("menu");
    expect(tapRegion("off", "none", 0.05, 0.05)).toBe("menu");
  });

  it("inverts across either axis", () => {
    expect(tapRegion("lshaped", "vertical", 0.5, 0.1)).toBe("next");
    expect(tapRegion("lshaped", "horizontal", 0.1, 0.5)).toBe("next");
    expect(tapRegion("kindle", "both", 0.9, 0.9)).toBe("menu");
  });

  it("overlay rects follow the inversion", () => {
    expect(tapRects("rightLeft", "horizontal").map((r) => [+r[0].toFixed(3), r[4]])).toEqual([[0.667, "left"], [0, "right"]]);
  });
});
