// Manga reader touch test: swipes, pinches and taps with synthetic touches in Playwright WebKit
// (iPhone 15 profile, fake backend). Prints PASS/FAIL per check; screenshots go to preview-out/.
//   NODE_PATH="$(npm root -g)" node scripts/test-manga-gestures.mjs
import { spawn, execSync } from "node:child_process";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const { webkit, devices } = require("playwright");
import { mkdirSync } from "node:fs";
const out = process.argv[2] ?? "preview-out";
mkdirSync(out, { recursive: true });
const PORT = 1433;
const vite = spawn(`npx vite dev --port ${PORT} --strictPort`, { env: { ...process.env, VITE_MOCK_IPC: "1" }, shell: true, stdio: "ignore" });
const results = [];
let b;
const check = (name, ok, info = "") => { results.push(`${ok ? "PASS" : "FAIL"} ${name} ${info}`); };

// In-page helpers: placeholder images for kimg:// pages, and touch synthesis.
const setup = () => {
  const svg = (n, h) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 ${h}"><rect width="800" height="${h}" fill="hsl(${n * 45} 40% 70%)"/><text x="400" y="${h / 2}" font-size="120" text-anchor="middle">${n}</text></svg>`)}`;
  const fix = () => document.querySelectorAll("img.page").forEach((img) => {
    if (img.src.startsWith("kimg")) {
      img.dataset.src = img.src; // what the reader asked for
      const n = Number(decodeURIComponent(img.src).match(/\/p\/(\d+)/)?.[1] ?? 0) + 1;
      img.src = svg(n, 1200);
    }
  });
  new MutationObserver(fix).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["src"] });
  fix();
  let id = 0;
  const target = () => document.querySelector(".stage");
  // desktop WebKit can't construct Touch: plain events carrying touch-like lists
  const mk = (pts) => pts.map((p, i) => ({ identifier: p.id ?? i, target: target(), clientX: p.x, clientY: p.y }));
  const fire = (type, pts, ended = []) => {
    const ev = new Event(type, { bubbles: true, cancelable: true });
    const touches = type === "touchend" ? [] : mk(pts);
    Object.defineProperty(ev, "touches", { value: touches });
    Object.defineProperty(ev, "changedTouches", { value: mk(ended.length ? ended : pts) });
    target().dispatchEvent(ev);
  };
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  window.__t = {
    async swipe(x0, y0, x1, y1, steps = 8, ms = 120) {
      fire("touchstart", [{ x: x0, y: y0 }]);
      for (let i = 1; i <= steps; i++) { await wait(ms / steps); fire("touchmove", [{ x: x0 + ((x1 - x0) * i) / steps, y: y0 + ((y1 - y0) * i) / steps }]); }
      fire("touchend", [{ x: x1, y: y1 }]);
    },
    // a drag that keeps the finger down (check the pull hint), then release()
    async drag(x0, y0, x1, y1, steps = 10, ms = 200) {
      fire("touchstart", [{ x: x0, y: y0 }]);
      for (let i = 1; i <= steps; i++) { await wait(ms / steps); fire("touchmove", [{ x: x0 + ((x1 - x0) * i) / steps, y: y0 + ((y1 - y0) * i) / steps }]); }
      this.last = { x: x1, y: y1 };
    },
    release() { fire("touchend", [this.last]); },
    async tap(x, y) { fire("touchstart", [{ x, y }]); await wait(40); fire("touchend", [{ x, y }]); },
    async pinch(cx, cy, d0, d1, steps = 8) {
      const pts = (d) => [{ id: 0, x: cx - d / 2, y: cy }, { id: 1, x: cx + d / 2, y: cy }];
      fire("touchstart", pts(d0));
      for (let i = 1; i <= steps; i++) { await wait(16); fire("touchmove", pts(d0 + ((d1 - d0) * i) / steps)); }
      fire("touchend", [], pts(d1));
    },
  };
};

