// Webnovel (webnovel.com) — Qidian International's official licensed-translation platform.
// Written independently against Kizuna's NovelSource contract (see docs/novel-sources/README.md).
//
// REWRITE NOTE #4 (2026-12-09): browsing (popular, latest, genre/sort) now calls the site's own
// listing API, m.webnovel.com/go/pcm/category/categoryAjax: JSON, real pages of 20 with `isLast`,
// orderBy + categoryId filters, no token. Note #3's www. /stories/ scrape broke on Android: after
// www.webnovel.com showed a Cloudflare check, the app sends that host's requests through its WebView,
// whose Android identity gets redirected to the client-rendered m. site, so the scrape found 0
// titles. The API reads the same on every path, so the spoofed desktop User-Agent is gone.
// chapterList reads both catalog layouts (www. and m.), and the JSON endpoints no longer need a
// _csrfToken, so the extra page load that fetched one is gone. Notes #3 and below are history.
//
// REWRITE NOTE #3: popularNovels/latestNovels previously scraped m.webnovel.com's ranking pages
// (REWRITE NOTE #2 below), which turned out to be a fixed, non-personalized top-20 list that
// completely ignores pageIndex (page 1 and page 300 come back byte-identical, confirmed live) -
// not a real feed at all, just always the same 20 books. Fixed here by doing what LNReader's own
// (real, working) Webnovel plugin does: fetch `www.webnovel.com/stories/novel` directly with a
// spoofed *desktop* User-Agent via the `headers` param on `Http.get`. `www.webnovel.com` only
// redirects to the broken m. subdomain when it detects an Android-looking UA - Kizuna's shared
// OkHttp client's UserAgentInterceptor only fills in its own default UA when a request doesn't
// already specify one (confirmed by reading UserAgentInterceptor.kt), so a plugin-supplied
// User-Agent header is honored as-is. `www.webnovel.com/stories/novel` is real, server-rendered,
// genuinely paginated HTML (confirmed live: page 1 vs page 2 return meaningfully different books),
// and its genre-browse URLs (`/stories/{genre-slug}`) are real working filters too - both were
// missed entirely in the earlier m.-subdomain-only investigation.
//
// - popularNovels/latestNovels scrape `www.webnovel.com/stories/{genre-or-"novel"}?orderBy=N`
//   (orderBy=1 popular, orderBy=5 time-updated - same codes LNReader's plugin uses). Listing items
//   are `.g_thumb` anchors (title attr, href) with `.g_thumb > img[data-original]` for cover.
// - searchNovels calls the site's own JSON API: `/go/pcm/search/result`. This (and the two
//   endpoints below) require a `_csrfToken` query param that must match a same-named cookie the
//   site sets on first visit — see `csrfToken()`, backed by the `Http.getCookie` bridge. Confirmed
//   identical response shape on m. as on www. Left on m.webnovel.com since it already works there
//   with the app's normal (Android) UA and isn't affected by the redirect issue above.
// - novelDetails and the first-chapter-content fetch both go through
//   `/go/pcm/chapter/getContent?bookId=X&chapterId=0`, which is what the real site calls to hydrate
//   a book page — it returns `bookInfo` (title/author/tags/etc) *and* the first chapter's body in
//   one response. There's no reliable "completed/ongoing" field in that payload, so `status` is
//   left unset rather than guessed.
// - chapterList fetches `/book/{bookId}/catalog` and parses the `__NEXT_DATA__` script tag's
//   `props.initialState.entities.chapter` map (keyed by chapterId, not an array). Chapter URLs are
//   synthesized as `/book/{bookId}/{chapterId}` — confirmed live that webnovel.com's routing is
//   purely ID-based and accepts that bare form directly (200, no slug needed), so these are real,
//   openable URLs, not just internal identifiers.
// - chapterContent calls `/go/pcm/chapter/getContent` again with the real chapterId parsed out of
//   the chapter URL.
//
// ALSO IMPORTANT: Webnovel paywalls most chapters after the first several free ones per novel.
// This plugin does not attempt to bypass that — chapterContent() on a locked chapter will just
// return whatever preview/teaser text (or emptiness) the API actually serves while logged out.
// chapterList() does not filter out locked chapters; they're listed like any other, since a reader
// should be able to see a novel's full chapter count even if some entries can't be opened. Each
// chapter entity in __NEXT_DATA__ carries `isAuth` (1 = free/accessible, 0 = needs unlock) and
// `isVip` (0 = free, 2 = VIP-only) — confirmed live against a real catalog page, both flags always
// agree — so `locked: ch.isAuth === 0` in chapterList()'s output lets the app show a lock badge
// instead of silently serving the shortened teaser with no indication why.

