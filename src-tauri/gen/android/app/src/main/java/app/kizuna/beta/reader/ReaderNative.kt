package app.kizuna.beta.reader

import org.json.JSONObject

/** The Rust core behind the native reader (src-tauri/src/native_reader.rs). All of these block (a
 *  page may be downloaded): never call them on the main thread. */
object ReaderNative {
  @JvmStatic private external fun chapter(id: Long): String
  @JvmStatic private external fun page(id: Long, index: Int, refetch: Boolean): String
  @JvmStatic private external fun webUrl(id: Long): String
  @JvmStatic external fun progress(id: Long, page: Int, percent: Int, read: Boolean)
  @JvmStatic private external fun pageAction(id: Long, index: Int, action: String, stem: String): String
  /** Saves a change made in the reader (native_reader.rs `change`). */
  @JvmStatic external fun change(what: String)
  /** Ends the web side's wait: call once, after the last progress save. */
  @JvmStatic external fun closed(result: String)

  class ChapterInfo(val name: String, val read: Boolean, val lastPage: Int, val pages: Int)

  fun loadChapter(id: Long): ChapterInfo = answer(chapter(id)).let {
    ChapterInfo(it.getString("name"), it.getBoolean("read"), it.getInt("lastPage"), it.getInt("pages"))
  }

  /** The file holding a page. `refetch` throws away a cached copy that wouldn't decode. */
  fun pagePath(id: Long, index: Int, refetch: Boolean = false): String = answer(page(id, index, refetch)).getString("path")

  /** The chapter's page on its site, from its extension; "" when it has none to give. */
  fun webPage(id: Long): String = answer(webUrl(id)).getString("url")

  /** "save", "share" or "cover"; returns what to tell the user ("" = nothing). */
  fun doWithPage(id: Long, index: Int, action: String, stem: String): String = answer(pageAction(id, index, action, stem)).getString("message")

  private fun answer(json: String): JSONObject {
    val o = JSONObject(json)
    if (o.has("error")) throw ReaderException(o.getString("error"))
    return o
  }
}

class ReaderException(message: String) : Exception(message)
