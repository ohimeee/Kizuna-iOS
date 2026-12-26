// MangaDex (mangadex.org) through its official public API, api.mangadex.org. JSON only, no
// scraping, no Cloudflare. A Kizuna *manga* plugin: same functions as a novel plugin, plus
// pageList(chapterUrl), which returns the chapter's image URLs instead of chapter text.
//
// API notes (https://api.mangadex.org/docs/):
//   * Lists: GET /manga with includes[]=cover_art; covers live at
//     uploads.mangadex.org/covers/{mangaId}/{fileName}.256.jpg (thumbnail size).
//   * Chapters: GET /manga/{id}/feed, at most 500 per request, paged with offset/total.
//     Chapters hosted elsewhere (externalUrl set, no pages on MangaDex) are left out, as Mihon's
//     MangaDex extension does: there is nothing to read in the app. Licensed titles (Solo
//     Leveling, My Dress-Up Darling...) often have only those; then chapterList says so instead
//     of returning an empty list that looks like a broken source.
//   * Pages: GET /at-home/server/{chapterId} gives a server baseUrl, the chapter hash and file
//     names; images are {baseUrl}/data/{hash}/{file}. The at-home URL is short-lived, so this is
//     asked for each time a chapter is opened rather than stored.
//   * Content ratings: safe, suggestive and erotica by default; no pornographic titles.
//   * Filters: the site's own tags (GET /manga/tag; ids don't change) as includedTags[], all picked
//     ones must match; publicationDemographic[], status[] and order[...]. They combine with a text
//     search. "Loli" and "Shota" are left out on purpose.
//   * Rate limit is ~5 requests/second per client; the app makes one request per action.
//   * API requests carry an honest "Kizuna/..." User-Agent (see HEADERS).
//
// URLs stored by the app: "/title/{mangaId}" for manga, "/chapter/{chapterId}" for chapters
// (the same paths as mangadex.org, so WebView opens the right page).