Register(JSON.stringify({
  id: "webnovel",
  name: "Webnovel",
  lang: "en",
  baseUrl: "https://m.webnovel.com",
  version: "4.6.0",
  supportsLatest: true,
  iconUrl: "https://www.google.com/s2/favicons?sz=64&domain=webnovel.com",
  // Genre: categoryId values of the listing API (categoryAjax's novelCategoryItems). The site lists
  // male- and female-leaning genres separately, so a few names come twice with a different lean.
  // Sort: the API's orderBy codes.
  filters: [
    {
      id: "genre",
      name: "Genre",
      options: [
        { label: "All", value: "" },
        { label: "Action", value: "70012" },
        { label: "Animation, Comics, Games", value: "70011" },
        { label: "Eastern", value: "70009" },
        { label: "Fantasy", value: "70002" },
        { label: "Fantasy Romance", value: "70016" },
        { label: "Games", value: "70008" },
        { label: "General", value: "70005" },
        { label: "History", value: "70003" },
        { label: "History Romance", value: "70015" },
        { label: "Horror", value: "70004" },
        { label: "LGBT+", value: "70019" },
        { label: "Realistic", value: "70010" },
        { label: "Romantic Comedy", value: "70020" },
        { label: "Sci-fi", value: "70006" },
        { label: "Sci-fi Romance", value: "70017" },
        { label: "Sports", value: "70007" },
        { label: "Teen", value: "70018" },
        { label: "Urban", value: "70001" },
        { label: "Urban Romance", value: "70014" },
        { label: "War", value: "70013" },
      ],
    },
    {
      id: "sort",
      name: "Sort Results By",
      options: [
        { label: "Popular", value: "1" },
        { label: "Recommended", value: "2" },
        { label: "Most Collections", value: "3" },
        { label: "Rating", value: "4" },
        { label: "Time Updated", value: "5" },
      ],
    },
  ],
}));

var BASE_URL = "https://m.webnovel.com/";

// The JSON endpoints answer a plain client without a token (checked 2026-12-09), but inside a
// browser that holds the _csrfToken cookie they want it sent back, so it's sent whenever there is
// one. (This used to load a page to get the cookie, a page that redirects to www., the part of the
// site behind Cloudflare checks.)
function csrfToken() {
  return Http.getCookie(BASE_URL, "_csrfToken") || "";
}

function absoluteUrl(url) {
  if (!url) return url;
  if (url.indexOf("http") === 0) return url;
  if (url.indexOf("//") === 0) return "https:" + url;
  return "https://m.webnovel.com" + url;
}

function coverUrl(bookId, coverUpdateTime) {
  return "https://book-pic.webnovel.com/bookcover/" + bookId +
    "?coverUpdateTime=" + (coverUpdateTime || Date.now()) + "&imageMogr2/thumbnail/600x";
}

// Both plain numeric book URLs ("/book/123") and slugged ones
// ("/book/some-title_123") end in the bookId - just take the trailing digits.
function bookIdFromUrl(url) {
  var path = url.split("?")[0].replace(/\/$/, "");
  var match = path.match(/(\d+)$/);
  return match ? match[1] : "";
}

// Webnovel stores a chapter's number and its title as separate fields (chapterIndex/chapterName),
// and chapterName is just the bare title - "Slave Caravan", not "Chapter 2 - Slave Caravan". Every
// other source here scrapes a title that already carries its own number, so using chapterName
// as-is left Webnovel the only source whose chapter list showed no numbering at all. Build the
// display name instead of trusting the raw field.
function chapterDisplayName(ch) {
  var title = (ch.chapterName || "").trim();
  var number = ch.chapterIndex;

  // A handful of books do embed the number in the title themselves; prefixing those too would
  // read as "Chapter 2: Chapter 2: Foo". Either an explicit chapter word ("Chapter 12: Foo",
  // "Ch.14 - Foo") or a leading number followed by punctuation ("13. Foo") counts as numbered.
  // A bare leading number does not: "100 Days of Summer" is a title, not chapter 100.
  if (/^(chapter|ch\.?|episode|ep\.?)\s*\d+/i.test(title) || /^\d+\s*[-:.)]/.test(title)) return title;

  if (!title) return "Chapter " + number;
  return "Chapter " + number + ": " + title;
}

// Chapter URLs are "/book/{bookId}/{chapterId}" (synthesized by chapterList - see file header).
function parseChapterUrl(url) {
  var path = url.split("?")[0].replace(/\/$/, "");
  var parts = path.split("/");
  var chapterMatch = (parts[parts.length - 1] || "").match(/(\d+)$/);
  var bookMatch = (parts[parts.length - 2] || "").match(/(\d+)$/);
  return {
    chapterId: chapterMatch ? chapterMatch[1] : "",
    bookId: bookMatch ? bookMatch[1] : "",
  };
}

