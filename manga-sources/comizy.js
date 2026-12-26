// Comizy (comizy.io): manga, manhwa and manhua, mostly adult manhwa (an 18+ source).
// A Kizuna manga plugin. JSON only: the site's own public API, api.comizy.io, which its Next.js
// pages call without a login. No Cloudflare check on the API or the pages.
//
// API notes (read from the site's JS bundle and checked with curl):
//   * Lists and search: GET /titles/search?sort=&page=&q=&genres=&type=&status=&demographic=&format=
//     -> data.items + data.pagination.has_next (20 per page). Sorts that work: views, popular,
//     bookmarks, rating, latest (recently updated), newest (recently added), views_7days, ...
//     (a bad value's error lists them all). With q and no sort, results are by relevance.
//     `genres` takes a slug list ("action,comedy" = both).
//   * Title: GET /titles/by-slug/{slug}?include=details -> data.title (id, authors, artists,
//     genres, summary, status "Ongoing"/"Completed"). Its `chapters` stop at 50, so the list
//     comes from GET /titles/{id}/chapters (all chapters, newest first; `number` is the site's
//     reading order, the chapter number is only in the name).
//   * Pages: GET /titles/by-slug/{slug}/chapters/{chapterSlug}?include=details
//     -> data.chapter.pages[].url on *.cmzcdn.org, which answers 403 without a comizy.io
//     Referer; the app sends baseUrl as Referer for plugin images, so nothing extra is needed.
//
// URLs stored by the app are site paths: "/our-sunny-days", "/our-sunny-days/chapter-1".

