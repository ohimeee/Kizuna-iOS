// Search filters of the themed manga sites, read from each site's own search form.
//   node scripts/manga-filters.mjs read <theme> [site id...]    -> <theme>/filters/<id>.json
//   node scripts/manga-filters.mjs check <theme> [site id...]   -> runs the plugin with each filter's first choices
//   node scripts/manga-filters.mjs source <theme> [site id...]  -> list, search, title page, chapters, pages, one page image
// Needs cheerio (NODE_PATH="$(npm root -g)"). One program, three sites at a time, one request at a time
// per site, no retries. A site that answers with a check, a block or an error is reported and left alone.
import { createRequire } from "node:module";
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const require = createRequire((process.env.NODE_PATH ?? "").replace(/[\\/]*$/, "/") + "x.js");
const UA = /USER_AGENT: &str = "([\s\S]*?)";/.exec(readFileSync("src-tauri/src/plugins/http.rs", "utf8"))[1].replace(/\\\r?\n\s*/g, "");
const PAUSE = 700;

async function request(url, { method = "GET", body, headers = {} } = {}) {
  await new Promise((r) => setTimeout(r, PAUSE));
  const res = await fetch(url, { method, body, headers: { "User-Agent": UA, ...headers }, signal: AbortSignal.timeout(20000) });
  const text = await res.text();
  if (res.headers.get("cf-mitigated") || /_cf_chl_opt|<title>Just a moment/i.test(text.slice(0, 60000))) throw new Error(`asks for a check (${res.status})`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return text;
}

/** What a page image's address really gives: its type and size. Not saved. */
async function picture(url, headers) {
  await new Promise((r) => setTimeout(r, PAUSE));
  const res = await fetch(url, { headers: { "User-Agent": UA, ...headers }, signal: AbortSignal.timeout(20000) });
  const b = Buffer.from(await res.arrayBuffer());
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const head = b.toString("latin1", 0, 12);
  const kind = head.startsWith("\xff\xd8") ? "jpg" : head.includes("PNG") ? "png" : head.endsWith("WEBP") ? "webp" : head.startsWith("GIF") ? "gif" : head.includes("ftypavi") ? "avif" : "";
  if (!kind || b.length < 2000) throw new Error(`not a picture (${b.length} bytes)`);
  return `${kind} ${Math.round(b.length / 1024)} KB`;
}

const clean = (s) => s.replace(/\s+/g, " ").trim();
const slug = (s) => s.toLowerCase().replace(/\[\]/g, "").replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "");

/** Choices from checkboxes, radio buttons or a select named `name`. */
function choices($, form, name) {
  const out = [];
  form.find(`[name="${name}"]`).each((_, el) => {
    const e = $(el);
    if (el.name === "select") e.find("option").each((_, o) => out.push({ label: clean($(o).text()), value: $(o).attr("value") ?? "" }));
    else if (/checkbox|radio/.test(e.attr("type") ?? "")) {
      const id = e.attr("id");
      const label = (id && form.find(`label[for="${id}"]`).first().text()) || e.closest("label").text() || e.parent().text();
      out.push({ label: clean(label), value: e.attr("value") ?? "" });
    }
  });
  const seen = new Set();
  return out.filter((o) => o.value && o.label && !seen.has(o.value) && seen.add(o.value));
}

/** The heading the site shows for a control, else its name. */
function heading($, form, name) {
  const el = form.find(`[name="${name}"]`).first();
  const group = el.closest(".form-group, .filter, .checkbox-group, li, .row");
  const text = clean(group.children("span, label, button, h3, h4, h5").first().clone().children("ul, div").remove().end().text()).replace(/\b(All|Default|Any)\b.*$/i, "").replace(/[:：]\s*$/, "").trim();
  // Not one of its own choices, which is what stands first in some layouts.
  return text && text.length < 30 && !choices($, form, name).some((o) => o.label === text) ? text : name.replace(/\[\]/g, "").replace(/^\w/, (c) => c.toUpperCase());
}

