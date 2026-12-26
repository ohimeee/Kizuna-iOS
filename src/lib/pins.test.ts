import { describe, expect, it } from "vitest";
import { splitPinned } from "./pins";

describe("splitPinned", () => {
  it("puts pinned sources first in list order", () => {
    const list = [{ id: "a" }, { id: "b" }, { id: "c" }];
    expect(splitPinned(list, ["c", "a"])).toEqual({ pinned: [{ id: "a" }, { id: "c" }], rest: [{ id: "b" }] });
    expect(splitPinned(list, []).rest).toBe(list);
  });
});