Register(JSON.stringify({
  id: "comizy",
  name: "Comizy",
  lang: "en",
  baseUrl: "https://comizy.io",
  version: "1.1.0",
  kind: "manga",
  supportsLatest: true,
  iconUrl: "https://comizy.io/static/sites/comizy/icons/android-chrome-192x192.png",
  filters: [
    {
      id: "type",
      name: "Type",
      options: [
        { label: "Any", value: "" },
        { label: "Manga", value: "manga" },
        { label: "Manhwa", value: "manhwa" },
        { label: "Manhua", value: "manhua" },
      ],
    },
    {
      id: "genre",
      name: "Genres",
      options: [
        { label: "Any", value: "" },
        { label: "Action", value: "action" },
        { label: "Adaptation", value: "adaptation" },
        { label: "Adult", value: "adult" },
        { label: "Adventure", value: "adventure" },
        { label: "Anthology", value: "anthology" },
        { label: "Comedy", value: "comedy" },
        { label: "Comic", value: "comic" },
        { label: "Cooking", value: "cooking" },
        { label: "Demons", value: "demons" },
        { label: "Doujinshi", value: "doujinshi" },
        { label: "Drama", value: "drama" },
        { label: "Ecchi", value: "ecchi" },
        { label: "Fantasy", value: "fantasy" },
        { label: "Full Color", value: "full-color" },
        { label: "Game", value: "game" },
        { label: "Gender bender", value: "gender-bender" },
        { label: "Ghosts", value: "ghosts" },
        { label: "Harem", value: "harem" },
        { label: "Hentai", value: "hentai" },
        { label: "Historical", value: "historical" },
        { label: "Horror", value: "horror" },
        { label: "Isekai", value: "isekai" },
        { label: "Josei", value: "josei" },
        { label: "Long strip", value: "long-strip" },
        { label: "Magic", value: "magic" },
        { label: "Manga", value: "manga" },
        { label: "Manhua", value: "manhua" },
        { label: "Manhwa", value: "manhwa" },
        { label: "Martial arts", value: "martial-arts" },
        { label: "Mature", value: "mature" },
        { label: "Mecha", value: "mecha" },
        { label: "Medical", value: "medical" },
        { label: "Military", value: "military" },
        { label: "Monster", value: "monster" },
        { label: "Monster girls", value: "monster-girls" },
        { label: "Monsters", value: "monsters" },
        { label: "Music", value: "music" },
        { label: "Mystery", value: "mystery" },
        { label: "Office workers", value: "office-workers" },
        { label: "One shot", value: "one-shot" },
        { label: "Police", value: "police" },
        { label: "Psychological", value: "psychological" },
        { label: "Reincarnation", value: "reincarnation" },
        { label: "Romance", value: "romance" },
        { label: "School life", value: "school-life" },
        { label: "Sci fi", value: "sci-fi" },
        { label: "Science fiction", value: "science-fiction" },
        { label: "Shoujo", value: "shoujo" },
        { label: "Shoujo ai", value: "shoujo-ai" },
        { label: "Shounen", value: "shounen" },
        { label: "Shounen ai", value: "shounen-ai" },
        { label: "Slice of life", value: "slice-of-life" },
        { label: "Smut", value: "smut" },
        { label: "Soft Yaoi", value: "soft-yaoi" },
        { label: "Sports", value: "sports" },
        { label: "Super Power", value: "super-power" },
        { label: "Superhero", value: "superhero" },
        { label: "Supernatural", value: "supernatural" },
        { label: "Thriller", value: "thriller" },
        { label: "Time travel", value: "time-travel" },
        { label: "Tragedy", value: "tragedy" },
        { label: "Vampire", value: "vampire" },
        { label: "Vampires", value: "vampires" },
        { label: "Video games", value: "video-games" },
        { label: "Villainess", value: "villainess" },
        { label: "Web comic", value: "web-comic" },
        { label: "Webtoons", value: "webtoons" },
        { label: "Yaoi", value: "yaoi" },
        { label: "Yuri", value: "yuri" },
        { label: "Zombies", value: "zombies" },
      ],
    },
    {
      id: "format",
      name: "Format",
      options: [
        { label: "Any", value: "" },
        { label: "4-Koma", value: "4-koma" },
        { label: "Adaptation", value: "adaptation" },
        { label: "Full Color", value: "full-color" },
        { label: "Oneshot", value: "oneshot" },
        { label: "Web Comic", value: "web-comic" },
      ],
    },
    {
      id: "demographic",
      name: "Demographic",
      options: [
        { label: "Any", value: "" },
        { label: "Boy (Shounen + Seinen)", value: "shounen,seinen" },
        { label: "Girl (Shoujo + Josei)", value: "shoujo,josei" },
        { label: "Shounen", value: "shounen" },
        { label: "Shoujo", value: "shoujo" },
        { label: "Seinen", value: "seinen" },
        { label: "Josei", value: "josei" },
      ],
    },
    {
      id: "status",
      name: "Status",
      options: [
        { label: "Any", value: "" },
        { label: "Ongoing", value: "ongoing" },
        { label: "Completed", value: "completed" },
      ],
    },
    {
      id: "sort",
      name: "Sort",
      options: [
        // "": the API ranks a text search by relevance when no sort is given; browsing needs one.
        { label: "Best Match", value: "" },
        { label: "Latest Updated", value: "latest" },
        { label: "Recently Added", value: "newest" },
        { label: "Most Followed", value: "popular" },
        { label: "Highest Rating", value: "rating" },
        { label: "Most Viewed: Today", value: "views_today" },
        { label: "Most Viewed: 7 Days", value: "views_7days" },
        { label: "Most Viewed: 30 Days", value: "views_30days" },
        { label: "Most Viewed: All Time", value: "views" },
        { label: "Most Chapters", value: "chapters" },
      ],
    },
  ],
}));

var API = "https://api.comizy.io";

function api(path) {
  var data = fetchApi(API + path, { headers: { Referer: "https://comizy.io/" } }).json();
  if (!data || data.success === false) {
    throw new Error("Comizy: " + ((data && data.message) || "request failed") + " (" + path + ")");
  }
  return data.data;
}

