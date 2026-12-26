package app.kizuna.beta.reader

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject

/** What the web side worked out before opening the reader (src/lib/reader/nativeReader.ts). */
class ReaderSession(json: String) {
  /** `missing`: whole chapters missing between this one and the next. */
  class Entry(val id: Long, val name: String, val missing: Int)

  /** A row of the chapter list. */
  class Item(val id: Long, val name: String, val url: String, val date: String, val locked: Boolean, read: Boolean, bookmark: Boolean) {
    var read by mutableStateOf(read)
    var bookmark by mutableStateOf(bookmark)
  }

  private val o = JSONObject(json)

  val title: String = o.getString("title")
  val novelId: Long = o.getLong("novelId")
  /** Next / previous order, with skipped and hidden chapters already left out. */
  val chapters: List<Entry> = o.getJSONArray("chapters").let { a ->
    List(a.length()) { i -> a.getJSONObject(i).let { Entry(it.getLong("id"), it.getString("name"), it.optInt("missing")) } }
  }
  val start: Int = o.getInt("start").coerceIn(0, chapters.size - 1)
  /** Every chapter in reading order. */
  val all: List<Item> = o.getJSONArray("all").let { a ->
    List(a.length()) { i ->
      a.getJSONObject(i).let {
        Item(it.getLong("id"), it.getString("name"), it.getString("url"), it.optString("date"), it.optBoolean("locked"), it.optBoolean("read"), it.optBoolean("bookmark"))
      }
    }
  }
  private val byId = all.associateBy { it.id }
  fun item(id: Long): Item? = byId[id]

  /** Unread chapters to keep downloaded past the one being read; 0 = off. */
  private val downloadAhead: Int = o.optInt("downloadAhead")
  fun ahead(id: Long): List<Long> {
    val i = all.indexOfFirst { it.id == id }
    if (i < 0 || downloadAhead <= 0) return emptyList()
    return all.asSequence().drop(i + 1).filter { !it.read && !it.locked }.take(downloadAhead).map { it.id }.toList()
  }

  /** The app's theme, for the bars and sheets. */
  val dark: Boolean = o.optBoolean("dark", true)
  val theme: JSONObject? = o.optJSONObject("theme")

  val incognito: Boolean = o.optBoolean("incognito")
  val secure: Boolean = o.optBoolean("secure")
  /** Minutes in the background before the app lock applies; -1 = app lock off. */
  val lockAfterMinutes: Int = o.optInt("lockAfterMinutes", -1)

  // ---- settings, under the web side's names; they can be changed in the reader ----------------
  private var s by mutableStateOf(o.getJSONObject("settings"))
  private val modeState = mutableStateOf(o.optString("mode", "webtoon"))

  fun text(key: String, default: String): String = s.optString(key, default)
  fun on(key: String): Boolean = s.optBoolean(key)
  fun number(key: String, default: Int): Int = s.optInt(key, default)

  /** Changes a setting here; saving it is the controller's part. */
  fun put(key: String, value: Any) {
    s = JSONObject(s.toString()).put(key, value)
  }

  /** "webtoon", "paged-ltr", "paged-rtl" or "paged-vertical". */
  val mode: String get() = modeState.value
  /** Reads this title in `mode` from now on; returns the per-title setting to save. */
  fun pickMode(mode: String): JSONObject {
    modeState.value = mode
    val all = JSONObject((s.optJSONObject("mangaModeBySeries") ?: JSONObject()).toString()).put(novelId.toString(), mode)
    put("mangaModeBySeries", all)
    return all
  }

  val paged: Boolean get() = mode != "webtoon"
  val rtl: Boolean get() = mode == "paged-rtl"
  val vertical: Boolean get() = mode == "paged-vertical"
  /** Paged: "width", "height", "screen", "stretch", "original" or "smart". A strip has no screen or
   *  stretch fit: they mean width there. */
  val fit: String get() = text("mangaFit", "screen").let { if (paged || it == "height" || it == "original") it else "width" }
  /** Where a page wider than the screen starts: -1 = its left edge, 1 = its right, 0 = the centre. */
  val startSide: Int get() = when (text("mangaZoomStart", "auto")) {
    "left" -> -1
    "right" -> 1
    "center" -> 0
    else -> if (rtl) 1 else -1
  }
  val split: Boolean get() = paged && !vertical && text("mangaWidePages", "normal") == "split"
  val rotate: Boolean get() = paged && text("mangaWidePages", "normal") == "rotate"
  val crop: Boolean get() = paged && on("mangaCropBorders")

  val tapKey: String get() = if (paged) "mangaTapPaged" else "mangaTapWebtoon"
  val tapLayout: String get() = text(tapKey, "off")
  val tapInvert: String get() = text("mangaTapInvert", "none")

  val background: String get() = text("mangaBackground", "black")
  val pageGap: Boolean get() = on("mangaPageGap")
  val maxWidth: Int get() = number("mangaMaxWidth", 900)
  val orientation: String get() = text("mangaOrientation", "free")
  val volumeKeys: Boolean get() = on("volumeKeys")
  val volumeKeysInverted: Boolean get() = on("volumeKeysInverted")
}
