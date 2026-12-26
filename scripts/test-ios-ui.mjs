// iPhone UI test: the features shared with Android, checked by behaviour in Playwright WebKit with an
// iPhone profile and the fake backend (src/lib/dev/mockTauri.ts). Prints PASS/FAIL per check;
// screenshots (portrait and landscape) go to preview-out/ios-ui-*.png.
//   NODE_PATH="$(npm root -g)" node scripts/test-ios-ui.mjs [part of a test's name ...]
import { spawn, execSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const { webkit, devices } = require("playwright");

const only = process.argv.slice(2);
const out = "preview-out";
mkdirSync(out, { recursive: true });
const PORT = 1437;
const URL_ = `http://localhost:${PORT}`;
const vite = spawn(`npx vite dev --port ${PORT} --strictPort`, { env: { ...process.env, VITE_MOCK_IPC: "1" }, shell: true, stdio: "ignore" });

const results = [];
const PORTRAIT = { viewport: { width: 393, height: 852 }, safe: { top: 59, bottom: 34, left: 0, right: 0 } };
const LANDSCAPE = { viewport: { width: 852, height: 393 }, safe: { top: 0, bottom: 21, left: 59, right: 59 } };
// What iOS gave the app on Appetize after a turn: the margins of the way it was held before.
const TURNED = { viewport: LANDSCAPE.viewport, safe: PORTRAIT.safe };
const TURNED_BACK = { viewport: PORTRAIT.viewport, safe: LANDSCAPE.safe };

/** Runs in the page before anything else: safe areas, pictures for kimg:// URLs, touch helpers. */
function inPage({ safe, settings }) {
  window.__mockSettings = settings;
  window.__mockAnswers = {};
  const ready = () => {
    const root = document.documentElement;
    if (!root) return void setTimeout(ready);
    for (const [k, v] of Object.entries(safe)) root.style.setProperty(`--inset-${k}`, `${v}px`);
    const svg = (n) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="800" height="1200" viewBox="0 0 800 1200"><rect width="800" height="1200" fill="hsl(${n * 45} 40% 70%)"/><text x="400" y="600" font-size="160" text-anchor="middle">${n}</text></svg>`)}`;
    window.__kimg = [];
    const swap = () => {
      for (const img of document.querySelectorAll('img[src^="kimg"]')) {
        window.__kimg.push(img.src);
        const q = new URL(img.src).searchParams;
        const page = (q.get("p") ?? "").match(/\/p\/(\d+)/);
        if (page && window.__held) img.src = `/held/${page[1]}.svg`;
        else if (page) img.src = svg(Number(page[1]) + 1);
        else if (q.get("u")?.startsWith("data:")) img.src = q.get("u");
      }
    };
    new MutationObserver(swap).observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ["src"] });
  };
  ready();
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  // Desktop WebKit can't construct Touch: plain events carrying touch-like lists.
  const fire = (el, type, pts) => {
    const ev = new Event(type, { bubbles: true, cancelable: true });
    const list = pts.map((p, i) => ({ identifier: i, target: el, clientX: p.x, clientY: p.y }));
    Object.defineProperty(ev, "touches", { value: type === "touchend" ? [] : list });
    Object.defineProperty(ev, "changedTouches", { value: list });
    el.dispatchEvent(ev);
  };
  window.__t = {
    async drag(sel, x0, y0, x1, y1, { steps = 10, ms = 200, hold = 0 } = {}) {
      const el = document.querySelector(sel);
      fire(el, "touchstart", [{ x: x0, y: y0 }]);
      for (let i = 1; i <= steps; i++) {
        await wait(ms / steps);
        fire(el, "touchmove", [{ x: x0 + ((x1 - x0) * i) / steps, y: y0 + ((y1 - y0) * i) / steps }]);
      }
      await wait(hold);
      fire(el, "touchend", [{ x: x1, y: y1 }]);
    },
    async pinch(sel, cx, cy, d0, d1, { steps = 8, beforeEnd } = {}) {
      const el = document.querySelector(sel);
      const pts = (d) => [{ x: cx - d / 2, y: cy }, { x: cx + d / 2, y: cy }];
      fire(el, "touchstart", pts(d0));
      for (let i = 1; i <= steps; i++) { await wait(16); fire(el, "touchmove", pts(d0 + ((d1 - d0) * i) / steps)); }
      const seen = beforeEnd ? new Function(`return (${beforeEnd})()`)() : null;
      fire(el, "touchend", pts(d1));
      return seen;
    },
    async doubleTap(sel, x, y) {
      const el = document.querySelector(sel);
      for (let i = 0; i < 2; i++) { fire(el, "touchstart", [{ x, y }]); await wait(40); fire(el, "touchend", [{ x, y }]); await wait(80); }
    },
  };
  window.__calls = (cmd) => (window.__mockCalls ?? []).filter((c) => c.cmd === cmd).map((c) => c.args);
  let state = "visible";
  Object.defineProperty(document, "visibilityState", { get: () => state });
  window.__visible = (v) => { state = v ? "visible" : "hidden"; document.dispatchEvent(new Event("visibilitychange")); };
}

let browser;
/** One test: its own page (so tests run side by side). `answers` runs in the page and returns
 *  replacements for the fake backend's answers. */