Register(JSON.stringify({
  id: "mangadex",
  name: "MangaDex",
  lang: "en",
  baseUrl: "https://mangadex.org",
  version: "1.3.0",
  kind: "manga",
  supportsLatest: true,
  // The cover host (uploads.mangadex.org) also turns browser User-Agents away.
  imageHeaders: { "User-Agent": "Kizuna/1.0 (+https://github.com/ohimeee/Kizuna-iOS)" },
  iconUrl: "https://mangadex.org/favicon.ico",
  filters: [
    {
      id: "genre",
      name: "Genre",
      options: [
        { label: "Any", value: "" },
        { label: "Action", value: "391b0423-d847-456f-aff0-8b0cfc03066b" },
        { label: "Adventure", value: "87cc87cd-a395-47af-b27a-93258283bbc6" },
        { label: "Boys' Love", value: "5920b825-4181-4a17-beeb-9918b0ff7a30" },
        { label: "Comedy", value: "4d32cc48-9f00-4cca-9b5a-a839f0764984" },
        { label: "Crime", value: "5ca48985-9a9d-4bd8-be29-80dc0303db72" },
        { label: "Drama", value: "b9af3a63-f058-46de-a9a0-e0c13906197a" },
        { label: "Fantasy", value: "cdc58593-87dd-415e-bbc0-2ec27bf404cc" },
        { label: "Girls' Love", value: "a3c67850-4684-404e-9b7f-c69850ee5da6" },
        { label: "Historical", value: "33771934-028e-4cb3-8744-691e866a923e" },
        { label: "Horror", value: "cdad7e68-1419-41dd-bdce-27753074a640" },
        { label: "Isekai", value: "ace04997-f6bd-436e-b261-779182193d3d" },
        { label: "Magical Girls", value: "81c836c9-914a-4eca-981a-560dad663e73" },
        { label: "Mecha", value: "50880a9d-5440-4732-9afb-8f457127e836" },
        { label: "Medical", value: "c8cbe35b-1b2b-4a3f-9c37-db84c4514856" },
        { label: "Mystery", value: "ee968100-4191-4968-93d3-f82d72be7e46" },
        { label: "Philosophical", value: "b1e97889-25b4-4258-b28b-cd7f4d28ea9b" },
        { label: "Psychological", value: "3b60b75c-a2d7-4860-ab56-05f391bb889c" },
        { label: "Romance", value: "423e2eae-a7a2-4a8b-ac03-a8351462d71d" },
        { label: "Sci-Fi", value: "256c8bd9-4904-4360-bf4f-508a76d67183" },
        { label: "Slice of Life", value: "e5301a23-ebd9-49dd-a0cb-2add944c7fe9" },
        { label: "Sports", value: "69964a64-2f90-4d33-beeb-f3ed2875eb4c" },
        { label: "Superhero", value: "7064a261-a137-4d3a-8848-2d385de3a99c" },
        { label: "Thriller", value: "07251805-a27e-4d59-b488-f0bfbec15168" },
        { label: "Tragedy", value: "f8f62932-27da-4fe4-8ee1-6779a8c5edba" },
        { label: "Wuxia", value: "acc803a4-c95a-4c22-86fc-eb6b582d82a2" },
      ],
    },
    {
      id: "theme",
      name: "Theme",
      options: [
        { label: "Any", value: "" },
        { label: "Aliens", value: "e64f6742-c834-471d-8d72-dd51fc02b835" },
        { label: "Animals", value: "3de8c75d-8ee3-48ff-98ee-e20a65c86451" },
        { label: "Cooking", value: "ea2bc92d-1c26-4930-9b7c-d5c0dc1b6869" },
        { label: "Crossdressing", value: "9ab53f92-3eed-4e9b-903a-917c86035ee3" },
        { label: "Delinquents", value: "da2d50ca-3018-4cc0-ac7a-6b7d472a29ea" },
        { label: "Demons", value: "39730448-9a5f-48a2-85b0-a70db87b1233" },
        { label: "Genderswap", value: "2bd2e8d0-f146-434a-9b51-fc9ff2c5fe6a" },
        { label: "Ghosts", value: "3bb26d85-09d5-4d2e-880c-c34b974339e9" },
        { label: "Gyaru", value: "fad12b5e-68ba-460e-b933-9ae8318f5b65" },
        { label: "Harem", value: "aafb99c1-7f60-43fa-b75f-fc9502ce29c7" },
        { label: "Incest", value: "5bd0e105-4481-44ca-b6e7-7544da56b1a3" },
        { label: "Mafia", value: "85daba54-a71c-4554-8a28-9901a8b0afad" },
        { label: "Magic", value: "a1f53773-c69a-4ce5-8cab-fffcd90b1565" },
        { label: "Mahjong", value: "cb562697-929f-4d28-9d66-6d3995bf2592" },
        { label: "Martial Arts", value: "799c202e-7daa-44eb-9cf7-8a3c0441531e" },
        { label: "Military", value: "ac72833b-c4e9-4878-b9db-6c8a4a99444a" },
        { label: "Monster Girls", value: "dd1f77c5-dea9-4e2b-97ae-224af09caf99" },
        { label: "Monsters", value: "36fd93ea-e8b8-445e-b836-358f02b3d33d" },
        { label: "Music", value: "f42fbf9e-188a-447b-9fdc-f19dc1e4d685" },
        { label: "Ninja", value: "489dd859-9b61-4c37-af75-5b18e88daafc" },
        { label: "Office Workers", value: "92d6d951-ca5e-429c-ac78-451071cbf064" },
        { label: "Police", value: "df33b754-73a3-4c54-80e6-1a74a8058539" },
        { label: "Post-Apocalyptic", value: "9467335a-1b83-4497-9231-765337a00b96" },
        { label: "Reincarnation", value: "0bc90acb-ccc1-44ca-a34a-b9f3a73259d0" },
        { label: "Reverse Harem", value: "65761a2a-415e-47f3-bef2-a9dababba7a6" },
        { label: "Samurai", value: "81183756-1453-4c81-aa9e-f6e1b63be016" },
        { label: "School Life", value: "caaa44eb-cd40-4177-b930-79d3ef2afe87" },
        { label: "Supernatural", value: "eabc5b4c-6aff-42f3-b657-3e90cbd00b75" },
        { label: "Survival", value: "5fff9cde-849c-4d78-aab0-0d52b2ee1d25" },
        { label: "Time Travel", value: "292e862b-2d17-4062-90a2-0356caa4ae27" },
        { label: "Traditional Games", value: "31932a7e-5b8e-49a6-9f12-2afa39dc544c" },
        { label: "Vampires", value: "d7d1730f-6eb0-4ba6-9437-602cac38664c" },
        { label: "Video Games", value: "9438db5a-7e2a-4ac0-b39e-e0d95a34b8a8" },
        { label: "Villainess", value: "d14322ac-4d6f-4e9b-afd9-629d5f4d8a41" },
        { label: "Virtual Reality", value: "8c86611e-fab7-4986-9dec-d1a2f44acdd5" },
        { label: "Zombies", value: "631ef465-9aba-4afb-b0fc-ea10efe274a8" },
      ],
    },
    {
      id: "format",
      name: "Format",
      options: [
        { label: "Any", value: "" },
        { label: "4-Koma", value: "b11fda93-8f1d-4bef-b2ed-8803d3733170" },
        { label: "Adaptation", value: "f4122d1c-3b44-44d0-9936-ff7502c39ad3" },
        { label: "Anthology", value: "51d83883-4103-437c-b4b1-731cb73d786c" },
        { label: "Award Winning", value: "0a39b5a1-b235-4886-a747-1d05d216532d" },
        { label: "Doujinshi", value: "b13b2a48-c720-44a9-9c77-39c9979373fb" },
        { label: "Fan Colored", value: "7b2ce280-79ef-4c09-9b58-12b7c23a9b78" },
        { label: "Full Color", value: "f5ba408b-0e7a-484d-8d49-4e9125ac96de" },
        { label: "Long Strip", value: "3e2b8dae-350e-4ab8-a8ce-016e844b9f0d" },
        { label: "Official Colored", value: "320831a8-4026-470b-94f6-8353740e6f04" },
        { label: "Oneshot", value: "0234a31e-a729-4e28-9d6a-3f87c4966b9e" },
        { label: "Self-Published", value: "891cf039-b895-47f0-9229-bef4c96eccd4" },
        { label: "Web Comic", value: "e197df38-d0e7-43b5-9b09-2842d0c326dd" },
      ],
    },
    {
      id: "demographic",
      name: "Demographic",
      options: [
        { label: "Any", value: "" },
        { label: "Shounen", value: "shounen" },
        { label: "Shoujo", value: "shoujo" },
        { label: "Seinen", value: "seinen" },
        { label: "Josei", value: "josei" },
        { label: "None", value: "none" },
      ],
    },
    {
      id: "status",
      name: "Status",
      options: [
        { label: "Any", value: "" },
        { label: "Ongoing", value: "ongoing" },
        { label: "Completed", value: "completed" },
        { label: "Hiatus", value: "hiatus" },
        { label: "Cancelled", value: "cancelled" },
      ],
    },
    {
      id: "sort",
      name: "Sort",
      options: [
        { label: "Best match", value: "" },
        { label: "Most follows", value: "followedCount.desc" },
        { label: "Latest upload", value: "latestUploadedChapter.desc" },
        { label: "Highest rating", value: "rating.desc" },
        { label: "Recently added", value: "createdAt.desc" },
        { label: "Oldest upload", value: "latestUploadedChapter.asc" },
        { label: "Title ascending", value: "title.asc" },
        { label: "Title descending", value: "title.desc" },
        { label: "Lowest rating", value: "rating.asc" },
        { label: "Fewest follows", value: "followedCount.asc" },
        { label: "Oldest added", value: "createdAt.asc" },
        { label: "Year ascending", value: "year.asc" },
        { label: "Year descending", value: "year.desc" },
      ],
    },
  ],
}));

