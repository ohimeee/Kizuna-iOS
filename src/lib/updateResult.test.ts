import { describe, expect, it } from "vitest";
import type { LibraryUpdateResult, UpdateFailure } from "./api";
import { failureText, updateMessages } from "./updateResult";

const fail = (sourceName: string | null, kind: UpdateFailure["kind"], title = "T"): UpdateFailure =>
  ({ title, sourceId: sourceName ?? "1", sourceName, kind });
const result = (over: Partial<LibraryUpdateResult>): LibraryUpdateResult =>
  ({ newChapters: 0, checked: 12, errors: [], failures: [], downloads: 0, skipped: 0, ...over });

describe("library update messages", () => {
  it("names the site that's down", () => {
    expect(failureText([fail("NovelFire", "down"), fail("NovelFire", "down")])).toBe("NovelFire is down right now. 2 titles weren't checked.");
    expect(failureText([fail("NovelFire", "noAnswer")])).toBe("NovelFire isn't answering right now. 1 title wasn't checked.");
    expect(failureText([fail(null, "other")])).toBe("A source had a problem. 1 title wasn't checked.");
  });

  it("puts several sources in one message", () => {
    const two = [fail("A", "down"), fail("A", "down"), fail("B", "notInstalled")];
    expect(failureText(two)).toBe("A is down right now, and B isn't installed. 3 titles weren't checked.");
    expect(failureText([...two, fail("C", "other")])).toBe("4 titles weren't checked: A is down right now, B isn't installed, and 1 more source had problems.");
    expect(failureText([fail("A", "offline"), fail("B", "offline")])).toBe("You seem to be offline. 2 titles weren't checked.");
  });

  it("says what was found and what failed separately on Android, and doesn't claim unchecked titles have nothing new", () => {
    const f = [fail("NovelFire", "down"), fail("NovelFire", "down")];
    const texts = (r: LibraryUpdateResult) => updateMessages(r, true).map((m) => m.text);
    expect(texts(result({ failures: f }))).toEqual(["No new chapters", "NovelFire is down right now. 2 titles weren't checked."]);
    expect(texts(result({ failures: f, checked: 2 }))).toEqual(["NovelFire is down right now. 2 titles weren't checked."]);
    expect(texts(result({ failures: f, newChapters: 3 }))).toEqual(["3 new chapters", "NovelFire is down right now. 2 titles weren't checked."]);
    expect(texts(result({}))).toEqual(["No new chapters"]);
  });

  it("stays as it was elsewhere", () => {
    expect(updateMessages(result({ errors: ["T: x"] }), false)).toEqual([{ text: "No new chapters" }, { text: "1 failed: T: x", ms: 8000 }]);
  });
});