async function test(name, { at = PORTRAIT, settings = {}, answers, path = "/library", ready }, body) {
  if (only.length && !only.some((o) => name.includes(o))) return;
  const check = (what, ok, info = "") => results.push(`${ok ? "PASS" : "FAIL"} [${name}] ${what}${ok ? "" : ` -> ${info}`}`);
  const ctx = await browser.newContext({ ...devices["iPhone 15"], viewport: at.viewport, screen: at.viewport });
  const p = await ctx.newPage();
  p.setDefaultTimeout(12_000);
  let loads = 0;
  p.on("load", () => loads++);
  let closing = false; // closing the page cuts off code it is still loading ahead
  // WebKit also reports requests it can't make as page errors (kimg:// and GitHub don't exist here).
  const blocked = /due to access control checks/;
  p.on("pageerror", (e) => closing || blocked.test(e.message) || results.push(`FAIL [${name}] page error -> ${e.message}`));
  await p.route("https://api.github.com/**", (r) => r.abort());
  await p.addInitScript(inPage, { safe: at.safe, settings });
  if (answers) await p.addInitScript(`Object.assign(window.__mockAnswers, (${answers})());`);
  // Once page transitions and slide-ins have ended (loading spinners never do).
  const shot = async (n) => {
    await p.waitForTimeout(100);
    await p.waitForFunction(() => !document.getAnimations().some((a) => a.playState === "running" && a.effect?.getComputedTiming().iterations !== Infinity));
    await p.screenshot({ path: `${out}/ios-ui-${n}.png` });
  };
  try {
    await p.goto(URL_ + path, { waitUntil: "load", timeout: 60_000 });
    await p.waitForFunction(() => !document.getElementById("splash"));
    if (ready) await p.waitForSelector(ready);
    await body({ p, check, shot, calls: (cmd) => p.evaluate((c) => window.__calls(c), cmd) });
  } catch (e) {
    results.push(`FAIL [${name}] stopped (page loads: ${loads}) -> ${e.message.split("\n").slice(0, 3).join(" ")}`);
    await shot(`failed-${name.replace(/\W+/g, "-")}`).catch(() => {});
  } finally {
    closing = true;
    await ctx.close();
  }
}
const scrollTop = (p, sel) => p.evaluate((s) => document.querySelector(s).scrollTop, sel);