try {
  for (;;) { try { if ((await fetch(`http://localhost:${PORT}/`)).ok) break; } catch {} await new Promise((r) => setTimeout(r, 500)); }
  b = await webkit.launch();
  const ctx = await b.newContext({ ...devices["iPhone 15"] });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => results.push("PAGE ERROR " + e.message));
  const counter = () => p.locator(".counter").innerText();
  const wrapT = () => p.evaluate(() => document.querySelector(".page-wrap")?.style.transform ?? "");

  // ---- paged (L→R): set via the mock settings before load
  await p.addInitScript(() => { window.__mockSettings = { mangaReaderMode: "paged-ltr" }; });
  await p.goto(`http://localhost:${PORT}/manga-reader/4001`, { waitUntil: "load", timeout: 90000 });
  await p.waitForFunction(() => !document.getElementById("splash"), null, { timeout: 15000 }).catch(() => {});
  await p.waitForSelector(".counter", { timeout: 15000 });
  await p.evaluate(setup);
  await p.waitForTimeout(500);
  const mode = await p.evaluate(() => (document.querySelector(".stage.paged") ? "paged" : "webtoon"));
  check("starts in paged mode", mode === "paged", mode);
  await p.screenshot({ path: `${out}/manga-paged-1.png` });

  await p.evaluate(() => window.__t.swipe(320, 400, 80, 400));
  await p.waitForTimeout(600);
  check("swipe left turns forward", (await counter()) === "2 / 8", await counter());
  await p.evaluate(() => window.__t.swipe(80, 400, 320, 400));
  await p.waitForTimeout(600);
  check("swipe right turns back", (await counter()) === "1 / 8", await counter());
  await p.evaluate(() => window.__t.swipe(200, 400, 170, 400, 6, 400)); // short slow nudge
  await p.waitForTimeout(500);
  check("short nudge snaps back", (await counter()) === "1 / 8" && /translate\(0px/.test(await wrapT()), await wrapT());

  await p.evaluate(() => window.__t.pinch(196, 420, 100, 260));
  await p.waitForTimeout(400);
  const t1 = await wrapT();
  const s1 = Number(t1.match(/scale\(([\d.]+)\)/)?.[1]);
  check("pinch zooms in", s1 > 2, t1);
  await p.screenshot({ path: `${out}/manga-paged-pinch.png` });
  await p.evaluate(() => window.__t.swipe(200, 400, 100, 300));
  await p.waitForTimeout(400);
  check("drag while zoomed pans, doesn't turn", (await counter()) === "1 / 8" && (await wrapT()) !== t1, await wrapT());
  await p.evaluate(async () => { await window.__t.tap(196, 400); await new Promise((r) => setTimeout(r, 120)); await window.__t.tap(196, 400); });
  await p.waitForTimeout(500);
  check("double tap resets zoom", /scale\(1\)/.test(await wrapT()), await wrapT());
  await p.evaluate(async () => { await window.__t.tap(100, 300); await new Promise((r) => setTimeout(r, 120)); await window.__t.tap(100, 300); });
  await p.waitForTimeout(500);
  check("double tap zooms to 2.5", /scale\(2\.5\)/.test(await wrapT()), await wrapT());
  await p.evaluate(async () => { await window.__t.tap(196, 400); await new Promise((r) => setTimeout(r, 120)); await window.__t.tap(196, 400); });
  await p.waitForTimeout(500);
  await p.evaluate(() => window.__t.tap(196, 400));
  await p.waitForTimeout(600);
  check("single tap in the middle shows the bars", await p.locator(".chrome.top").isVisible());
  await p.screenshot({ path: `${out}/manga-paged-chrome.png` });
  await p.evaluate(() => window.__t.tap(196, 400));
  await p.waitForTimeout(600);
  await p.evaluate(() => window.__t.tap(370, 400));
  await p.waitForTimeout(600);
  check("tap right third turns forward", (await counter()) === "2 / 8", await counter());

  // ---- paged: pull past the last page for the next chapter
  const hint = () => p.evaluate(() => { const h = document.querySelector(".pull-hint"); return h ? `${h.className} | ${h.innerText.replace(/\s+/g, " ")}` : ""; });
  await p.keyboard.press("End");
  await p.waitForTimeout(300);
  check("End goes to the last page", (await counter()) === "8 / 8", await counter());
  await p.evaluate(() => window.__t.drag(320, 400, 260, 400));
  const h1 = await hint();
  check("short pull at the end shows the hint", /right/.test(h1) && /Pull left for the next chapter/.test(h1) && !/ready/.test(h1), h1);
  await p.evaluate(() => window.__t.release());
  await p.waitForTimeout(500);
  check("short pull springs back", p.url().endsWith("/4001") && (await counter()) === "8 / 8" && !(await hint()), p.url());
  // Reaching the limit switches (chapterPull.ts): no letting go needed.
  await p.evaluate(() => window.__t.drag(350, 400, 30, 400));
  await p.waitForFunction(() => location.pathname.endsWith("/4002"), null, { timeout: 5000 }).catch(() => {});
  await p.evaluate(() => window.__t.release());
  await p.waitForSelector(".counter", { timeout: 10000 });
  await p.evaluate(setup);
  check("long pull opens the next chapter while still held", p.url().endsWith("/4002") && (await counter()) === "1 / 8", `${p.url()} ${await counter()}`);
  await p.evaluate(() => window.__t.drag(100, 400, 170, 400));
  const h3 = await hint();
  check("pull right on the first page offers the previous chapter", /left/.test(h3) && /previous/.test(h3) && /Chapter 1/.test(h3), h3);
  await p.evaluate(() => window.__t.release());
  await p.waitForTimeout(500);
  check("…a short one stays", p.url().endsWith("/4002"), p.url());
  await p.evaluate(() => window.__t.drag(30, 400, 350, 400));
  await p.waitForFunction(() => location.pathname.endsWith("/4001"), null, { timeout: 5000 }).catch(() => {});
  await p.evaluate(() => window.__t.release());
  check("…a long one opens it", p.url().endsWith("/4001"), p.url());
  await p.waitForSelector(".counter", { timeout: 10000 });
  await p.evaluate(setup);
  await p.evaluate(() => window.__t.drag(30, 400, 350, 400));
  const h4 = await hint();
  check("no previous chapter: says so and doesn't arm", /No previous chapter/.test(h4) && !/ready/.test(h4), h4);
  await p.evaluate(() => window.__t.release());
  await p.waitForTimeout(500);
  check("…and stays", p.url().endsWith("/4001"), p.url());

  // ---- webtoon
  await p.addInitScript(() => { window.__mockSettings = { mangaReaderMode: "webtoon" }; });
  await p.goto(`http://localhost:${PORT}/manga-reader/4001`, { waitUntil: "load" });
  await p.waitForSelector(".strip", { timeout: 15000 });
  await p.evaluate(setup);
  await p.waitForTimeout(800);
  const w0 = await p.evaluate(() => document.querySelector(".strip").getBoundingClientRect().width);
  // further down the chapter, so the pages above count; they stand in for not-yet-loaded pages
  // (fixed-height placeholders that don't grow with the zoom, as on a phone resuming mid-chapter)
  await p.evaluate(() => {
    const st = document.createElement("style");
    st.textContent = '.slot[data-p="0"], .slot[data-p="1"], .slot[data-p="2"] { height: 200px; overflow: hidden; }';
    document.head.append(st); const s4 = document.querySelector('.slot[data-p="3"]'); s4.scrollIntoView({ block: "start" }); });
  await p.waitForTimeout(400);
  const pageAt = () => p.evaluate(() => document.elementFromPoint(196, 400)?.closest(".slot")?.dataset.p ?? "none");
  const under0 = await pageAt();
  await p.evaluate(() => window.__t.pinch(196, 400, 100, 200));
  await p.waitForTimeout(500);
  const w1 = await p.evaluate(() => document.querySelector(".strip").getBoundingClientRect().width);
  check("webtoon pinch widens the strip", w1 > w0 * 1.6, `${w0} -> ${w1}`);
  const under1 = await pageAt();
  check("webtoon pinch stays on the page under the fingers", under1 === under0, `page ${under0} -> ${under1}`);
  const tr = await p.evaluate(() => document.querySelector(".strip").style.transform);
  check("live transform cleared after pinch", tr === "", tr);
  await p.screenshot({ path: `${out}/manga-webtoon-zoomed.png` });
  await p.evaluate(async () => { await window.__t.tap(196, 400); await new Promise((r) => setTimeout(r, 120)); await window.__t.tap(196, 400); });
  await p.waitForTimeout(700);
  const w2 = await p.evaluate(() => document.querySelector(".strip").getBoundingClientRect().width);
  check("webtoon double tap goes back to 1x", Math.abs(w2 - w0) < 2, `${w2}`);
  await p.evaluate(async () => { await window.__t.tap(196, 400); await new Promise((r) => setTimeout(r, 120)); await window.__t.tap(196, 400); });
  await p.waitForTimeout(700);
  const w3 = await p.evaluate(() => document.querySelector(".strip").getBoundingClientRect().width);
  check("webtoon double tap zooms to 2x", Math.abs(w3 - w0 * 2) < 4, `${w3}`);
  const under3 = await pageAt();
  check("webtoon double tap zoom stays on the same page", under3 === under0, `page ${under0} -> ${under3}`);

  // ---- "Panel background" (reader settings): light unless the reader picks dark, and back again
  const asked = () => p.evaluate(() => [...document.querySelectorAll("img.page[data-src]")].map((i) => /[?&]d=1/.test(i.dataset.src)));
  const pick = async (label) => {
    if (!(await p.locator(".chrome.top").isVisible())) { await p.evaluate(() => window.__t.tap(196, 400)); await p.waitForTimeout(600); }
    await p.locator('[title="Settings (S)"]').click();
    await p.locator(".sheet .seg button", { hasText: new RegExp(`^${label}$`) }).last().click();
    await p.waitForTimeout(300);
    await p.keyboard.press("s");
    await p.waitForTimeout(300);
  };
  check("panel background is light by default", (await asked()).length > 0 && (await asked()).every((d) => !d));
  await pick("Dark");
  check("Dark asks for the dark pages", (await asked()).length > 0 && (await asked()).every((d) => d));
  await pick("Light");
  check("Light goes back to the originals", (await asked()).every((d) => !d));

  // ---- webtoon: pull up past the bottom for the next chapter
  await p.goto(`http://localhost:${PORT}/manga-reader/4001`, { waitUntil: "load" });
  await p.waitForSelector(".strip", { timeout: 15000 });
  await p.evaluate(setup);
  await p.waitForTimeout(800);
  await p.evaluate(() => window.__t.drag(196, 300, 196, 650));
  check("pull down at the top: no previous chapter", /No previous chapter/.test(await hint()), await hint());
  await p.evaluate(() => window.__t.release());
  await p.waitForTimeout(300);
  // lazy pages grow the strip as they load: scroll to the bottom until it stops growing
  for (let i = 0, h = -1; i < 20; i++) {
    const nh = await p.evaluate(() => { const s = document.querySelector(".stage"); s.scrollTop = s.scrollHeight; return s.scrollHeight; });
    if (nh === h) break;
    h = nh;
    await p.waitForTimeout(300);
  }
  const atBottom = await p.evaluate(() => { const s = document.querySelector(".stage"); return `${s.scrollTop}+${s.clientHeight}/${s.scrollHeight}`; });
  results.push(`INFO scroll ${atBottom}`);
  await p.evaluate(() => window.__t.drag(196, 300, 196, 260));
  check("drag up at the bottom shows the hint", /bottom/.test(await hint()) && /Pull up for the next chapter/.test(await hint()), await hint());
  await p.evaluate(() => window.__t.release());
  await p.waitForTimeout(400);
  check("short webtoon pull springs back", p.url().endsWith("/4001") && !(await hint()) && (await p.evaluate(() => document.querySelector(".strip").style.transform)) === "", p.url());
  await p.evaluate(() => window.__t.drag(196, 650, 196, 580));
  const st = await p.evaluate(() => document.querySelector(".strip").style.transform);
  check("webtoon pull moves the strip", /translateY\(-/.test(st), st);
  await p.screenshot({ path: `${out}/manga-webtoon-pull.png` });
  await p.evaluate(() => window.__t.release());
  await p.waitForTimeout(400);
  await p.evaluate(() => window.__t.drag(196, 650, 196, 300));
  await p.waitForFunction(() => location.pathname.endsWith("/4002"), null, { timeout: 5000 }).catch(() => {});
  await p.evaluate(() => window.__t.release());
  check("long webtoon pull opens the next chapter while still held", p.url().endsWith("/4002"), p.url());
  await b.close();
} catch (e) {
  results.push("ERROR " + e.message);
} finally {
  await b?.close().catch(() => {});
  execSync(`taskkill /pid ${vite.pid} /T /F`, { stdio: "ignore" });
  console.log(results.join("\n"));
  if (results.some((r) => !r.startsWith("PASS") && !r.startsWith("INFO"))) process.exitCode = 1;
}