// One page of the site's own listing API (what m.webnovel.com's category page loads): 20 books
// sorted by orderBy (1 popular, 2 recommended, 3 most collections, 4 rating, 5 time updated),
// optionally one genre (categoryId). JSON, so it reads the same whether the app fetched it directly
// or through its WebView (see the header's note #4).
function listing(orderBy, categoryId, page) {
  var get = function () {
    var url = BASE_URL + "go/pcm/category/categoryAjax?categoryType=1" +
      "&orderBy=" + encodeURIComponent(orderBy || "1") +
      "&pageIndex=" + page +
      (categoryId ? "&categoryId=" + encodeURIComponent(categoryId) : "") +
      "&_csrfToken=" + csrfToken();
    try {
      var j = JSON.parse(Http.get(url, "{}"));
      return j && j.code === 0 ? j.data : null;
    } catch (e) { return null; }
  };
  // In the app's WebView (Cloudflare) the site wants the token whenever its cookie is set, and the
  // first request of a session can go out before the app knows to read the cookie from there:
  // a failed first answer is asked again, with the token that's there now.
  var data = get() || get();
  var items = (data && data.items) || [];
  var novels = items.map(function (b) {
    return {
      title: b.bookName || "",
      url: BASE_URL + "book/" + b.bookId,
      cover: coverUrl(b.bookId, b.coverUpdateTime),
    };
  }).filter(function (n) { return n.title; });
  return JSON.stringify({
    novels: novels,
    hasNextPage: !!data && !data.isLast && novels.length > 0,
  });
}

function formatChapterBody(info) {
  var paragraphs = [];
  if (info.contents && info.contents.length) {
    paragraphs = info.contents.map(function (c) { return c.content || ""; });
  } else if (info.content) {
    paragraphs = [info.content];
  }

  var body = paragraphs
    .map(function (p) { return p.replace(/\r\n|\r|\n/g, "").trim(); })
    .filter(function (p) { return p; })
    // some books' paragraphs already come as "<p>…</p>"; wrapping those again nested them
    .map(function (p) { return /^<p[\s>]/i.test(p) ? p : "<p>" + p + "</p>"; })
    .join("");

  return info.chapterName ? ("<h2>" + info.chapterName + "</h2>" + body) : body;
}

