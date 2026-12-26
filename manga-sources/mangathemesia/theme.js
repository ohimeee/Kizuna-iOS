// MangaThemesia: the WordPress manga theme ("ts_reader") behind many scanlation sites. One theme,
// many sites: scripts/gen-themes.mjs puts `var SITE = {...}` above this code for each site in
// mangathemesia/sites.json. Selectors follow Keiyoushi's MangaThemesia multisrc.
//
// Site layout:
//   * Lists and search: {base}/manga/?page=N&order=popular|update (&title=... to search); items
//     `.listupd .bs .bsx > a` (href, title attribute, img inside); next page `.pagination .next`
//     or `.hpage .r`.
//   * Title page: details live in `div.bigcontent, div.animefull, div.main-info, div.postbody`;
//     author/status rows are found by their label text (several languages, see LABELS).
//   * Chapters: `#chapterlist li` (`.eph-num > a`, `.chapternum`, `.chapterdate`), newest first;
//     older layouts `div.bxcl li` / `div.cl li`.
//   * Pages: `div#readerarea img` (lazy attributes), else the `ts_reader.run({... images: [...]})`
//     script, which some sites inline as a base64 data: script.
//
// URLs stored by the app are site paths ("/manga/solo-leveling/").

var S = SITE;
var BASE = S.baseUrl.replace(/\/+$/, "");
var DIR = S.mangaPath || "manga";

// The site's own search filters (<theme>/filters/<id>.json): names, order and choices as on the site.
// `param` filters add "&param=value" to a list or search; a `path` filter ("/genre/{value}/") is a
// page of its own, used when nothing is searched for.
var FILTERS = S.filters || [];

function appFilters() {
  return FILTERS.map(function (f) {
    return { id: f.id, name: f.name, options: [{ label: f.any || "Any", value: "" }].concat(f.options) };
  });
}

/** What was picked: { params: "&status=ongoing", path: "/genre/action/" }, null when nothing was. */
function picked(filtersJson) {
  var values = JSON.parse(filtersJson || "{}");
  var out = { params: "", path: "" };
  FILTERS.forEach(function (f) {
    var v = values[f.id];
    if (!v) return;
    if (f.path) out.path = f.path.replace("{value}", v);
    else out.params += "&" + encodeURIComponent(f.param) + "=" + encodeURIComponent(v);
  });
  return out.params || out.path ? out : null;
}

Register(JSON.stringify({
  id: S.id,
  name: S.name,
  lang: S.lang || "en",
  baseUrl: BASE,
  version: S.version,
  kind: "manga",
  supportsLatest: true,
  iconUrl: BASE + "/favicon.ico",
  filters: appFilters(),
}));

function get(url) {
  return fetchApi(url, { headers: { Referer: BASE + "/" } }).text();
}

