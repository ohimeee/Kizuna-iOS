// Madara: the WordPress "WP Manga" theme that hundreds of manga sites run on. One theme, many
// sites: scripts/gen-themes.mjs puts a `var SITE = {...}` line above this code for each site in
// madara/sites.json and writes madara/<id>.js plus its manga index entry.
//
// Site layout (the same one Keiyoushi's Madara code reads):
//   * Lists: {base}/{mangaPath}/page/{n}/?m_orderby=views|latest, items `div.page-item-detail`
//     (title link `div.post-title a`, cover `div.item-thumb img`). Search: {base}/page/{n}/
//     ?s=...&post_type=wp-manga, items `div.c-tabs-item__content` (cover `div.tab-thumb img`).
//   * Covers come lazy-loaded in data-src / data-lazy-src / srcset / src; "-110x150" style size
//     suffixes are removed to get the full image.
//   * Chapters: `li.wp-manga-chapter` on the title page, else POST {title url}ajax/chapters/,
//     else the old admin-ajax.php `manga_get_chapters` call. Listed newest first.
//   * Pages: `div.page-break img` on {chapter url}?style=list (all pages on one screen).
//   * Dates differ per site: "16.01.2026", "January 5, 2024", "2 hours ago"... parsed by
//     parseDate; a site's `dateFormat: "dd/MM/yyyy"` settles day/month order for slashes.
//
// URLs stored by the app are site paths ("/manga/martial-peak/"), resolved against baseUrl.

var S = SITE;
var BASE = S.baseUrl.replace(/\/+$/, "");
var MANGA_PATH = S.mangaPath || "manga";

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

function post(url, body) {
  return fetchApi(url, {
    method: "POST",
    body: body,
    headers: {
      Referer: BASE + "/",
      "X-Requested-With": "XMLHttpRequest",
      "Content-Type": "application/x-www-form-urlencoded; charset=UTF-8",
    },
  }).text();
}