const tests = [
  () => test("1 pull while loading", { path: "/reader/1014", answers: () => ({ chapter_content: () => new Promise((r) => (window.__text = () => r(Array.from({ length: 40 }, (_, i) => `<p>Paragraph ${i} of the chapter, long enough to fill a couple of lines on the phone's screen.</p>`).join("")))) }), ready: ".reader .spinner" }, async ({ p, check, calls }) => {
    await p.evaluate(() => window.__t.drag(".page", 200, 700, 200, 100));
    await p.evaluate(() => window.__t.drag(".page", 200, 100, 200, 700));
    const read = (await calls("chapter_save_progress")).filter((a) => a.markRead).length;
    check("does nothing while the chapter loads", p.url().endsWith("/1014") && read === 0, `${p.url()} saves ${read}`);
    const cmds = await p.evaluate(() => window.__mockCalls.map((c) => c.cmd));
    check("8: the text is asked for before the title", cmds.indexOf("chapter_content") < cmds.indexOf("novel_get"), cmds.join());
    await p.evaluate(() => window.__text());
    await p.waitForSelector("article");
    await p.evaluate(() => { const s = document.querySelector(".page"); s.scrollTop = s.scrollHeight; });
    await p.waitForTimeout(300);
    check("8: the next chapter is fetched ahead", (await calls("chapter_content")).some((a) => a.chapterId === 1015), JSON.stringify(await calls("chapter_content")));
    await p.evaluate(() => window.__t.drag(".page", 200, 700, 200, 100));
    await p.waitForURL(/1015$/);
    check("a pull at the end still opens the next one", true);
  }),

  () => test("2 filters", { path: "/browse/royalroad", ready: ".chips", answers: () => ({
    sources_installed: () => [{ id: "royalroad", pluginId: "royalroad", name: "Royal Road", lang: "en", baseUrl: "https://example.com", version: "1", supportsLatest: true, iconUrl: null, file: "r.js", kind: "novel", error: null,
      filters: [{ id: "status", name: "Status", options: [{ value: "", label: "All" }, { value: "done", label: "Completed" }] }, { id: "genre", name: "Genre", options: [{ value: "f", label: "Fantasy" }] }, { id: "sort", name: "Sort by", options: [{ value: "new", label: "Newest" }] }] }],
  }) }, async ({ p, check, shot, calls }) => {
    check("12: no tab bar inside a source", (await p.locator("nav.rail").count()) === 0);
    await p.getByRole("button", { name: "Filter" }).tap();
    const sheet = p.getByRole("dialog", { name: "Filter" });
    await sheet.waitFor();
    check("a source with its own \"all\" keeps it, others get Any", /All/.test(await sheet.innerText()) && /Any/.test(await sheet.innerText()), await sheet.innerText());
    await sheet.getByRole("button", { name: "Status" }).tap();
    await p.getByRole("radio", { name: "Completed" }).tap();
    await p.waitForTimeout(350);
    await shot("filters");
    await sheet.getByRole("button", { name: "Apply" }).tap();
    await p.waitForTimeout(300);
    const q = (await calls("source_browse")).at(-1).query;
    check("Apply searches with the filter", q.kind === "search" && q.filters.status === "done", JSON.stringify(q));
    check("the chip counts it", /Filter \(1\)/.test(await p.locator(".chips").innerText()), await p.locator(".chips").innerText());
  }),

  () => test("26 a source taken off the list", { path: "/browse", ready: "a.row", answers: () => {
    const src = (id, name, kind = "novel") => ({ id, pluginId: id, name, lang: "en", baseUrl: "https://example.com", version: "1.0.0", supportsLatest: true, iconUrl: null, file: `${id}.js`, kind, error: null, filters: [] });
    let installed = [src("royalroad", "Royal Road"), src("gone", "NovelFire"), src("mangadex", "MangaDex", "manga"), src("inumanga", "Inu Manga", "manga")];
    return {
      sources_installed: () => installed,
      sources_index: () => [{ id: "royalroad", name: "Royal Road", lang: "en", version: "1.0.0", fileUrl: "", iconUrl: null, kind: "novel", sourceId: "1" }, { id: "mangadex", name: "MangaDex", lang: "en", version: "1.0.0", fileUrl: "", iconUrl: null, kind: "manga", sourceId: "2" }],
      source_uninstall: ({ sourceId }) => { installed = installed.filter((s) => s.id !== sourceId); return null; },
    };
  } }, async ({ p, check, shot }) => {
    await p.getByRole("button", { name: "Extensions" }).tap();
    await p.getByText("No longer available").waitFor();
    const row = p.locator("li.row", { hasText: "NovelFire" });
    check("it still has a row, apart from the list", (await row.count()) === 1 && (await p.locator("li.row", { hasText: "Royal Road" }).count()) === 1);
    await shot("source-no-longer-available");
    await row.getByRole("button", { name: "Uninstall" }).tap();
    await p.getByText("No longer available").waitFor({ state: "detached" });
    check("and can be uninstalled", (await row.count()) === 0);
    await p.getByRole("button", { name: "Manga", exact: true }).tap();
    await p.getByText("No longer available").waitFor();
    const manga = p.locator("li.row", { hasText: "Inu Manga" });
    check("manga too, without the novel ones", (await manga.count()) === 1 && (await p.locator("li.row", { hasText: "Royal Road" }).count()) === 0);
    await manga.getByRole("button", { name: "Uninstall" }).tap();
    await p.getByText("No longer available").waitFor({ state: "detached" });
    check("a manga one can be uninstalled", (await manga.count()) === 0 && (await p.locator("li.row", { hasText: "MangaDex" }).count()) === 1);
  }),

  () => test("4 auto-scroll", { path: "/reader/1014", settings: { autoScroll: true, autoScrollSpeed: 10 }, ready: "article" }, async ({ p, check, shot }) => {
    const moves = async () => { const a = await scrollTop(p, ".page"); await p.waitForTimeout(400); return (await scrollTop(p, ".page")) - a; };
    check("scrolls by itself", (await moves()) > 20);
    await p.touchscreen.tap(180, 400);
    await p.waitForTimeout(250);
    check("a tap holds it", (await moves()) === 0);
    const t = await p.locator(".paused").innerText();
    check("says how to go on", /Tap the page to resume/.test(t), t);
    const bar = await p.locator(".chrome.bottom").evaluate((el) => getComputedStyle(el).backgroundColor);
    check("nothing shows through the bars", /^rgb\(/.test(bar), bar);
    await shot("auto-scroll-paused");
    await p.touchscreen.tap(180, 400);
    await p.waitForTimeout(250);
    check("the next tap resumes", (await moves()) > 20);
  }),

  () => test("5 toasts", { ready: ".card" }, async ({ p, check, shot }) => {
    await p.evaluate(async () => { const { toast } = await import("/src/lib/components/Toasts.svelte"); for (const t of ["One", "Two", "Two", "Three", "Three"]) toast(t); });
    await p.waitForTimeout(300);
    const texts = await p.locator(".toast").allInnerTexts();
    check("two at most, never the same twice", texts.join() === "Two,Three", texts.join());
    const [last, bar] = [await p.locator(".toast").last().boundingBox(), await p.locator("nav.rail").boundingBox()];
    check("above the tab bar", last.y + last.height <= bar.y, `${last.y + last.height} vs ${bar.y}`);
    await shot("toasts");
    await p.evaluate(() => (window.__mockAnswers.library_update = { newChapters: 2, checked: 9, errors: ["x"], downloads: 0, skipped: 0, failures: [{ title: "T", sourceId: "1", sourceName: "Royal Road", kind: "down" }] }));
    await p.evaluate(() => window.__t.drag(".scroll", 200, 200, 200, 600));
    await p.waitForTimeout(500);
    const after = (await p.locator(".toast").allInnerTexts()).join(" | ");
    check("an update says what it found and which site is down", /2 new chapters/.test(after) && /Royal Road is down right now/.test(after), after);
  }),

  () => test("6 restore", { ready: ".card", answers: () => ({
    backup_import: () => new Promise((r) => (window.__restored = () => r({ novels: 3, manga: 7, chapters: 900, history: 40, categoriesCreated: 1, repos: ["https://example.com/repo"], missingSources: [{ name: "NovelFire", kind: "novel", entries: 3 }, { name: "Aqua Manga", kind: "manga", entries: 7 }] }))),
    sources_missing: () => [{ id: "77", name: "NovelFire", kind: "novel", titles: 3 }, { id: "88", name: "Aqua Manga", kind: "manga", titles: 7 }],
    sources_index: () => [{ id: "novelfire", name: "NovelFire", lang: "en", version: "1.0.0", fileUrl: "", iconUrl: null, kind: "novel", sourceId: "77" }],
  }) }, async ({ p, check, shot, calls }) => {
    await p.evaluate(async () => { const { backupImport } = await import("/src/lib/backupImport.svelte.ts"); void backupImport.runBytes(new Uint8Array([1])); });
    const progress = p.getByRole("dialog", { name: "Restoring backup" });
    await progress.waitFor();
    await p.evaluate(() => window.__mockEmit("backup-import-progress", { done: 3, total: 10 }));
    await p.waitForTimeout(300);
    check("shows how far it is", /3 of 10 titles/.test(await progress.innerText()), await progress.innerText());
    await shot("restore-progress");
    await p.evaluate(() => window.__restored());
    const done = p.getByRole("dialog", { name: "Backup imported" });
    await done.waitFor();
    await p.waitForTimeout(350);
    const text = await done.innerText();
    check("lists novel and manga sources apart", /Novel sources[\s\S]*NovelFire[\s\S]*Manga sources[\s\S]*Aqua Manga/.test(text) && !/repo/i.test(text), text);
    await shot("restore-done");
    await done.getByRole("button", { name: "Install sources" }).tap();
    const card = p.locator("section.missing");
    await card.getByRole("button", { name: "Install" }).waitFor();
    await shot("sources-to-install-novels");
    await p.getByRole("button", { name: "Manga", exact: true }).tap();
    await card.getByText("Aqua Manga").waitFor();
    await p.waitForTimeout(200);
    const manga = await card.innerText();
    check("a manga source says it isn't available", manga.includes("Not available on iPhone. Open one of its titles and tap Migrate to move it to another source."), manga);
    check("and offers only the dismiss button", (await card.locator("li button").count()) === 1 && !/Add repo|Check/.test(manga), manga);
    const asked = [...(await calls("manga_repo_list")), ...(await calls("manga_extensions"))].length;
    check("no extension repo is asked", asked === 0, asked);
    await shot("sources-to-install-manga");
  }),

  () => test("6 migrate manga", { path: "/browse/search?kind=manga&q=Shadow&migrate=4", ready: ".migrate-banner", answers: () => ({
    source_browse: () => ({ novels: [{ id: 8, title: "Shadow Slave", url: "/m/8", cover: "https://example.com/c.jpg", favorite: false }], hasNextPage: false }),
  }) }, async ({ p, check, calls }) => {
    await p.locator(".cell a").first().waitFor();
    const asked = [...new Set((await calls("source_browse")).map((a) => a.sourceId))].sort().join();
    check("searches the installed manga sources", asked === "mangadex,webtoon", asked);
    const src = await p.evaluate(() => window.__kimg.find((u) => u.includes("c.jpg")) ?? "");
    check("21: covers go through the app", /^kimg:\/\/localhost\/i\?s=mangadex|^kimg:\/\/localhost\/i\?s=webtoon/.test(src), src);
    await p.locator(".cell a").first().tap();
    await p.getByRole("dialog").getByRole("button", { name: "Migrate" }).tap();
    await p.waitForURL(/\/novel\/8$/);
    const m = (await calls("novel_migrate"))[0];
    check("moves the title", m?.from === 4 && m?.to === 8 && m?.removeOld === true, JSON.stringify(m));
  }),

  () => test("7 automatic updates", { ready: ".card", answers: () => ({ library_update: () => ({ newChapters: 3, checked: 9, errors: [], failures: [], downloads: 0, skipped: 0 }) }) }, async ({ p, check, calls }) => {
    const n = async () => (await calls("library_update")).length;
    await p.evaluate(() => localStorage.setItem("libraryAutoUpdateAt", String(Date.now() - 2 * 86_400_000)));
    await p.evaluate(() => window.__visible(false));
    await p.waitForTimeout(200);
    check("not while hidden", (await n()) === 0, await n());
    await p.evaluate(() => window.__visible(true));
    await p.waitForTimeout(400);
    check("runs when the app comes back", (await n()) === 1, await n());
    check("and says what it found", /Library update: 3 new chapters/.test((await p.locator(".toast").allInnerTexts()).join()));
    await p.evaluate(() => window.__visible(true));
    await p.waitForTimeout(200);
    check("once a day", (await n()) === 1, await n());
  }),

  () => test("9 opens at the last read chapter", { ready: ".card" }, async ({ p, check, shot }) => {
    await p.locator('.card[href="/novel/2"]').tap();
    await p.waitForSelector(".ch-list");
    await p.waitForTimeout(500);
    const box = await p.locator(".ch", { hasText: "Chapter 21:" }).boundingBox();
    check("chapter 21 is on screen", !!box && box.y > 100 && box.y < 700, JSON.stringify(box));
    check("12: no tab bar inside a title", (await p.locator("nav.rail").count()) === 0);
    await shot("title");
    await p.getByRole("button", { name: "Select chapters" }).tap();
    await p.locator(".ch a").nth(1).tap();
    const bar = await p.locator(".sel-actions.bottom").boundingBox();
    check("12: the selection bar is clear of the home indicator", bar.y + bar.height <= 852 - 34 + 1, `${bar.y + bar.height}`);
    await shot("title-select");
  }),

  () => test("9 first load", { path: "/library", ready: ".card", answers: () => {
    const all = (n) => Array.from({ length: n }, (_, i) => ({ id: 5001 + i, novelId: 5, url: `/c/${i}`, name: `Chapter ${i + 1}`, chapterNumber: i + 1, dateUpload: 0, sourceOrder: i, read: i < 30, bookmark: false, locked: false, lastParagraph: 0, progress: i < 30 ? 100 : 0, dateFetch: 0 }));
    const novel = (initialized) => ({ id: 5, sourceId: "royalroad", url: "/n/5", title: "Reverend Insanity", cover: null, author: initialized ? "Gu Zhen Ren" : null, description: initialized ? "A story.\n".repeat(6) : null, genres: [], status: null, favorite: false, initialized, dateAdded: 0, lastUpdate: 0, kind: "novel" });
    let have = 0;
    const view = (init) => ({ novel: novel(init), chapters: all(have), categoryIds: [], source: null, downloaded: [], sourceName: "Royal Road", lastReadChapterId: have > 30 ? 5031 : null });
    window.__partial = () => { have = 25; return window.__mockEmit("chapters-partial", 5); };
    return {
      novel_get: () => view(false),
      novel_refresh: (a) => (a.first ? new Promise((r) => (window.__all = () => { have = 80; r(view(false)); })) : new Promise((r) => (window.__details = () => r(view(true))))),
    };
  } }, async ({ p, check, shot, calls }) => {
    await p.evaluate(() => document.querySelector('.card[href="/novel/5"]').click());
    await p.waitForFunction(() => window.__all && window.__details);
    check("details and chapters are asked for together", (await calls("novel_refresh")).length === 2);
    await p.evaluate(() => window.__partial());
    await p.getByText("25 chapters").waitFor();
    check("the start of the list shows, with a spinner", await p.locator(".ch-head .spinner").isVisible());
    await shot("title-partial");
    await p.evaluate(() => window.__details());
    await p.getByText("Gu Zhen Ren").waitFor();
    check("details show while chapters still load", await p.locator(".ch-head .spinner").isVisible());
    check("not scrolled yet", (await scrollTop(p, ".panes")) === 0);
    await p.evaluate(() => window.__all());
    await p.getByText("80 chapters").waitFor();
    await p.waitForTimeout(500);
    const box = await p.locator(".ch", { hasText: /Chapter 31\b/ }).boundingBox();
    check("then opens at the last read chapter", !!box && box.y > 100 && box.y < 700, JSON.stringify(box));
    check("the spinner goes", (await p.locator(".ch-head .spinner").count()) === 0);
  }),

  () => test("10 reader settings", { path: "/reader/1014", settings: { autoScroll: true, autoScrollSpeed: 1, readerTheme: "custom", readerCustomBg: "#203040", readerCustomFg: "#e8e0d0" }, answers: () => ({ reader_fonts_list: ["Merriweather.ttf"] }), ready: "article" }, async ({ p, check, shot }) => {
    await p.touchscreen.tap(180, 400);
    await p.getByRole("button", { name: /Settings/ }).tap();
    await p.waitForSelector(".panel");
    await p.waitForTimeout(350);
    const box = await p.locator(".panel").boundingBox();
    check("a bottom sheet that leaves the text in view", box.y > 852 * 0.4 && box.width === 393, JSON.stringify(box));
    const fonts = await p.locator(".fonts").innerText();
    check("all fonts, own files and Add font", /Literata[\s\S]*Bitter[\s\S]*Atkinson[\s\S]*Dyslexic[\s\S]*Merriweather[\s\S]*Add font/.test(fonts), fonts);
    check("the font file loads", await p.evaluate(() => [...document.fonts].some((f) => /Kizuna Merriweather/.test(f.family) && f.status === "loaded")));
    await shot("reader-settings");
    await p.getByRole("button", { name: "General" }).tap();
    const text = await p.locator(".panel .body").innerText();
    check("speed right under auto-scroll", /Auto-scroll\s+Tap the page to pause and resume\s+Auto-scroll speed/.test(text), text);
    check("no desktop words", !/F11|Space|Fullscreen|Volume|Battery/.test(text), text);
    await shot("reader-settings-general");
    await p.evaluate(() => window.__t.drag(".panel header", 100, 480, 100, 505, { hold: 150 }));
    await p.waitForTimeout(350);
    check("11: a short drag springs back", await p.locator(".panel").isVisible());
    await p.evaluate(() => window.__t.drag(".panel header", 100, 480, 100, 760));
    await p.waitForTimeout(450);
    check("11: a long drag closes it", (await p.locator(".panel").count()) === 0);
  }),

  () => test("11 drag a sheet", { path: "/novel/2", ready: ".ch-list" }, async ({ p, check }) => {
    await p.getByRole("button", { name: "Options" }).tap();
    await p.waitForSelector(".dialog");
    await p.waitForTimeout(350);
    await p.evaluate(() => window.__t.drag(".dialog h2", 100, 500, 100, 530, { hold: 150 }));
    await p.waitForTimeout(350);
    check("a short drag springs back", await p.locator(".dialog").isVisible());
    await p.evaluate(() => window.__t.drag(".dialog .content", 100, 500, 100, 800));
    await p.waitForTimeout(450);
    check("a long drag closes it", (await p.locator(".dialog").count()) === 0);
  }),

  () => test("13 no highlight after a tap", { path: "/more", ready: ".menu" }, async ({ p, check }) => {
    const row = p.locator(".menu label.row").first();
    await row.hover();
    const bg = await row.evaluate((el) => getComputedStyle(el).backgroundColor);
    check("a hovered row has no tint", /rgba\(0, 0, 0, 0\)|transparent/.test(bg), bg);
    await p.mouse.down();
    const pressed = await row.evaluate((el) => getComputedStyle(el).backgroundColor);
    await p.mouse.up();
    check("a pressed one does", pressed !== bg, pressed);
  }),

  () => test("15 back to Manga", { path: "/browse", ready: "a.row" }, async ({ p, check, calls }) => {
    await p.getByRole("button", { name: "Manga", exact: true }).tap();
    await p.locator("a.row", { hasText: "MangaDex" }).tap();
    await p.waitForURL(/\/browse\/mangadex/);
    await p.getByRole("button", { name: "Back" }).tap();
    await p.locator("a.row", { hasText: "MangaDex" }).waitFor();
    check("a source's Back returns to Manga", true);
    await p.locator("nav.rail a", { hasText: "Library" }).tap();
    await p.waitForSelector(".card");
    const before = (await calls("library_list")).length;
    await p.evaluate(() => window.__visible(true));
    await p.waitForTimeout(150);
    check("the library reloads when the app comes back", (await calls("library_list")).length === before + 1);
  }),

  () => test("17 in-app web page", { path: "/novel/4", ready: ".ch-list" }, async ({ p, check, shot, calls }) => {
    check("Share stays", await p.getByRole("button", { name: "Share" }).isVisible());
    await p.getByRole("button", { name: "More", exact: true }).tap();
    await p.waitForTimeout(150);
    await shot("site-menu");
    await p.getByRole("menuitem", { name: "Open in the app" }).tap();
    await p.waitForTimeout(150);
    check("the title's menu opens it", (await calls("web_page_open")).length === 1);
    for (const path of ["/reader/1014", "/manga-reader/4014"]) {
      await p.goto(URL_ + path);
      await p.waitForFunction(() => !document.getElementById("splash"));
      await p.waitForSelector(path.includes("manga") ? ".counter" : "article");
      await p.touchscreen.tap(196, 400);
      await p.getByRole("button", { name: "Open in the app" }).tap();
      await p.waitForTimeout(150);
      const n = await calls("web_page_open");
      check(`so does the globe in ${path}`, n.length === 1 && !!n[0].page.url, JSON.stringify(n));
    }
  }),

  () => test("18 download queue", { path: "/more/downloads", ready: "[data-group]", answers: () => {
    let paused = false;
    let queue = [[1, 1014], [1, 1015], [2, 2014], [3, 3014]].map(([n, c]) => ({ chapterId: c, novelId: n, chapterName: `Chapter ${c % 1000}`, novelTitle: ["", "Lord of the Mysteries", "Omniscient Reader", "The Beginning After the End"][n] }));
    return {
      downloads_state: () => ({ active: [], queue, paused }),
      downloads_set_paused: (a) => void (paused = a.paused),
      downloads_reorder: (a) => void (queue = a.chapterIds.map((id) => queue.find((q) => q.chapterId === id))),
      downloads_cancel: (a) => void (queue = queue.filter((q) => !a.chapterIds.includes(q.chapterId))),
    };
  } }, async ({ p, check, shot, calls }) => {
    const titles = async () => (await p.locator("[data-group] .body-large").allInnerTexts()).join(" / ");
    check("one row per title", (await p.locator("[data-group]").count()) === 3, await titles());
    const h = await p.locator(".handle").nth(2).boundingBox();
    const first = await p.locator("[data-group]").first().boundingBox();
    await p.mouse.move(h.x + 20, h.y + 20);
    await p.mouse.down();
    await p.mouse.move(h.x + 20, first.y + 40, { steps: 6 });
    await p.waitForTimeout(200);
    await shot("queue-drag");
    await p.mouse.up();
    await p.waitForTimeout(300);
    check("dragging puts a title first", (await titles()).startsWith("The Beginning"), await titles());
    // iOS's own pause in the background, and the user's.
    const sent = async () => (await calls("downloads_set_paused")).map((a) => a.paused).join();
    await p.evaluate(() => window.__visible(false));
    await p.evaluate(() => window.__visible(true));
    await p.waitForTimeout(300);
    check("pauses when left and resumes when back", (await sent()) === "true,false" && (await p.locator(".note", { hasText: "Paused" }).count()) === 0, await sent());
    await p.getByRole("button", { name: "Pause downloads" }).tap();
    await p.locator(".note", { hasText: "Paused" }).waitFor();
    await p.evaluate(() => window.__visible(false));
    await p.evaluate(() => window.__visible(true));
    await p.waitForTimeout(300);
    check("a pause picked by hand stays", (await sent()) === "true,false,true" && (await p.locator(".note", { hasText: "Paused" }).count()) === 1, await sent());
    await p.locator("[data-group] .title").first().evaluate(async (el) => {
      el.dispatchEvent(new PointerEvent("pointerdown", { pointerType: "touch", clientX: 50, clientY: 50, bubbles: true }));
      await new Promise((r) => setTimeout(r, 500));
      el.dispatchEvent(new PointerEvent("pointerup", { pointerType: "touch", bubbles: true }));
    });
    await p.getByText("1 selected").waitFor();
    await shot("queue-select");
    await p.getByRole("button", { name: "Delete from the queue" }).tap();
    await p.waitForTimeout(300);
    check("holding selects, and the bin removes the title", (await p.locator("[data-group]").count()) === 2, await titles());
  }),

  () => test("19 check for updates", { path: "/more", ready: ".menu" }, async ({ p, check, shot }) => {
    await shot("more");
    const row = p.getByRole("button", { name: "Check for updates" });
    await row.tap();
    await p.getByText("Couldn't check for updates").waitFor();
    check("offline: says it couldn't", true);
    await p.unroute("https://api.github.com/**");
    await p.route("https://api.github.com/**", (r) => r.fulfill({ json: { tag_name: "v0.1.0" }, headers: { "access-control-allow-origin": "*" } }));
    await row.tap();
    await p.getByText("You're up to date").waitFor();
    check("nothing newer: up to date", true);
    await p.unroute("https://api.github.com/**");
    await p.route("https://api.github.com/**", (r) => r.fulfill({ json: { tag_name: "v9.0.0", body: "- New" }, headers: { "access-control-allow-origin": "*" } }));
    await row.tap();
    await p.getByRole("dialog", { name: "Update available" }).waitFor();
    check("a newer one: how to get it", true);
  }),

  ...[["about", "more?section=about"], ["help", "more?section=help"], ["library-settings", "more?section=library"], ["downloads-settings", "more?section=downloads"], ["data", "more?section=data"], ["settings", "more?section=settings"]].map(([n, path]) => () =>
    test(`20 25 More ${n}`, { path: `/${path}`, ready: "section" }, async ({ p, check, shot, calls }) => {
      const text = await p.locator(".content").innerText();
      const bad = text.replace(/Kizuna for Android|The app for Android phones/g, "").match(/\b(Android|Windows|Wi-Fi|Desktop|click|F11|closed|phone app)\b/i);
      check("no other platform's words", !bad, bad?.[0]);
      if (n === "about") check("iOS card with links", /means bond · iOS/.test(text) && /Website[\s\S]*GitHub[\s\S]*Ko-fi/.test(text) && /Privacy policy/.test(text), text);
      if (n === "help") check("user guide", /User guide/.test(text), text);
      if (n === "library-settings") check("7: update setting", /Check for new chapters\s+Daily/.test(text), text);
      if (n === "downloads-settings") check("24: 3 and 3, no CBZ", /3 sources[\s\S]*3 pages/.test(text) && !(await p.locator("label", { hasText: "CBZ" }).locator("input").isChecked()), text);
      if (n === "data") {
        check("24: daily backups", /Automatic backups\s+Daily/.test(text), text);
        await p.getByRole("button", { name: "Share logs" }).tap();
        await p.getByRole("button", { name: "Create backup" }).tap();
        await p.waitForTimeout(200);
        check("logs and backups go to the system sheets", (await calls("log_share")).length === 1 && (await calls("backup_create"))[0]?.path === null, JSON.stringify(await calls("backup_create")));
        const said = (await p.locator(".toast").allInnerTexts()).join();
        check("the backup is reported", /Backup saved: 9 entries, 900 chapters/.test(said), said);
      }
      await shot(`more-${n}`);
    })),

  () => test("21 covers", { ready: ".card", answers: () => ({ library_list: () => [{ id: 1, sourceId: "mangadex", url: "/m/1", title: "One", cover: "https://example.com/1.jpg", kind: "manga", favorite: true, categoryIds: [], genres: [], unread: 0, total: 1, downloaded: 0, bookmarked: 0 }] }) }, async ({ p, check, calls }) => {
    await p.waitForTimeout(600);
    const first = await p.evaluate(() => window.__kimg[0] ?? "");
    check("a cover first asks the cache", /^kimg:\/\/localhost\/i\?s=mangadex&u=.*&t=1&q=1$/.test(first), first);
    const c = await calls("cover_load");
    check("then the app fetches it", c[0]?.sourceId === "mangadex" && c[0]?.url === "https://example.com/1.jpg", JSON.stringify(c));
    const again = await p.evaluate(() => window.__kimg.at(-1));
    check("and it's asked for again without q=1", !again.includes("q=1"), again);
  }),

  () => test("22 23 webtoon", { path: "/manga-reader/4014", settings: { mangaReaderMode: "webtoon" }, ready: ".strip .page.shown" }, async ({ p, check, shot, calls }) => {
    const strip = () => p.evaluate(() => { const r = document.querySelector(".strip").getBoundingClientRect(); return { x: r.x, w: r.width }; });
    const pageAt = () => p.evaluate(() => document.elementFromPoint(196, 420)?.closest(".slot")?.dataset.p);
    for (let i = 0; i < 12; i++) { await p.evaluate(() => (document.querySelector(".stage").scrollTop += 200)); await p.waitForTimeout(40); }
    await p.waitForTimeout(300);
    const under = await pageAt();
    const live = await p.evaluate(() => window.__t.pinch(".stage", 120, 420, 240, 60, { beforeEnd: "() => { const r = document.querySelector('.strip').getBoundingClientRect(); return { x: r.x, w: r.width }; }" }));
    await p.waitForTimeout(400);
    const half = await strip();
    check("pinching out goes to half size, centred", Math.abs(half.w - 196.5) < 1 && Math.abs(half.x - 98.25) < 1, JSON.stringify(half));
    check("where the live zoom already was", Math.abs(live.x - half.x) < 1.5 && Math.abs(live.w - half.w) < 1.5, JSON.stringify({ live, half }));
    check("on the same page", (await pageAt()) === under, `${under} -> ${await pageAt()}`);
    await p.waitForTimeout(400);
    await shot("webtoon-half");
    const empty = await p.evaluate(() => [...document.querySelectorAll(".slot")].filter((s) => { const r = s.getBoundingClientRect(); return r.bottom > 0 && r.top < innerHeight && !s.querySelector(".shown"); }).length);
    check("every page on screen is loaded", empty === 0, `${empty} missing`);
    const saved = (await calls("chapter_save_progress")).at(-1);
    check("not marked read before its end", saved?.markRead === false, JSON.stringify(saved));
    await p.evaluate(() => window.__t.doubleTap(".stage", 196, 420));
    await p.waitForTimeout(700);
    const one = await strip();
    check("a double tap returns to 100 %", Math.abs(one.w - 393) < 1 && Math.abs(one.x) < 1, JSON.stringify(one));
    await p.evaluate(() => window.__t.pinch(".stage", 196, 420, 200, 140));
    await p.waitForTimeout(400);
    const w = (await strip()).w;
    await p.evaluate(() => (document.querySelector(".stage").scrollTop += 300));
    await p.waitForTimeout(300);
    check("any size in between stays", Math.abs(w - 393 * 0.7) < 2 && Math.abs((await strip()).w - w) < 1, `${w}`);
    await p.touchscreen.tap(196, 420);
    await p.waitForSelector(".chrome.bottom");
    await p.waitForTimeout(300);
    await shot("manga-bars");
    await p.getByRole("button", { name: /Scroll to top/ }).tap();
    await p.waitForTimeout(300);
    check("22: Scroll to top", (await scrollTop(p, ".stage")) === 0, await scrollTop(p, ".stage"));
    await p.getByRole("button", { name: /^Chapters/ }).tap();
    await p.waitForSelector("aside.panel");
    await p.waitForTimeout(350);
    const foot = p.locator("aside.panel footer");
    check("22: the chapter list has both buttons with icons", (await foot.locator("button svg").count()) === 2 && /Scroll to top\s*Current chapter/.test(await foot.innerText()), await foot.innerText());
    await shot("manga-chapters");
    await foot.getByRole("button", { name: "Scroll to top" }).tap();
    await p.waitForTimeout(700);
    check("22: it goes to the first chapter", (await scrollTop(p, "aside.panel ul")) === 0);
    await foot.getByRole("button", { name: "Current chapter" }).tap();
    await p.waitForTimeout(700);
    check("22: and back to the current one", await p.locator("aside.panel .current").isVisible() && (await scrollTop(p, "aside.panel ul")) > 0);
  }),

  () => test("3 read mark", { path: "/library", ready: ".card" }, async ({ p, check, calls }) => {
    let release;
    const held = new Promise((r) => (release = r));
    await p.route("**/held/**", async (r) => {
      await held;
      await r.fulfill({ contentType: "image/svg+xml", body: '<svg xmlns="http://www.w3.org/2000/svg" width="800" height="1200"><rect width="800" height="1200" fill="#789"/></svg>' }).catch(() => {});
    });
    await p.addInitScript(() => { window.__held = true; window.__mockSettings = { mangaReaderMode: "webtoon" }; });
    await p.goto(`${URL_}/manga-reader/4014`, { waitUntil: "domcontentloaded" });
    await p.waitForSelector(".strip");
    const bottom = () => p.evaluate(() => { const s = document.querySelector(".stage"); s.scrollTop = s.scrollHeight; return s.scrollHeight; });
    // Pages that haven't loaded are short placeholders: a fling reaches the bottom before they're in.
    await bottom();
    await p.waitForTimeout(900);
    const early = await calls("chapter_save_progress");
    check("the bottom of unloaded pages doesn't mark it read", early.length > 0 && early.every((a) => !a.markRead), JSON.stringify(early));
    release();
    for (let i = 0, h = -1; i < 25; i++) {
      await p.waitForTimeout(200);
      const now = await bottom();
      if (now === h) break;
      h = now;
    }
    await p.waitForTimeout(900);
    const last = (await calls("chapter_save_progress")).at(-1);
    check("the real end does", last?.markRead === true, JSON.stringify(last));
  }),

  () => test("23 paged", { path: "/manga-reader/4014", settings: { mangaReaderMode: "paged-ltr" }, ready: ".page.ready" }, async ({ p, check }) => {
    const live = await p.evaluate(() => window.__t.pinch(".stage", 196, 420, 240, 100, { beforeEnd: "() => document.querySelector('.page-wrap').style.transform" }));
    await p.waitForTimeout(400);
    const after = await p.evaluate(() => document.querySelector(".page-wrap").style.transform);
    check("a pinch out gives a little, then springs back", /scale\(0\.8\)/.test(live) && /scale\(1\)/.test(after), `${live} -> ${after}`);
    await p.evaluate(() => window.__t.drag(".stage", 320, 400, 80, 400));
    await p.waitForTimeout(600);
    await p.touchscreen.tap(196, 420);
    await p.getByRole("button", { name: /Scroll to top/ }).tap();
    await p.waitForTimeout(200);
    check("22: Scroll to top is the first page", (await p.locator(".slider").inputValue()) === "0");
  }),

  ...[["library", "/library", ".card"], ["browse", "/browse", "a.row"], ["more", "/more", ".menu"], ["title", "/novel/2", ".ch-list"], ["source", "/browse/royalroad", ".card"]].map(([n, path, ready]) => () =>
    test(`14 landscape ${n}`, { at: LANDSCAPE, path, ready }, async ({ p, check, shot }) => {
      await p.waitForTimeout(300);
      await shot(`landscape-${n}`);
      const rail = p.locator("nav.rail");
      if (n === "title" || n === "source") return check("no rail", (await rail.count()) === 0);
      const [box, items] = [await rail.boundingBox(), await rail.locator("a").evaluateAll((a) => a.map((x) => { const r = x.getBoundingClientRect(); return [r.left, r.top, r.bottom]; }))];
      check("the rail's colour reaches the edge", box.x === 0 && box.y <= 0 && box.height >= 392, JSON.stringify(box));
      check("its tabs are clear of the notch and all on screen", items.length === 5 && items.every(([l, t, b]) => l >= 59 && t >= 0 && b <= 393 - 21), JSON.stringify(items));
      const wide = await p.evaluate(() => document.documentElement.scrollWidth);
      check("nothing sticks out", wide <= 852, wide);
    })),
  () => test("14 landscape reader", { at: LANDSCAPE, settings: { readerTheme: "black" }, path: "/reader/1014", ready: "article" }, async ({ p, check, shot }) => {
    await p.touchscreen.tap(400, 200);
    await p.waitForTimeout(400);
    const box = (l) => l.boundingBox();
    const [page, bar, back, text, seek] = [await box(p.locator(".reader")), await box(p.locator(".chrome.top")), await box(p.getByRole("button", { name: /^Back/ })), await box(p.locator("article p").first()), await box(p.locator(".chrome.seek"))];
    check("page and bars reach both edges; buttons, text and seek bar clear the notch", page.x === 0 && page.width === 852 && bar.x === 0 && bar.width === 852 && back.x >= 59 && text.x >= 59 && text.x + text.width <= 793 && seek.x + seek.width <= 793, JSON.stringify({ page, bar, back, text, seek }));
    await shot("landscape-reader");
    await p.getByRole("button", { name: /Settings/ }).tap();
    await p.waitForTimeout(400);
    await shot("landscape-reader-settings");
  }),
  () => test("14 landscape manga", { at: LANDSCAPE, path: "/manga-reader/4014", ready: ".page.shown" }, async ({ p, check, shot }) => {
    await p.touchscreen.tap(400, 200);
    await p.waitForTimeout(500);
    await shot("landscape-manga");
    const [bar, back] = [await p.locator(".chrome.top").boundingBox(), await p.getByRole("button", { name: /^Back/ }).boundingBox()];
    check("the bars reach both edges, buttons clear the notch", bar.x === 0 && bar.width === 852 && back.x >= 59, JSON.stringify({ bar, back }));
    await p.getByRole("button", { name: /Settings/ }).tap();
    await shot("landscape-manga-settings");
  }),
  ...[["on its side", TURNED, { top: "0px", right: "59px", left: "59px", bottom: "21px" }], ["upright again", TURNED_BACK, { top: "59px", right: "0px", left: "0px", bottom: "21px" }]].map(([n, at, want]) => () =>
    test(`27 turned, old margins, ${n}`, { at, path: "/reader/1014", ready: "article" }, async ({ p, check, shot }) => {
      await p.touchscreen.tap(at.viewport.width / 2, 200);
      await p.waitForTimeout(400);
      const got = await p.evaluate(() => {
        const d = document.body.appendChild(document.createElement("div"));
        d.style.cssText = "position:fixed;padding:var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left)";
        const c = getComputedStyle(d);
        const v = { top: c.paddingTop, right: c.paddingRight, left: c.paddingLeft, bottom: c.paddingBottom };
        d.remove();
        return v;
      });
      check("margins follow the way it's held", Object.keys(want).every((k) => got[k] === want[k]), JSON.stringify(got));
      const [set, seek, bar] = [await p.getByRole("button", { name: /Settings/ }).boundingBox(), await p.locator(".chrome.seek").boundingBox(), await p.locator(".chrome.top").boundingBox()];
      check("the seek bar is below the settings button", seek.y >= set.y + set.height && bar.height === 64 + parseInt(want.top), JSON.stringify({ set, seek, bar }));
      await shot(`turned-${n.replace(/\W+/g, "-")}`);
      await p.getByRole("button", { name: /Settings/ }).tap();
      await p.waitForTimeout(300);
      check("the settings button opens the settings", (await p.locator('[role="dialog"], .panel, .sheet').count()) > 0);
    })),
];

const t0 = Date.now();
try {
  for (;;) {
    try { if ((await fetch(`${URL_}/`)).ok) break; } catch { /* not listening yet */ }
    if (Date.now() - t0 > 60_000) throw new Error("vite did not start");
    await new Promise((r) => setTimeout(r, 300));
  }
  browser = await webkit.launch();
  // One page first, so Vite has everything compiled before the rest start together.
  const warm = await browser.newPage();
  for (const u of ["/library", "/reader/1014", "/manga-reader/4014", "/novel/2", "/more", "/browse/royalroad", "/browse/search", "/more/downloads"]) await warm.goto(URL_ + u, { timeout: 60_000 }).catch(() => {});
  await warm.close();
  const queue = [...tests];
  await Promise.all(Array.from({ length: 5 }, async () => { while (queue.length) await queue.shift()(); }));
} catch (e) {
  results.push(`FAIL ${e.message}`);
} finally {
  await browser?.close().catch(() => {});
  try { execSync(`taskkill /pid ${vite.pid} /T /F`, { stdio: "ignore" }); } catch { vite.kill(); }
  console.log(results.sort((a, b) => a.localeCompare(b, undefined, { numeric: true })).join("\n"));
  const bad = results.filter((r) => r.startsWith("FAIL")).length;
  console.log(`${results.length - bad} passed, ${bad} failed, ${Math.round((Date.now() - t0) / 1000)} s`);
  if (bad) process.exitCode = 1;
}