async function readSite(theme, s) {
  const cheerio = require("cheerio");
  const base = s.baseUrl.replace(/\/+$/, "");
  const url = theme === "madara" ? `${base}/?s=&post_type=wp-manga` : `${base}/${s.mangaPath || "manga"}/`;
  const $ = cheerio.load(await request(url, { headers: { Referer: base + "/" } }));
  let form = null;
  $("form").each((_, f) => {
    const n = $(f).find('[name="genre[]"], [name="status[]"], select[name], input[type=radio][name]').length;
    if (n && (!form || n > form.n)) form = { el: $(f), n };
  });
  const filters = [];
  if (form) {
    const names = [...new Set(form.el.find("[name]").map((_, e) => $(e).attr("name")).get())];
    for (const name of names) {
      if (["s", "post_type", "op", "title", "author", "artist", "yearx", "release"].includes(name)) continue;
      const options = choices($, form.el, name);
      if (options.length < 2) continue;
      filters.push({ id: slug(name), name: heading($, form.el, name), param: name, options });
    }
  }
  if (theme === "madara") {
    const order = $('a[href*="m_orderby="]').map((_, a) => ({ label: clean($(a).text()), value: /m_orderby=([\w-]+)/.exec($(a).attr("href"))[1] })).get();
    const seen = new Set();
    const options = order.filter((o) => o.label && !seen.has(o.value) && seen.add(o.value));
    if (options.length > 1) filters.push({ id: "order", name: clean($(".c-tabs-item, .c-page, .h4").find(".wp-manga-order, .order-by, .c-nav-tabs > span").first().text()).replace(/[:：]$/, "") || "Order by", param: "m_orderby", options });
  }
  return filters;
}

// ---- running a plugin: its fetchApi is synchronous, so a second thread does the requests --------
if (!isMainThread) {
  parentPort.on("message", async ({ url, opts, flag, port }) => {
    let answer;
    try { answer = { text: opts?.picture ? await picture(url, opts.headers) : await request(url, opts) }; } catch (e) { answer = { error: String(e.message) }; }
    port.postMessage(answer);
    Atomics.store(new Int32Array(flag), 0, 1);
    Atomics.notify(new Int32Array(flag), 0);
  });
}