function abs(u) {
  u = (u || "").trim();
  if (!u) return u;
  if (/^https?:\/\//i.test(u)) return u;
  if (u.indexOf("//") === 0) return "https:" + u;
  return BASE + (u.charAt(0) === "/" ? "" : "/") + u;
}

/** The site path of a URL on this site (other hosts stay absolute). */
function rel(u) {
  var a = abs(u);
  var host = BASE.replace(/^https?:\/\/(www\.)?/i, "");
  var m = /^https?:\/\/(www\.)?([^/]+)(\/.*)?$/i.exec(a);
  return m && m[2] === host ? m[3] || "/" : a;
}

/** Full-size image from a WordPress thumbnail ("cover-110x150.jpg" -> "cover.jpg"). */
function fullSize(u) {
  return u ? unwrapCdn(u).replace(/-\d+x\d+(\.\w+)(\?.*)?$/, "$1$2") : u;
}

/** The largest candidate of a srcset ("a.jpg 110w, b.jpg 175w" -> "b.jpg"). */
function fromSrcset(s) {
  var parts = (s || "").split(",").map(function (p) { return p.trim().split(/\s+/)[0]; }).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : "";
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

/** Image URLs for every element matching `sel`, taking whichever lazy-load attribute is set. */
function images(html, sel) {
  var lists = [
    Html.selectAllAttr(html, sel, "data-src"),
    Html.selectAllAttr(html, sel, "data-lazy-src"),
    Html.selectAllAttr(html, sel, "srcset").map(fromSrcset),
    Html.selectAllAttr(html, sel, "data-cfsrc"),
    Html.selectAllAttr(html, sel, "src"),
  ];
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
    out.push(u ? abs(u) : "");
  }
  return out;
}

function cards(html, item, thumb) {
  var hrefs = Html.selectAllAttr(html, item + " div.post-title a", "href");
  var titles = Html.selectAllText(html, item + " div.post-title a");
  var covers = perCard(images(html, item + " " + thumb + " img"), hrefs.length);
  var out = [];
  for (var i = 0; i < hrefs.length; i++) {
    out.push({
      title: titles[i] || "Untitled",
      url: rel(hrefs[i]),
      cover: covers.length === hrefs.length && covers[i] ? fullSize(covers[i]) : null,
    });
  }
  return out;
}

function listing(order, page) {
  var html = get(BASE + "/" + MANGA_PATH + "/page/" + page + "/?m_orderby=" + order);
  var novels = cards(html, "div.page-item-detail", "div.item-thumb");
  return { novels: novels, hasNextPage: novels.length >= 10 };
}

function popularNovels(page) {
  return listing("views", page);
}

function latestNovels(page) {
  return listing("latest", page);
}

function searchNovels(query, page, filtersJson) {
  var pick = picked(filtersJson);
  if (!query && !pick) return popularNovels(page);
  if (!query && pick.path) {
    var own = cards(get(BASE + pick.path + "page/" + page + "/?" + pick.params.slice(1)), "div.page-item-detail", "div.item-thumb");
    return { novels: own, hasNextPage: own.length >= 10 };
  }
  var html = get(BASE + "/page/" + page + "/?s=" + encodeURIComponent(query) + "&post_type=wp-manga" + (pick ? pick.params : ""));
  var novels = cards(html, "div.c-tabs-item__content", "div.tab-thumb");
  // Some sites show search results like their lists.
  if (!novels.length) novels = cards(html, "div.page-item-detail", "div.item-thumb");
  return { novels: novels, hasNextPage: novels.length >= 10 };
}

function statusOf(html) {
  var rows = Html.selectAllText(html, "div.post-content_item");
  for (var i = 0; i < rows.length; i++) {
    var m = /^status\s*(.*)$/i.exec(rows[i]);
    if (!m) continue;
    var s = m[1].toLowerCase();
    if (/complet|finish|end/.test(s)) return "Completed";
    if (/hiatus|pause/.test(s)) return "On hiatus";
    if (/cancel|drop/.test(s)) return "Cancelled";
    if (/going|updat|releas/.test(s)) return "Ongoing";
  }
  return null;
}

function novelDetails(url) {
  var html = get(abs(url));
  var people = Html.selectAllText(html, "div.author-content a").concat(Html.selectAllText(html, "div.artist-content a"));
  var unique = people.filter(function (p, i) { return p && people.indexOf(p) === i; });
  var cover = images(html, "div.summary_image img")[0];
  return {
    title:
      Html.selectOwnText(html, "div.post-title h1") ||
      Html.selectText(html, "div.post-title h1, div.post-title h3") ||
      Html.selectText(html, "#manga-title h1, div.mtp-head h1") ||
      // Restyled title pages: the browser tab's "Nano Machine – Site name".
      Html.selectText(html, "head title").split(/\s[\u2013\u2014|]\s/)[0].trim(),
    cover: cover ? fullSize(cover) : null,
    author: unique.join(", ") || null,
    description:
      Html.selectText(html, "div.description-summary div.summary__content") ||
      Html.selectText(html, "div.summary__content") ||
      Html.selectText(html, "div.manga-excerpt") ||
      null,
    genres: Html.selectAllText(html, "div.genres-content a"),
    status: statusOf(html),
  };
}

// ---- dates ----------------------------------------------------------------------------------
var MONTHS = { jan: 0, feb: 1, mar: 2, apr: 3, may: 4, jun: 5, jul: 6, aug: 7, sep: 8, oct: 9, nov: 10, dec: 11 };
var UNIT_MS = { sec: 1e3, min: 6e4, hour: 36e5, day: 864e5, week: 6048e5, month: 2592e6, year: 31536e6 };

function parseDate(raw) {
  var s = (raw || "").trim().toLowerCase();
  if (!s) return 0;
  var now = Date.now();
  var m = /(\d+)\s*(sec|min|hour|day|week|month|year)/.exec(s);
  if (m && /ago/.test(s)) return now - Number(m[1]) * UNIT_MS[m[2]];
  if (/^(today|just now|now)/.test(s)) return now;
  if (/^yesterday/.test(s)) return now - UNIT_MS.day;
  if ((m = /^(\d{4})-(\d{1,2})-(\d{1,2})/.exec(s))) return new Date(+m[1], +m[2] - 1, +m[3]).getTime();
  if ((m = /^(\d{1,2})([./-])(\d{1,2})\2(\d{2,4})$/.exec(s))) {
    var dayFirst = m[2] === "." || /^dd/i.test(S.dateFormat || "");
    var y = +m[4] < 100 ? 2000 + +m[4] : +m[4];
    return dayFirst ? new Date(y, +m[3] - 1, +m[1]).getTime() : new Date(y, +m[1] - 1, +m[3]).getTime();
  }
  if ((m = /([a-z]{3})[a-z]*\.?\s+(\d{1,2})(?:st|nd|rd|th)?,?\s+(\d{4})/.exec(s)) && m[1] in MONTHS) {
    return new Date(+m[3], MONTHS[m[1]], +m[2]).getTime();
  }
  if ((m = /(\d{1,2})(?:st|nd|rd|th)?\s+([a-z]{3})[a-z]*\.?,?\s+(\d{4})/.exec(s)) && m[2] in MONTHS) {
    return new Date(+m[3], MONTHS[m[2]], +m[1]).getTime();
  }
  return 0;
}

// ---- chapters and pages ---------------------------------------------------------------------
function chaptersIn(html) {
  var sel = "li.wp-manga-chapter";
  var urls = Html.selectAllAttr(html, sel + " > a", "href");
  var names = Html.selectAllText(html, sel + " > a");
  var dates = Html.selectAllText(html, sel + " span.chapter-release-date");
  // New chapters often show "2 hours ago" as a link title instead of a date.
  var recent = Html.selectAllAttr(html, sel + " span.chapter-release-date a", "title");
  var out = [];
  for (var i = 0; i < urls.length; i++) {
    var name = (names[i] || "").replace(/\s+/g, " ").trim() || "Chapter " + (urls.length - i);
    var num = /(?:chapter|ch\.?|episode|ep\.?)\s*([\d.]+)/i.exec(name) || /chapter-([\d]+(?:[.-]\d+)?)/i.exec(urls[i]);
    var when = dates.length === urls.length ? dates[i] : "";
    if (!when && recent.length === urls.length) when = recent[i];
    out.push({
      name: name,
      url: rel(urls[i]),
      chapterNumber: num ? parseFloat(num[1].replace("-", ".")) : -1,
      dateUpload: parseDate(when),
    });
  }
  return out;
}

/**
 * Madara look-alikes (e.g. ZinManga) that load chapters from a JSON API instead:
 * /api/comics/{slug}/chapters?per_page=100&page=N (newest first, may repeat chapters).
 */
function chaptersFromApi(html) {
  var m = /\/api\/comics\/([^"'\/?#]+)\/chapters/.exec(html);
  if (!m) return [];
  var slug = m[1];
  var seen = {};
  var out = [];
  for (var page = 1, last = 1; page <= last && page <= 60; page++) {
    var data = JSON.parse(get(BASE + "/api/comics/" + slug + "/chapters?per_page=100&page=" + page)).data || {};
    last = data.last_page || 1;
    (data.chapters || []).forEach(function (c) {
      if (!c.chapter_slug || seen[c.chapter_slug]) return;
      seen[c.chapter_slug] = true;
      out.push({
        name: c.chapter_name || "Chapter " + c.chapter_num,
        url: "/" + MANGA_PATH + "/" + slug + "/" + c.chapter_slug,
        chapterNumber: typeof c.chapter_num === "number" ? c.chapter_num : parseFloat(c.chapter_num) || -1,
        dateUpload: c.updated_at ? Date.parse(c.updated_at) || 0 : 0,
      });
    });
  }
  return out;
}

function chapterList(url) {
  var page = abs(url);
  var html = get(page);
  var list = chaptersIn(html);
  if (!list.length) list = chaptersFromApi(html);
  if (!list.length) {
    try {
      list = chaptersIn(post(page.replace(/\/?$/, "/") + "ajax/chapters/", ""));
    } catch (e) {
      list = [];
    }
  }
  if (!list.length) {
    var id = Html.selectAttr(html, "#manga-chapters-holder", "data-id") || Html.selectAttr(html, "[data-post]", "data-post");
    if (id) {
      try {
        list = chaptersIn(post(BASE + "/wp-admin/admin-ajax.php", "action=manga_get_chapters&manga=" + encodeURIComponent(id)));
      } catch (e) {
        list = [];
      }
    }
  }
  return list.reverse(); // oldest first, like the other sources
}

function chapterContent(url) {
  return "";
}

function pageList(url) {
  var u = abs(url);
  var html = get(u + (u.indexOf("?") < 0 ? "?style=list" : "&style=list"));
  var pages = images(html, "div.page-break img").filter(Boolean);
  if (!pages.length) pages = images(html, "div.reading-content img").filter(Boolean);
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