var API = "https://api.mangadex.org";
var PAGE_SIZE = 24;
var RATINGS = "&contentRating[]=safe&contentRating[]=suggestive&contentRating[]=erotica";
var LANG = "en";

// MangaDex wants API clients to name themselves and turns away browser User-Agents ("if this
// isn't a browser, don't send a browser UA"), so the app's default browser UA is replaced here.
var HEADERS = { "User-Agent": "Kizuna/1.0 (+https://github.com/ohimeee/Kizuna-iOS)" };

function api(path) {
  var data = fetchApi(API + path, { headers: HEADERS }).json();
  if (data.result === "error") {
    var e = (data.errors && data.errors[0]) || {};
    throw new Error("MangaDex: " + (e.detail || e.title || "request failed"));
  }
  return data;
}

function title(attrs) {
  var t = attrs.title || {};
  if (t.en) return t.en;
  var alt = attrs.altTitles || [];
  for (var i = 0; i < alt.length; i++) if (alt[i].en) return alt[i].en;
  for (var k in t) return t[k];
  return "Untitled";
}

function coverOf(manga, size) {
  var rels = manga.relationships || [];
  for (var i = 0; i < rels.length; i++) {
    if (rels[i].type === "cover_art" && rels[i].attributes) {
      return "https://uploads.mangadex.org/covers/" + manga.id + "/" + rels[i].attributes.fileName + (size || ".256.jpg");
    }
  }
  return null;
}