async function checkSites(theme, list, whole) {
  const { MessageChannel, receiveMessageOnPort } = await import("node:worker_threads");
  const cheerio = require("cheerio");
  const worker = new Worker(fileURLToPath(import.meta.url), { workerData });
  const call = (url, opts) => {
    const flag = new SharedArrayBuffer(4);
    const { port1, port2 } = new MessageChannel();
    worker.postMessage({ url, opts, flag, port: port2 }, [port2]);
    Atomics.wait(new Int32Array(flag), 0, 0, 30000);
    const m = receiveMessageOnPort(port1)?.message ?? { error: "timed out" };
    port1.close();
    if (m.error) throw new Error(m.error);
    return m.text;
  };
  const doc = { html: null, $: null };
  const sel = (h, s) => { if (doc.html !== h) { doc.html = h; doc.$ = cheerio.load(h); } return doc.$(s).toArray(); };
  const Html = {
    selectText: (h, s) => clean(doc.$ && sel(h, s)[0] ? doc.$(sel(h, s)[0]).text() : sel(h, s)[0] ? doc.$(sel(h, s)[0]).text() : ""),
    selectOwnText: (h, s) => { const e = sel(h, s)[0]; return e ? clean(e.children.filter((c) => c.type === "text").map((c) => c.data).join("")) : ""; },
    selectAttr: (h, s, a) => sel(h, s)[0]?.attribs?.[a] ?? "",
    selectHtml: (h, s) => { const e = sel(h, s)[0]; return e ? doc.$(e).html() : ""; },
    selectAllText: (h, s) => sel(h, s).map((e) => clean(doc.$(e).text())),
    selectAllAttr: (h, s, a) => sel(h, s).map((e) => e.attribs?.[a] ?? ""),
  };
  const Http = { get: (u, h) => call(u, { headers: JSON.parse(h || "{}") }), post: (u, b, h) => call(u, { method: "POST", body: b, headers: JSON.parse(h || "{}") }), getCookie: () => "" };
  const prelude = /PRELUDE: &str = r#"([\s\S]*?)"#;/.exec(readFileSync("src-tauri/src/plugins/engine.rs", "utf8"))[1];
  for (const file of list) {
    let meta;
    const ctx = vm.createContext({ Http, Html, __register: (j) => (meta = JSON.parse(j)), __partialChapters() {} });
    vm.runInContext(prelude, ctx);
    vm.runInContext(readFileSync(file, "utf8"), ctx);
    const J = (x) => (typeof x === "string" ? JSON.parse(x) : x);
    if (whole) {
      // As a reader would go: the list, a search for the first title, its page, a chapter, a page image.
      let step = "list";
      const done = [];
      try {
        const listed = J(ctx.source.popularNovels(1)).novels;
        if (!listed.length) throw new Error("no titles");
        done.push(`list ${listed.length}`);
        step = "search";
        const word = (listed[0].title.match(/[\p{L}\p{M}\p{N}]{4,}/gu) ?? [listed[0].title])[0];
        const found = J(ctx.source.searchNovels(word, 1, "{}")).novels;
        done.push(found.some((n) => n.url === listed[0].url) ? "search ok" : `search ${found.length}, first title not in it`);
        let chapters = [];
        let why = "";
        for (const n of listed.slice(0, 5)) {
          step = "title page";
          if (!J(ctx.source.novelDetails(n.url)).title) throw new Error("no title");
          step = "chapters";
          // One title can have none to read here (a licensed one on MangaDex): the next may.
          try { chapters = J(ctx.source.chapterList(n.url)); } catch (e) { why = e.message; }
          if (chapters.length) break;
        }
        if (!chapters.length) throw new Error(`none in the first titles${why ? `: ${why}` : ""}`);
        done.push(`chapters ${chapters.length}`);
        step = "pages";
        const pages = J(ctx.source.pageList(chapters[0].url));
        if (!pages.length) throw new Error("none");
        done.push(`pages ${pages.length}`);
        step = "page image";
        // One can be missing on the site itself: up to three are tried.
        let last;
        for (const page of [pages[1] ?? pages[0], pages[0], pages[Math.floor(pages.length / 2)]]) {
          try {
            done.push(call(page.url ?? page, { picture: true, headers: { Referer: meta.baseUrl + "/", ...meta.imageHeaders, ...page.headers } }));
            last = null;
            break;
          } catch (e) { last = new Error(`${e.message} ${page.url ?? page}`); }
        }
        if (last) throw last;
        console.log(`WORKS ${meta.id}: ${done.join(", ")}`);
      } catch (e) { console.log(`FAILS ${meta.id} at ${step}: ${String(e.message).split("\n")[0].slice(0, 140)}${done.length ? ` (before that: ${done.join(", ")})` : ""}`); }
      continue;
    }
    const urls = (f) => J(ctx.source.searchNovels("", 1, JSON.stringify(f))).novels.map((n) => n.url);
    const line = [];
    let plain = [];
    try { plain = urls({}); } catch (e) { console.log(`${meta.id}: NOT REACHED ${e.message}`); continue; }
    for (const f of meta.filters) {
      const tries = f.options.filter((o) => o.value).slice(0, 2);
      let best = "EMPTY";
      for (const o of tries) {
        try {
          const got = urls({ [f.id]: o.value });
          if (got.length) best = got.join() === plain.join() ? "SAME AS PLAIN" : `ok ${got.length}`;
        } catch (e) { best = `ERROR ${e.message}`; }
        if (best.startsWith("ok")) break;
      }
      line.push(`${f.name} (${f.options.length - 1}): ${best}`);
    }
    console.log(`${meta.id}: plain ${plain.length} | ${line.join(" | ") || "no filters"}`);
  }
  await worker.terminate();
}

if (isMainThread) {
  const [mode, theme, ...only] = process.argv.slice(2);
  const dir = `manga-sources/${theme}`;
  const sites = existsSync(`${dir}/sites.json`) ? JSON.parse(readFileSync(`${dir}/sites.json`, "utf8")) : [];
  const list = sites.filter((s) => !only.length || only.includes(s.id));
  if (mode === "read") {
    mkdirSync(`${dir}/filters`, { recursive: true });
    const queue = [...list];
    await Promise.all(Array.from({ length: 3 }, async () => {
      for (let s; (s = queue.shift()); ) {
        try {
          const filters = await readSite(theme, s);
          if (filters.length) writeFileSync(`${dir}/filters/${s.id}.json`, JSON.stringify(filters, null, 1) + "\n");
          console.log(`${s.id}: ${filters.map((f) => `${f.name}[${f.param}] ${f.options.length}`).join(" | ") || "NO FILTERS FOUND"}`);
        } catch (e) { console.log(`${s.id}: ${e.cause?.code ?? e.message}`); }
      }
    }));
  } else if (mode === "check" || mode === "source") await checkSites(theme, theme === "hand" ? only.map((i) => `manga-sources/${i}.js`) : list.map((s) => `${dir}/${s.id}.js`), mode === "source");
  else console.log("usage: node scripts/manga-filters.mjs read|check|source <theme> [site id...]");
}