function slugOf(url) {
  return (url || "").replace(/^https?:\/\/[^/]+/, "").replace(/^\/+/, "").split(/[/?#]/)[0];
}

function search(params, page) {
  var q = "?page=" + page;
  for (var k in params) if (params[k]) q += "&" + k + "=" + encodeURIComponent(params[k]);
  var data = api("/titles/search" + q);
  var items = data.items || [];
  var out = [];
  for (var i = 0; i < items.length; i++) {
    out.push({ title: items[i].name || "Untitled", url: "/" + items[i].slug, cover: items[i].cover || null });
  }
  return { novels: out, hasNextPage: !!(data.pagination && data.pagination.has_next) };
}

function popularNovels(page) {
  return search({ sort: "views" }, page);
}

function latestNovels(page) {
  return search({ sort: "latest" }, page);
}

function searchNovels(query, page, filtersJson) {
  var f = JSON.parse(filtersJson || "{}");
  return search({
    q: (query || "").trim(),
    sort: f.sort || ((query || "").trim() ? "" : "views"),
    genres: f.genre,
    type: f.type,
    status: f.status,
    demographic: f.demographic,
    format: f.format,
  }, page);
}

function title(url) {
  return api("/titles/by-slug/" + encodeURIComponent(slugOf(url)) + "?include=details").title;
}

function names(list) {
  var seen = {};
  var out = [];
  for (var i = 0; i < (list || []).length; i++) {
    var n = list[i] && list[i].name;
    if (n && !seen[n.toLowerCase()]) { seen[n.toLowerCase()] = true; out.push(n); }
  }
  return out;
}

function novelDetails(url) {
  var t = title(url);
  var status = (t.status || "").toLowerCase();
  var genres = names(t.genres);
  if (t.type && t.type.name) genres.unshift(t.type.name.charAt(0).toUpperCase() + t.type.name.slice(1));
  // The site lists every romanisation of a name as its own author; the first is the main one.
  // The app has no artist field: a different artist goes after the author.
  var people = names([(t.authors || [])[0], (t.artists || [])[0]]);
  return {
    title: t.name,
    cover: t.cover || null,
    author: people.join(", ") || null,
    description: (t.summary || "").replace(/\n{3,}/g, "\n\n").trim() || null,
    genres: genres,
    status: status === "completed" ? "Completed" : status === "ongoing" ? "Ongoing" : null,
  };
}

function chapterList(url) {
  var t = title(url);
  var chapters = api("/titles/" + encodeURIComponent(t.id) + "/chapters").chapters || [];
  chapters.sort(function (a, b) { return a.number - b.number; }); // oldest first
  var out = [];
  for (var i = 0; i < chapters.length; i++) {
    var c = chapters[i];
    var num = /(?:chapter|ch\.?|episode|ep\.?)\s*([\d.]+)/i.exec(c.name || "");
    var date = Date.parse(c.updated_at || "");
    out.push({
      name: c.name || "Chapter",
      url: c.url || "/" + t.slug + "/" + c.slug,
      chapterNumber: num ? parseFloat(num[1]) : -1,
      dateUpload: isNaN(date) ? 0 : date,
    });
  }
  return out;
}

function chapterContent(url) {
  return "";
}

function pageList(url) {
  var parts = (url || "").replace(/^https?:\/\/[^/]+/, "").replace(/^\/+/, "").split("/");
  if (parts.length < 2) throw new Error("Not a chapter link: " + url);
  var data = api("/titles/by-slug/" + encodeURIComponent(parts[0]) + "/chapters/" + encodeURIComponent(parts[1]) + "?include=details");
  var pages = (data.chapter && (data.chapter.pages || data.chapter.images)) || [];
  var out = [];
  for (var i = 0; i < pages.length; i++) {
    var u = typeof pages[i] === "string" ? pages[i] : pages[i] && pages[i].url;
    if (u) out.push(u);
  }
  if (!out.length) throw new Error("No pages found on this chapter.");
  return out;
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
