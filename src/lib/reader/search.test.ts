import { describe, expect, it } from "vitest";
import { findMatches, isSearchable, MAX_SEARCH_MATCHES, paragraphHighlights } from "./search";
import { paragraphHtml, paragraphText } from "./richtext";

describe("isSearchable", () => {
  it("needs three characters unless the query has punctuation", () => {
    expect(isSearchable("")).toBe(false);
    expect(isSearchable("ab")).toBe(false);
    expect(isSearchable("abc")).toBe(true);
    expect(isSearchable('"')).toBe(true);
    expect(isSearchable("—")).toBe(true);
  });
});

describe("findMatches", () => {
  it("finds case-insensitive and overlapping hits across paragraphs", () => {
    expect(findMatches(["The cat", "no", "CAT cat"], "cat")).toEqual([
      { paragraph: 0, offset: 4, length: 3 },
      { paragraph: 2, offset: 0, length: 3 },
      { paragraph: 2, offset: 4, length: 3 },
    ]);
    expect(findMatches(["aaaa"], "aa").map((m) => m.offset)).toEqual([0, 1, 2]);
  });
  it("treats regex characters literally", () => {
    expect(findMatches(["a.b axb (x)"], "a.b")).toHaveLength(1);
    expect(findMatches(["a.b axb (x)"], "(x)")).toHaveLength(1);
  });
  it("stops at the cap", () => {
    expect(findMatches(["x".repeat(MAX_SEARCH_MATCHES + 50)], "x")).toHaveLength(MAX_SEARCH_MATCHES);
  });
});

describe("highlights", () => {
  it("marks hits in rendered text offsets, inside source formatting", () => {
    const html = "Say <b>hello</b> &amp; hello";
    const text = paragraphText(html);
    expect(text).toBe("Say hello & hello");
    const matches = findMatches([text], "hello");
    const marks = paragraphHighlights(matches, 0, matches[1].offset);
    expect(paragraphHtml(html, false, marks)).toBe(
      'Say <b><mark class="hit">hello</mark></b> &amp; <mark class="hit active">hello</mark>',
    );
  });
  it("combines with bionic reading", () => {
    expect(paragraphHtml("reading", true, [{ start: 2, end: 5, active: false }])).toBe(
      '<b class="bionic">re</b><mark class="hit"><b class="bionic">a</b></mark><mark class="hit">di</mark>ng',
    );
  });
  it("leaves output unchanged without highlights", () => {
    expect(paragraphHtml("<i>a</i> b", false, [])).toBe("<i>a</i> b");
  });
});