globalThis.source = {

  popularNovels: function (page) {
    return listing("1", "", page);
  },

  latestNovels: function (page) {
    return listing("5", "", page);
  },

  // IMPORTANT: the app's filter sheet (genre/sort above) always calls searchNovels, never
  // popularNovels/latestNovels directly. So genre/sort browsing (no keyword) goes to the listing
  // API here too; the keyword-search API ignores categoryId.
  searchNovels: function (query, page, filtersJson) {
    var filters = JSON.parse(filtersJson || "{}");

    if (!query) {
      // Filters saved before 4.6.0 held www. genre slugs ("novel-fantasy-male"); only ids work now.
      var genre = /^\d+$/.test(filters.genre || "") ? filters.genre : "";
      return listing(filters.sort || "1", genre, page);
    }

    var searchUrl = BASE_URL + "go/pcm/search/result" +
      "?_csrfToken=" + csrfToken() +
      "&pageIndex=" + page +
      "&encryptType=3&_fsae=0" +
      "&keywords=" + encodeURIComponent(query);
    var json = Http.get(searchUrl, "{}");

    var data;
    try { data = JSON.parse(json); } catch (e) { data = null; }
    var bookInfo = data && data.data && data.data.bookInfo;
    var items = (bookInfo && bookInfo.bookItems) || [];

    var novels = items.map(function (b) {
      return {
        title: b.bookName || "",
        url: BASE_URL + "book/" + b.bookId,
        cover: coverUrl(b.bookId, b.coverUpdateTime),
      };
    }).filter(function (n) { return n.title && n.url; });

    return JSON.stringify({
      novels: novels,
      hasNextPage: !!bookInfo && !bookInfo.isLast && novels.length > 0,
    });
  },

  novelDetails: function (url) {
    var bookId = bookIdFromUrl(url);
    var apiUrl = BASE_URL + "go/pcm/chapter/getContent" +
      "?_csrfToken=" + csrfToken() +
      "&bookId=" + bookId + "&chapterId=0&encryptType=3&_fsae=0";
    var json = Http.get(apiUrl, "{}");

    var data;
    try { data = JSON.parse(json); } catch (e) { data = null; }
    var info = data && data.data && data.data.bookInfo;
    if (!info) return JSON.stringify({});

    var author = info.authorName || "";
    if (!author && info.authorItems) {
      author = info.authorItems.map(function (a) { return a.name; }).filter(Boolean).join(", ");
    }

    var genres = (info.tagInfos || []).map(function (t) { return t.tagName; }).filter(Boolean);

    return JSON.stringify({
      title: info.bookName || "",
      cover: coverUrl(bookId, info.coverUpdateTime),
      author: author,
      description: info.description || "",
      genres: genres,
    });
  },

  chapterList: function (novelUrl) {
    var bookId = bookIdFromUrl(novelUrl);
    var html = Http.get(BASE_URL + "book/" + bookId + "/catalog", "{}");

    // The catalog page is server-rendered HTML (checked live 2026-11-28; it used to carry a
    // __NEXT_DATA__ JSON blob, which is gone). Each chapter is
    //   <li ... data-cid="{chapterId}"> <a href="/book/{slug}_{bookId}/{slug}_{chapterId}" title="{name}">
    //     <i class="... _num ...">{index}</i> [<svg><use xlink:href="#i-lock"/></svg>] ...
    // The lock icon marks a chapter that needs unlocking. URLs stay "/book/{bookId}/{chapterId}"
    // as before, so chapters already in people's libraries keep their read progress.
    var decode = function (s) {
      return String(s).replace(/&#39;|&#x27;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, "<")
        .replace(/&gt;/g, ">").replace(/&nbsp;/g, " ").replace(/&amp;/g, "&");
    };
    var re = /<li[^>]*\bdata-cid="(\d+)"[^>]*>([\s\S]*?)<\/li>/g, m, seen = {}, chapters = [];
    while ((m = re.exec(html))) {
      var cid = m[1], body = m[2];
      if (seen[cid]) continue;
      seen[cid] = true;
      var num = body.match(/class="[^"]*\b_num\b[^"]*"[^>]*>\s*(\d+)\s*</);
      var title = body.match(/<a[^>]*\btitle="([^"]*)"/) || body.match(/<strong[^>]*>([\s\S]*?)<\/strong>/);
      chapters.push({
        chapterId: cid,
        chapterIndex: num ? parseInt(num[1], 10) : 0,
        chapterName: title ? decode(title[1]).trim() : "",
        locked: /#i-lock/.test(body),
      });
    }
    // The m. layout (what the app's WebView gets, see the header's note #4):
    //   <a ... href="https://m.webnovel.com/book/{bookId}/{chapterId}"><i class="styles_num__…"><span>{index}</span></i>
    //     [<svg …lock icon…>] <div><strong …><span>{name}</span></strong></div></a>
    // An <svg> in the row is the lock (3195 of Shadow Slave's 3245 chapters on both layouts).
    if (!chapters.length) {
      var mre = new RegExp('<a[^>]*href="[^"]*/book/' + bookId + '/(\\d+)"[^>]*>([\\s\\S]*?)</a>', "g");
      while ((m = mre.exec(html))) {
        var mcid = m[1], mbody = m[2];
        if (seen[mcid]) continue;
        seen[mcid] = true;
        var mnum = mbody.match(/class="[^"]*\bstyles_num[^"]*"[^>]*>\s*(?:<span>)?\s*(\d+)/);
        var mtitle = mbody.match(/<strong[^>]*>(?:\s*<span>)?([\s\S]*?)(?:<\/span>\s*)?<\/strong>/);
        chapters.push({
          chapterId: mcid,
          chapterIndex: mnum ? parseInt(mnum[1], 10) : 0,
          chapterName: mtitle ? decode(mtitle[1].replace(/<[^>]*>/g, "")).trim() : "",
          locked: /<svg\b/.test(mbody),
        });
      }
    }
    chapters = chapters
      .filter(function (ch) { return ch.chapterIndex >= 1; })
      .sort(function (a, b) { return a.chapterIndex - b.chapterIndex; });

    return JSON.stringify(chapters.map(function (ch) {
      return {
        name: chapterDisplayName(ch),
        url: BASE_URL + "book/" + bookId + "/" + ch.chapterId,
        chapterNumber: ch.chapterIndex,
        locked: ch.locked,
      };
    }));
  },

  chapterContent: function (chapterUrl) {
    var parsed = parseChapterUrl(chapterUrl);
    if (!parsed.bookId || !parsed.chapterId) return "";

    var apiUrl = BASE_URL + "go/pcm/chapter/getContent" +
      "?encryptType=3&_fsae=0" +
      "&_csrfToken=" + csrfToken() +
      "&bookId=" + parsed.bookId + "&chapterId=" + parsed.chapterId;
    var json = Http.get(apiUrl, "{}");

    var data;
    try { data = JSON.parse(json); } catch (e) { return ""; }
    var info = data && data.data && data.data.chapterInfo;
    if (!info) return "";

    return formatChapterBody(info);
  },

};
