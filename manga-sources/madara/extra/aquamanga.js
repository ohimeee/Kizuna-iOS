
// ---- Aqua Manga: Madara underneath, but its lists and title pages are the site's own design --------
// (div names from Keiyoushi's Aqua Manga code). Chapters are all on the title page; chapter pages are
// plain Madara. Its Status filter gives random titles, so it isn't offered.

function aquaList(params, page) {
  var html = get(BASE + "/manga/" + (page > 1 ? "page/" + page + "/" : "") + "?" + params);
  var card = "article.aqua-manga-card ";
  var urls = Html.selectAllAttr(html, card + ".aqua-manga-card__title a", "href");
  var titles = Html.selectAllText(html, card + ".aqua-manga-card__title a");
  var covers = perCard(images(html, card + "img.aqua-manga-card__cover"), urls.length);
  return {
    novels: urls.map(function (u, i) {
      return { title: titles[i] || "Untitled", url: rel(u), cover: covers[i] ? fullSize(covers[i]) : null };
    }),
    hasNextPage: Html.selectAllAttr(html, "a.next", "href").length > 0,
  };
}

source.popularNovels = function (page) {
  return aquaList("m_orderby=views", page);
};

source.latestNovels = function (page) {
  return aquaList("m_orderby=latest", page);
};

source.searchNovels = function (query, page, filtersJson) {
  var pick = picked(filtersJson);
  var params = pick ? pick.params.slice(1) : "";
  if (!/(^|&)m_orderby=/.test(params)) params = "m_orderby=views" + (params ? "&" + params : "");
  return aquaList(params + (query ? "&search=" + encodeURIComponent(query) : ""), page);
};

source.novelDetails = function (url) {
  var html = get(abs(url));
  var people = Html.selectAllText(html, '.aqua-sp-fact a[href*="/manga-author/"], .aqua-sp-fact a[href*="/manga-artist/"]');
  var status = Html.selectText(html, ".aqua-sp-status").toLowerCase();
  var cover = images(html, "img.aqua-series-cover__img")[0];
  return {
    title: Html.selectText(html, ".aqua-series-info__title"),
    cover: cover ? fullSize(cover) : null,
    author: people.filter(function (p, i) { return p && people.indexOf(p) === i; }).join(", ") || null,
    description: Html.selectAllText(html, ".aqua-series-synopsis p").filter(Boolean).join("\n\n") || Html.selectText(html, ".aqua-series-synopsis") || null,
    genres: Html.selectAllText(html, ".aqua-series-genre-pill"),
    status: /complet|end/.test(status) ? "Completed" : /hiatus|hold/.test(status) ? "On hiatus" : /cancel|drop/.test(status) ? "Cancelled" : /going/.test(status) ? "Ongoing" : null,
  };
};

source.chapterList = function (url) {
  var html = get(abs(url));
  var urls = Html.selectAllAttr(html, "a.aqua-ch-item", "href");
  var names = Html.selectAllText(html, "a.aqua-ch-item .aqua-ch-item__name");
  var nums = Html.selectAllAttr(html, "a.aqua-ch-item", "data-num");
  var dates = Html.selectAllText(html, "a.aqua-ch-item .aqua-ch-item__time");
  return urls.map(function (u, i) {
    var num = parseFloat(nums[i]);
    return {
      name: names[i] || "Chapter " + nums[i],
      url: rel(u),
      chapterNumber: isNaN(num) ? -1 : num,
      dateUpload: dates.length === urls.length ? parseDate(dates[i]) : 0,
    };
  }).reverse(); // oldest first, like the other sources
};
