import { describe, expect, it } from "vitest";
import { daysAgo, formatDateWith, relativeDayWith } from "./format";

const d = (y: number, m: number, day: number, h = 12) => new Date(y, m - 1, day, h).getTime();

describe("formatDateWith", () => {
  it("fills the patterns", () => {
    const t = d(2026, 3, 7);
    expect(formatDateWith(t, "MM/dd/yy")).toBe("03/07/26");
    expect(formatDateWith(t, "dd/MM/yy")).toBe("07/03/26");
    expect(formatDateWith(t, "yyyy-MM-dd")).toBe("2026-03-07");
    expect(formatDateWith(t, "dd MMM yyyy")).toMatch(/^07 \S+ 2026$/);
    expect(formatDateWith(0, "yyyy-MM-dd")).toBe("");
  });
});

describe("relativeDayWith", () => {
  const now = d(2026, 12, 7, 9);
  it("counts calendar days", () => {
    expect(daysAgo(d(2026, 12, 6, 23), now)).toBe(1);
    expect(daysAgo(d(2026, 12, 7, 1), now)).toBe(0);
  });
  it("is relative within a week only when asked", () => {
    expect(relativeDayWith(d(2026, 12, 7, 1), "yyyy-MM-dd", true, now)).toBe("Today");
    expect(relativeDayWith(d(2026, 12, 6), "yyyy-MM-dd", true, now)).toBe("Yesterday");
    expect(relativeDayWith(d(2026, 12, 3), "yyyy-MM-dd", true, now)).toBe("4 days ago");
    expect(relativeDayWith(d(2026, 11, 20), "yyyy-MM-dd", true, now)).toBe("2026-11-20");
    expect(relativeDayWith(d(2026, 12, 7, 1), "yyyy-MM-dd", false, now)).toBe("2026-12-07");
  });
});