function listing(query) {
  return function (page) {
    var offset = (page - 1) * PAGE_SIZE;
    var data = api(
      "/manga?limit=" + PAGE_SIZE + "&offset=" + offset + "&includes[]=cover_art" + RATINGS +
        "&availableTranslatedLanguage[]=" + LANG + "&hasAvailableChapters=true" + query
    );
    return {
      novels: data.data.map(function (m) {
        return { title: title(m.attributes), url: "/title/" + m.id, cover: coverOf(m) };
      }),
      hasNextPage: offset + data.data.length < data.total,
    };
  };
}

function mangaId(url) {
  var m = /\/title\/([0-9a-f-]{36})/.exec(url);
  if (!m) throw new Error("not a MangaDex title url: " + url);
  return m[1];
}

function chapterId(url) {
  var m = /\/chapter\/([0-9a-f-]{36})/.exec(url);
  if (!m) throw new Error("not a MangaDex chapter url: " + url);
  return m[1];
}

function popularNovels(page) {
  return listing("&order[followedCount]=desc")(page);
}

function latestNovels(page) {
  return listing("&order[latestUploadedChapter]=desc")(page);
}

function searchNovels(query, page, filtersJson) {
  var filters = JSON.parse(filtersJson || "{}");
  var sort = (filters.sort || "relevance.desc").split(".");
  var q = "&order[" + sort[0] + "]=" + sort[1];
  if (query) q += "&title=" + encodeURIComponent(query);
  [filters.genre, filters.theme, filters.format].forEach(function (tag) {
    if (tag) q += "&includedTags[]=" + encodeURIComponent(tag);
  });
  if (filters.demographic) q += "&publicationDemographic[]=" + encodeURIComponent(filters.demographic);
  if (filters.status) q += "&status[]=" + encodeURIComponent(filters.status);
  return listing(q)(page);
}

function novelDetails(url) {
  var m = api("/manga/" + mangaId(url) + "?includes[]=cover_art&includes[]=author&includes[]=artist").data;
  var a = m.attributes;
  var people = [];
  (m.relationships || []).forEach(function (r) {
    if ((r.type === "author" || r.type === "artist") && r.attributes && people.indexOf(r.attributes.name) < 0) {
      people.push(r.attributes.name);
    }
  });
  var desc = a.description || {};
  var status = { ongoing: "Ongoing", completed: "Completed", hiatus: "On hiatus", cancelled: "Cancelled" }[a.status];
  return {
    title: title(a),
    cover: coverOf(m, ".512.jpg"),
    author: people.join(", ") || null,
    description: desc.en || (function () { for (var k in desc) return desc[k]; return null; })(),
    genres: (a.tags || [])
      .filter(function (t) { return t.attributes && t.attributes.group === "genre"; })
      .map(function (t) { return t.attributes.name.en; }),
    status: status || null,
  };
}

function chapterList(url) {
  var id = mangaId(url);
  var out = [];
  var externalHost = null;
  var offset = 0;
  var total = 1;
  while (offset < total) {
    var data = api(
      "/manga/" + id + "/feed?limit=500&offset=" + offset + "&translatedLanguage[]=" + LANG +
        "&order[volume]=asc&order[chapter]=asc" + RATINGS
    );
    total = data.total;
    offset += data.data.length;
    if (data.data.length === 0) break;
    data.data.forEach(function (c) {
      var a = c.attributes;
      if (a.externalUrl || a.pages === 0) {
        if (a.externalUrl) externalHost = externalHost || host(a.externalUrl);
        return;
      }
      var name = (a.volume ? "Vol. " + a.volume + " " : "") + (a.chapter ? "Ch. " + a.chapter : "Oneshot");
      if (a.title) name += " - " + a.title;
      out.push({
        name: name,
        url: "/chapter/" + c.id,
        chapterNumber: a.chapter ? parseFloat(a.chapter) : -1,
        dateUpload: a.publishAt ? Date.parse(a.publishAt) : 0,
      });
    });
  }
  if (!out.length && externalHost) {
    throw new Error(
      "MangaDex doesn't host this title's English chapters: it's an official, licensed release, " +
        "published on " + externalHost + "."
    );
  }
  return out;
}

function chapterContent(url) {
  return "";
}

function host(url) {
  var m = /^https?:\/\/(?:www\.)?([^\/?#]+)/.exec(url);
  return m ? m[1] : "another site";
}

function pageList(url) {
  if (/^https?:/.test(url)) {
    throw new Error("This chapter is published on " + host(url) + ", not on MangaDex. Open it in the browser to read it there.");
  }
  var data = api("/at-home/server/" + chapterId(url));
  var base = data.baseUrl + "/data/" + data.chapter.hash + "/";
  return data.chapter.data.map(function (file) {
    return base + file;
  });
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