function abs(u) {
  u = (u || "").trim();
  if (!u) return u;
  if (/^https?:\/\//i.test(u)) return u;
  if (u.indexOf("//") === 0) return "https:" + u;
  return BASE + (u.charAt(0) === "/" ? "" : "/") + u;
}

function rel(u) {
  var a = abs(u);
  var host = BASE.replace(/^https?:\/\/(www\.)?/i, "");
  var m = /^https?:\/\/(www\.)?([^/]+)(\/.*)?$/i.exec(a);
  return m && m[2] === host ? m[3] || "/" : a;
}

/** Image-CDN wrappers like "https://sp-ao.shortpixel.ai/client/<options>/https://site/a.jpg":
 * the original URL (ShortPixel redirects there anyway, and some sites loop it back). */
function unwrapCdn(u) {
  var m = /^https?:\/\/[^\/]*shortpixel\.ai\/[^?#]*?\/(https?:\/\/.+)$/.exec(u || "");
  return m ? m[1] : u;
}

/** One cover per card: cards with a badge image too give 2 (or more) images each, in order. */
function perCard(covers, count) {
  if (!count || covers.length === count) return covers;
  if (covers.length % count !== 0) return [];
  var k = covers.length / count;
  return covers.filter(function (_, i) { return i % k === 0; });
}

/** Image URLs for every element matching `sel`, whichever lazy-load attribute is set. */
function images(html, sel) {
  var lists = ["data-lazy-src", "data-src", "data-cfsrc", "src"].map(function (a) { return Html.selectAllAttr(html, sel, a); });
  var out = [];
  for (var i = 0; i < lists[0].length; i++) {
    // First real URL among the attributes (a data: placeholder in src means the real one is in
    // a lazy-load attribute). Always one entry per element, "" when none, so covers stay
    // matched to their titles by position.
    var u = "";
    for (var k = 0; k < lists.length && !u; k++) {
      var v = (lists[k][i] || "").trim();
      if (v.indexOf("data:") !== 0) u = v;
    }
    out.push(u ? unwrapCdn(abs(u)) : "");
  }
  return out;
}

// The last one: the redesigned lists of Arena Scans.
var ITEMS = ".listupd .bs .bsx > a, .utao .uta .imgu > a, .listo .bs .bsx > a, ul.mrc-titles li.mrc-title > a";

function cards(html) {
  var hrefs = Html.selectAllAttr(html, ITEMS, "href");
  var titles = Html.selectAllAttr(html, ITEMS, "title");
  var covers = perCard(images(html, ".listupd .bs .bsx > a img, .utao .uta .imgu > a img, .listo .bs .bsx > a img, ul.mrc-titles li.mrc-title > a .mrc-title__cover img"), hrefs.length);
  var names = Html.selectAllText(html, ".listupd .bs .bsx > a .tt, .utao .uta .imgu > a .tt, .listo .bs .bsx > a .tt, ul.mrc-titles li.mrc-title > a .mrc-title__name");
  var out = [];
  for (var i = 0; i < hrefs.length; i++) {
    out.push({
      title: (titles[i] || (names.length === hrefs.length ? names[i] : "") || "Untitled").trim(),
      url: rel(hrefs[i]),
      cover: covers.length === hrefs.length && covers[i] ? covers[i] : null,
    });
  }
  var next = Html.selectAttr(html, "div.pagination .next, div.hpage .r", "href");
  return { novels: out, hasNextPage: !!next || Html.selectText(html, "div.pagination .next, div.hpage .r") !== "" };
}

function listing(params, page) {
  return cards(get(BASE + "/" + DIR + "/?page=" + page + params));
}

function popularNovels(page) {
  return listing("&order=popular", page);
}

function latestNovels(page) {
  return listing("&order=update", page);
}

function searchNovels(query, page, filtersJson) {
  var pick = picked(filtersJson);
  if (!query && !pick) return popularNovels(page);
  if (!query && pick.path) return cards(get(BASE + pick.path + "page/" + page + "/?" + pick.params.slice(1)));
  return listing((query ? "&title=" + encodeURIComponent(query) : "") + (pick ? pick.params : ""), page);
}

// ---- details --------------------------------------------------------------------------------
var DETAILS = "div.bigcontent, div.animefull, div.main-info, div.postbody";
var LABELS = {
  author: ["Author", "Auteur", "autor", "المؤلف", "Mangaka", "seniman", "Pengarang", "Yazar", "ผู้แต่ง", "นักเขียน"],
  status: ["status", "Statut", "Durum", "連載状況", "Estado", "الحالة", "حالة العمل", "สถานะ", "stato", "Statüsü"],
};

/**
 * Keiyoushi's label-based lookups (".infotable tr:contains(X) td:last-child" and friends), tried
 * one selector at a time: the app's `:contains()` support handles a single selector, not a
 * comma-separated list of them (that quietly matches nothing).
 */
function labelled(html, kind, own) {
  for (var i = 0; i < LABELS[kind].length; i++) {
    var w = LABELS[kind][i];
    var sels = [".infotable tr:contains(" + w + ") td:last-child", ".tsinfo .imptdt:contains(" + w + ") i", ".fmed b:contains(" + w + ")+span"];
    for (var k = 0; k < sels.length; k++) {
      var t = (own && Html.selectOwnText(html, sels[k])) || Html.selectText(html, sels[k]);
      if (t) return t;
    }
  }
  return "";
}

function parseStatus(s) {
  s = (s || "").toLowerCase();
  if (!s) return null;
  if (/complet|finish|tamat|conclu|finaliz|bitti|مكتمل|end/.test(s)) return "Completed";
  if (/hiatus|pause|ara ver/.test(s)) return "On hiatus";
  if (/cancel|drop|bırak/.test(s)) return "Cancelled";
  if (/going|curso|andamento|devam|berjalan|مستمر|update/.test(s)) return "Ongoing";
  return null;
}

function novelDetails(url) {
  var html = get(abs(url));
  var cover = images(html, ".infomanga > div[itemprop=image] img, .thumb img")[0];
  var author = labelled(html, "author", true);
  return {
    title: Html.selectText(html, ".entry-title") || Html.selectText(html, "h1"),
    cover: cover || null,
    author: author && !/^(-|n\/?a|unknown|updating|tbd)$/i.test(author) ? author : null,
    description: Html.selectText(html, ".desc, .entry-content[itemprop=description]") || null,
    genres: Html.selectAllText(html, "div.gnr a, .mgen a, .seriestugenre a"),
    status: parseStatus(labelled(html, "status", false)),
  };
}

// ---- dates ----------------------------------------------------------------------------------
var MONTHS = { jan: 0, feb: 1, mar: 2, apr: 3, may: 4, jun: 5, jul: 6, aug: 7, sep: 8, oct: 9, nov: 10, dec: 11 };
var UNIT_MS = { sec: 1e3, min: 6e4, hour: 36e5, day: 864e5, week: 6048e5, month: 2592e6, year: 31536e6 };

function parseDate(raw) {
  var s = (raw || "").trim().toLowerCase();
  if (!s) return 0;
  var m = /(\d+)\s*(sec|min|hour|day|week|month|year)/.exec(s);
  if (m && /ago/.test(s)) return Date.now() - Number(m[1]) * UNIT_MS[m[2]];
  if ((m = /^(\d{4})-(\d{1,2})-(\d{1,2})/.exec(s))) return new Date(+m[1], +m[2] - 1, +m[3]).getTime();
  if ((m = /([a-z]{3})[a-z]*\.?\s+(\d{1,2}),?\s+(\d{4})/.exec(s)) && m[1] in MONTHS) return new Date(+m[3], MONTHS[m[1]], +m[2]).getTime();
  if ((m = /(\d{1,2})\s+([a-z]{3})[a-z]*\.?,?\s+(\d{4})/.exec(s)) && m[2] in MONTHS) return new Date(+m[3], MONTHS[m[2]], +m[1]).getTime();
  return 0;
}

// ---- chapters and pages ---------------------------------------------------------------------
function chapterList(url) {
  var html = get(abs(url));
  var urls = Html.selectAllAttr(html, "#chapterlist li .eph-num > a", "href");
  var names = Html.selectAllText(html, "#chapterlist li .eph-num > a .chapternum");
  var dates = Html.selectAllText(html, "#chapterlist li .eph-num > a .chapterdate");
  if (!urls.length) {
    urls = Html.selectAllAttr(html, "div.bxcl li .lch a, div.cl li a", "href");
    names = Html.selectAllText(html, "div.bxcl li .lch a, div.cl li a");
    dates = [];
  }
  var out = [];
  for (var i = 0; i < urls.length; i++) {
    var name = (names.length === urls.length ? names[i] : "") || "Chapter " + (urls.length - i);
    var num = /(?:chapter|chap|ch\.?|bölüm|capítulo|cap\.?|chapitre|episode|ep\.?)\s*([\d.]+)/i.exec(name) || /([\d.]+)/.exec(name);
    out.push({
      name: name,
      url: rel(urls[i]),
      chapterNumber: num ? parseFloat(num[1]) : -1,
      dateUpload: dates.length === urls.length ? parseDate(dates[i]) : 0,
    });
  }
  return out.reverse(); // oldest first
}

function chapterContent(url) {
  return "";
}

var B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
function base64Decode(s) {
  s = s.replace(/[^A-Za-z0-9+/]/g, "");
  var bytes = [];
  for (var i = 0; i < s.length; i += 4) {
    var n = (B64.indexOf(s[i]) << 18) | (B64.indexOf(s[i + 1]) << 12) | ((B64.indexOf(s[i + 2]) & 63) << 6) | (B64.indexOf(s[i + 3]) & 63);
    bytes.push((n >> 16) & 255);
    if (s[i + 2] !== undefined) bytes.push((n >> 8) & 255);
    if (s[i + 3] !== undefined) bytes.push(n & 255);
  }
  try {
    return decodeURIComponent(bytes.map(function (b) { return "%" + ("0" + b.toString(16)).slice(-2); }).join(""));
  } catch (e) {
    return String.fromCharCode.apply(null, bytes);
  }
}

function pageList(url) {
  var html = get(abs(url));
  var pages = images(html, "div#readerarea img").filter(Boolean);
  if (pages.length) return pages;
  // ts_reader.run({...}) inline, or as a base64 data: script ("ts_reader.run({" in base64)
  var script = html;
  var data = Html.selectAttr(html, "script[src^=\"data:text/javascript;base64,dHNfcmVhZGVyLnJ1bih7\"]", "src");
  if (data) script = base64Decode(data.split("base64,")[1] || "");
  var m = /["']?(?:images|imageUrls)["']?\s*[:=]\s*(\[.*?\])/.exec(script);
  if (m) {
    try {
      pages = JSON.parse(m[1]).map(abs);
    } catch (e) {
      pages = [];
    }
  }
  if (!pages.length) throw new Error("No pages found on this chapter.");
  return pages;
}

globalThis.source = {
  popularNovels: popularNovels,
  latestNovels: latestNovels,
  searchNovels: searchNovels,
  novelDetails: novelDetails,
  chapterList: chapterList,
  chapterContent: chapterContent,
  pageList: pageList,
};
