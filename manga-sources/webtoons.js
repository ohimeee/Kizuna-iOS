// WEBTOON (webtoons.com, English): the official, free comics site. A Kizuna *manga* plugin.
//
// Site notes:
//   * Lists are server-rendered: `ul.webtoon_list li a` with data-title-no, `strong.title`, and the
//     cover in `img src`. Popular = /en/ranking/popular, Latest = today's originals by update,
//     search = /en/search?keyword= (Originals section; Canvas titles use another episode API).
//   * Episodes come from the mobile site's JSON API (all free episodes in one request):
//     m.webtoons.com/api/v1/webtoon/{titleNo}/episodes?pageSize=99999
//   * Episode pages list their images as `img._images[data-url]`.
//   * The image host (webtoon-phinf.pstatic.net) needs Referer https://www.webtoons.com/, which the
//     app sends from baseUrl.
//
// URLs stored by the app are the site's own paths: "/en/{genre}/{slug}/list?title_no={n}" for
// titles and the episode viewer path for chapters, so WebView opens the right page.

Register(JSON.stringify({
  id: "webtoons",
  name: "WEBTOON",
  lang: "en",
  baseUrl: "https://www.webtoons.com",
  version: "1.1.0",
  kind: "manga",
  supportsLatest: true,
  iconUrl: "https://www.webtoons.com/favicon.ico",
  filters: [
    {
      id: "genre",
      name: "Genre (when not searching)",
      options: [
        { label: "Any", value: "" },
        { label: "Drama", value: "drama" },
        { label: "Fantasy", value: "fantasy" },
        { label: "Comedy", value: "comedy" },
        { label: "Action", value: "action" },
        { label: "Slice of life", value: "slice_of_life" },
        { label: "Romance", value: "romance" },
        { label: "Superhero", value: "super_hero" },
        { label: "Sci-fi", value: "sf" },
        { label: "Thriller", value: "thriller" },
        { label: "Supernatural", value: "supernatural" },
        { label: "Mystery", value: "mystery" },
        { label: "Sports", value: "sports" },
        { label: "Historical", value: "historical" },
        { label: "Heartwarming", value: "heartwarming" },
        { label: "Horror", value: "horror" },
        { label: "Graphic novel", value: "graphic_novel" },
        { label: "Informative", value: "tiptoon" },
      ],
    },
    {
      id: "sort",
      name: "Sort (when not searching)",
      options: [
        { label: "Any", value: "" },
        { label: "by Popularity", value: "MANA" },
        { label: "by Likes", value: "LIKEIT" },
        { label: "by Date", value: "UPDATE" },
      ],
    },
  ],
}));

var BASE = "https://www.webtoons.com";
var DAYS = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

function get(url) {
  return fetchApi(url, { headers: { Referer: BASE + "/" } }).text();
}

/** Site path ("/en/...") of an absolute webtoons.com URL. */
function path(url) {
  return url.replace(/^https?:\/\/(www|m)\.webtoons\.com/, "");
}

function titleNo(url) {
  var m = /title_no=(\d+)/.exec(url);
  if (!m) throw new Error("not a WEBTOON title url: " + url);
  return m[1];
}

/** Title cards on a list page; Canvas (fan-made) titles are left out, see the notes above. */
function cards(html) {
  var sel = "ul.webtoon_list li a[data-title-no]";
  var hrefs = Html.selectAllAttr(html, sel, "href");
  var titles = Html.selectAllText(html, sel + " strong.title");
  var covers = Html.selectAllAttr(html, sel + " img", "src");
  var seen = {};
  var out = [];
  for (var i = 0; i < hrefs.length; i++) {
    var url = path(hrefs[i]);
    if (url.indexOf("/en/canvas/") === 0 || seen[url]) continue;
    seen[url] = true;
    out.push({
      title: titles.length === hrefs.length ? titles[i] : "Untitled",
      url: url,
      cover: covers.length === hrefs.length ? covers[i] : null,
    });
  }
  return out;
}

/** Big single-page lists (a genre has 1000+ titles) are shown 60 at a time. */
var PAGE_SIZE = 60;
function paged(list, page) {
  var start = (page - 1) * PAGE_SIZE;
  return { novels: list.slice(start, start + PAGE_SIZE), hasNextPage: start + PAGE_SIZE < list.length };
}

function popularNovels(page) {
  if (page > 1) return { novels: [], hasNextPage: false };
  return { novels: cards(get(BASE + "/en/ranking/popular")), hasNextPage: false };
}

function latestNovels(page) {
  var day = DAYS[new Date().getDay()];
  return paged(cards(get(BASE + "/en/originals/" + day + "?sortOrder=UPDATE")), page);
}

function searchNovels(query, page, filtersJson) {
  var filters = JSON.parse(filtersJson || "{}");
  if (!query && (filters.genre || filters.sort)) {
    // Without a genre: today's originals, the site's other list with the same three orders.
    var list = filters.genre ? "/en/genres/" + encodeURIComponent(filters.genre) : "/en/originals";
    return paged(cards(get(BASE + list + "?sortOrder=" + encodeURIComponent(filters.sort || "MANA"))), page);
  }
  if (!query) return popularNovels(page);
  var html = get(BASE + "/en/search?keyword=" + encodeURIComponent(query) + "&page=" + page);
  var novels = cards(html);
  return { novels: novels, hasNextPage: novels.length >= 20 };
}

function novelDetails(url) {
  var html = get(BASE + url);
  var status = Html.selectText(html, "p.day_info");
  return {
    title: Html.selectText(html, "h1.subj") || Html.selectAttr(html, "meta[property=\"og:title\"]", "content"),
    cover: Html.selectAttr(html, "meta[property=\"og:image\"]", "content") || null,
    author: Html.selectAllText(html, "div.author_area a.author").join(", ") || Html.selectOwnText(html, "div.author_area") || null,
    description: Html.selectText(html, "p.summary") || null,
    genres: Html.selectAllText(html, "h2.genre"),
    status: /completed/i.test(status) ? "Completed" : status ? "Ongoing" : null,
  };
}

function chapterList(url) {
  var no = titleNo(url);
  var out = [];
  var cursor = "";
  for (var guard = 0; guard < 50; guard++) {
    var api = "https://m.webtoons.com/api/v1/webtoon/" + no + "/episodes?pageSize=99999" + (cursor ? "&cursor=" + encodeURIComponent(cursor) : "");
    var res = JSON.parse(get(api)).result || {};
    var list = res.episodeList || [];
    list.forEach(function (e) {
      out.push({
        name: (e.episodeTitle || "Episode " + e.episodeNo).trim(),
        url: path(e.viewerLink),
        chapterNumber: e.episodeNo,
        dateUpload: e.exposureDateMillis || 0,
      });
    });
    if (!res.nextCursor || !list.length) break;
    cursor = String(res.nextCursor);
  }
  return out;
}

function chapterContent(url) {
  return "";
}

function pageList(url) {
  var html = get(BASE + url);
  var urls = Html.selectAllAttr(html, "#_imageList img._images", "data-url");
  if (!urls.length) urls = Html.selectAllAttr(html, "img._images", "data-url");
  if (!urls.length) throw new Error("No pages found. The episode may need you to sign in on webtoons.com.");
  return urls;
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
