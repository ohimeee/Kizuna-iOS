package app.kizuna.beta.reader

import android.graphics.Bitmap
import android.graphics.Rect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors
import kotlin.math.roundToInt

/** A page of the strip. Its composable reads this state; everything changes on the main thread. */
class ReaderPage(val index: Int) {
  var image by mutableStateOf<PageImage?>(null)
  var error by mutableStateOf<String?>(null)
  /** Crop borders: the page inside its margins, once measured. */
  var inside by mutableStateOf<Rect?>(null)
  var measuring = false
  /** Decoded strips by position (see [ReaderController.forEachTile]). */
  val tiles = mutableStateMapOf<Int, Bitmap>()
  /** What each strip was decoded at: 1 = full size, 2 = half, ... */
  val samples = HashMap<Int, Int>()
  /** Paged: zoomed into, so it's worth more detail than the screen shows at its fit. */
  var sharp = false
  var fetching = false
  var decoding = false
  var refetched = false
}

class LoadedChapter(val id: Long, val name: String, val pages: List<ReaderPage>, var read: Boolean)

/** What one step of the paged modes shows: a page, or one half of a split wide page (0 = read first). */
data class Leaf(val page: Int, val half: Int) {
  /** Stays the same when other pages turn out to be wide. */
  val key get() = page * 2 + half
}

/** A leaf on the screen: the part of the page shown, its size at its fit, and whether it's turned
 *  a quarter clockwise. `kx`, `ky`: screen px per page px, before turning. */
class Placed(val src: Rect, val width: Int, val height: Int, val turned: Boolean) {
  val kx get() = (if (turned) height else width).toFloat() / src.width()
  val ky get() = (if (turned) width else height).toFloat() / src.height()
}

/**
 * The reader's state: the chapter being read, which pages to fetch, which strips of them to keep
 * decoded, and progress. Memory is bounded by distance from the screen, not by page count: webtoon
 * strips within about two screens of what's visible stay decoded, and in paged modes the page on
 * screen and its neighbours.
 */
class ReaderController(
  private val session: ReaderSession,
  private val scope: CoroutineScope,
  private val density: Float,
  private val onError: (String, Throwable) -> Unit,
) {
  var chapter by mutableStateOf<LoadedChapter?>(null)
    private set
  var error by mutableStateOf<String?>(null)
    private set
  var current by mutableIntStateOf(0)
    private set
  var position by mutableIntStateOf(session.start)
    private set
  /** Chapters opened in this reader, for "delete after reading" once it closes. */
  val visited = LinkedHashSet<Long>()

  val next get() = session.chapters.getOrNull(position + 1)
  val previous get() = session.chapters.getOrNull(position - 1)
  val entry get() = session.chapters[position]
  /** The paged modes' steps; a wide page becomes two once it's known to be wide. */
  val leaves by derivedStateOf {
    chapter?.pages.orEmpty().flatMap { p ->
      if (session.split && wide(p)) listOf(Leaf(p.index, 0), Leaf(p.index, 1)) else listOf(Leaf(p.index, 0))
    }
  }
  /** Goes up when a setting changes how pages are laid out; the screen then reports where it is again. */
  var layout by mutableIntStateOf(0)
    private set

  private val decoders = Dispatchers.IO.limitedParallelism(MAX_DECODES)
  private val saver = Executors.newSingleThreadExecutor()
  /** What runs for the open chapter; cancelled when it changes (or with the activity). */
  private var chapterScope = newChapterScope()
  private var atEnd = false
  private var preparedFor = -1L
  private var pendingSave: Job? = null
  private var view = View(0, 0, 0, 0)

  /** What's on screen: the strip's width, the screen's height, the first page and how far it's scrolled off. */
  private data class View(val width: Int, val height: Int, val first: Int, val offset: Int)

  // ---- chapters ---------------------------------------------------------------------------
  fun open(at: Int) {
    if (at !in session.chapters.indices) return
    saveNow()
    release()
    position = at
    chapter = null
    error = null
    atEnd = false
    val entry = session.chapters[at]
    visited += entry.id
    launchInChapter {
      try {
        val info = withContext(Dispatchers.IO) { ReaderNative.loadChapter(entry.id) }
        if (info.pages == 0) throw ReaderException("This chapter has no pages")
        val start = if (info.read) 0 else info.lastPage.coerceIn(0, info.pages - 1)
        current = start
        view = view.copy(first = start, offset = 0)
        chapter = LoadedChapter(entry.id, info.name, List(info.pages) { ReaderPage(it) }, info.read)
        pump()
        val ahead = session.ahead(entry.id)
        if (ahead.isNotEmpty()) change(JSONObject().put("download", JSONArray(ahead)))
      } catch (e: CancellationException) {
        throw e
      } catch (e: Exception) {
        onError("opening chapter ${entry.id}", e)
        error = e.message ?: e.toString()
      }
    }
  }

  // ---- changes made in the reader ----------------------------------------------------------
  private fun change(what: JSONObject) {
    if (!saver.isShutdown) saver.execute { ReaderNative.change(what.toString()) }
  }

  fun set(key: String, value: Any) {
    session.put(key, value)
    change(JSONObject().put("setting", key).put("value", value))
    if (key in LAYOUT_SETTINGS) relayout()
  }

  fun setMode(mode: String) {
    change(JSONObject().put("setting", "mangaModeBySeries").put("value", session.pickMode(mode)))
    relayout()
  }

  fun bookmark(item: ReaderSession.Item) {
    item.bookmark = !item.bookmark
    change(JSONObject().put("bookmark", item.id).put("on", item.bookmark))
  }

  /** Saves, shares or sets a page as the cover; `done` gets what to tell the user. */
  fun doWithPage(ch: LoadedChapter, page: ReaderPage, action: String, title: String, done: (String) -> Unit) {
    scope.launch {
      val said = try {
        withContext(Dispatchers.IO) { ReaderNative.doWithPage(ch.id, page.index, action, "$title - ${ch.name} - p${page.index + 1}") }
      } catch (e: ReaderException) {
        onError("$action page ${page.index + 1} of chapter ${ch.id}", e)
        e.message ?: "That didn't work"
      }
      done(said)
    }
  }

  /** Strips are cut for one layout: starts over with the new one, at the same page. */
  private fun relayout() {
    chapter?.pages?.forEach { p ->
      dropTiles(p) { true }
      p.sharp = false
    }
    view = View(0, 0, current, 0)
    layout++
  }

  fun retryChapter() = open(position)

  fun retryPage(page: ReaderPage) {
    page.error = null
    page.image = null
    page.inside = null
    page.refetched = true // the cached copy may be the problem
    pump()
  }

  /** On to the next chapter, with this one read. */
  fun finishAndNext() {
    val ch = chapter
    if (ch != null && !ch.read) {
      ch.read = true
      pendingSave?.cancel()
      pendingSave = null
      save(ch.id, ch.pages.lastIndex, 100, true)
    }
    if (next != null) open(position + 1)
  }

  private fun newChapterScope() = CoroutineScope(scope.coroutineContext + SupervisorJob(scope.coroutineContext[Job]))

  private fun launchInChapter(block: suspend CoroutineScope.() -> Unit) = chapterScope.launch(block = block)

  private fun release() {
    chapterScope.cancel()
    chapterScope = newChapterScope()
    chapter?.pages?.forEach { p ->
      dropTiles(p) { true }
      if (!p.decoding) p.image?.close() // else its decode closes it when it ends
    }
  }

  /** The reader is closing: saves, then runs `done` after the last save. */
  fun close(done: () -> Unit) {
    saveNow()
    chapterScope.cancel()
    saver.execute(done)
    saver.shutdown()
  }

  // ---- layout -----------------------------------------------------------------------------
  /** A page's height on screen: its real one, or a screenful until it's known. */
  fun heightOf(page: ReaderPage, width: Int, screen: Int): Int {
    val img = page.image ?: return screen
    return (img.height.toLong() * stripWidth(img, width, screen) / img.width).toInt().coerceAtLeast(1)
  }

  /** Webtoon: how wide a page is drawn; `width` is the strip's. */
  fun stripWidth(img: PageImage, width: Int, screen: Int): Int = when (session.fit) {
    "height" -> (screen.toLong() * img.width / img.height).toInt()
    "original" -> (img.width * density).roundToInt() // a web page's px are dp
    else -> width
  }.coerceAtLeast(1)

  /** Source rows in one strip of a page. */
  private fun strip(img: PageImage, width: Int, screen: Int): Int {
    val onScreen = if (img.cheapRegions) screen / 2 else screen
    return (onScreen.toLong() * img.width / stripWidth(img, width, screen)).toInt().coerceAtLeast(64) / 16 * 16
  }

  private fun rowsOf(img: PageImage) = if (session.paged) PAGED_ROWS else strip(img, view.width, view.height)

  private fun wide(p: ReaderPage) = p.image?.let { it.width > it.height } == true

  /** Paged: how a leaf sits on the screen before any zoom; null until its page is known. */
  fun place(page: ReaderPage, half: Int, width: Int, height: Int): Placed? {
    val img = page.image ?: return null
    val src = Rect(if (session.crop) page.inside ?: return null else Rect(0, 0, img.width, img.height))
    if (session.split && wide(page)) {
      val middle = src.centerX()
      if ((half == 0) != session.rtl) src.right = middle else src.left = middle
    }
    if (session.rotate && wide(page)) {
      val k = minOf(width.toDouble() / src.height(), height.toDouble() / src.width())
      return Placed(src, maxOf(1, (src.height() * k).roundToInt()), maxOf(1, (src.width() * k).roundToInt()), true)
    }
    val (w, h) = fitOf(src, width, height)
    return Placed(src, w, h, false)
  }

  private fun fitOf(src: Rect, width: Int, height: Int): Pair<Int, Int> {
    val iw = src.width().toDouble()
    val ih = src.height().toDouble()
    val scale = when (if (session.fit == "smart") (if (iw > ih) "height" else "screen") else session.fit) {
      "width" -> width / iw
      "height" -> height / ih
      "original" -> density.toDouble() // a web page's px are dp
      "stretch" -> return width to height
      else -> minOf(width / iw, height / ih)
    }
    return maxOf(1, (iw * scale).roundToInt()) to maxOf(1, (ih * scale).roundToInt())
  }

  /** Paged: every strip is decoded, so the page can be shown whole. */
  fun ready(page: ReaderPage): Boolean {
    val img = page.image ?: return false
    return page.tiles.size > (img.height - 1) / PAGED_ROWS
  }

  /** Calls `draw(bitmap, top, bottom)` for each decoded strip of a page shown `height` px tall. Edges
   *  are rounded the same way on both sides, so strips meet without a seam. */
  fun forEachTile(page: ReaderPage, height: Int, draw: (Bitmap, Int, Int) -> Unit) {
    val img = page.image ?: return
    // Read before anything returns: drawing again when strips arrive hangs on it.
    val tiles = page.tiles.toMap()
    if (tiles.isEmpty() || view.width <= 0) return
    val rows = rowsOf(img)
    val scale = height.toDouble() / img.height
    tiles.forEach { (i, bitmap) ->
      val end = minOf((i + 1) * rows, img.height)
      val bottom = if (end == img.height) height else (end * scale).roundToInt()
      draw(bitmap, (i * rows * scale).roundToInt(), bottom)
    }
  }

  /** Paged: this page is on screen. */
  fun onPage(width: Int, height: Int, key: Int) {
    val ch = chapter ?: return
    val page = key / 2
    if (page > ch.pages.lastIndex) return
    if (width <= 0 || height <= 0) return
    if (width != view.width || height != view.height) ch.pages.forEach { p -> dropTiles(p) { true } }
    view = View(width, height, page, 0)
    val end = key == leaves.last().key
    if (page != current || end != atEnd) {
      current = page
      atEnd = end
      scheduleSave()
    }
    pump()
    prepareNext(ch)
  }

  /** Paged: the page on screen is zoomed in. */
  fun sharpen(page: ReaderPage) {
    if (page.sharp) return
    page.sharp = true
    pump()
  }

  /** The strip moved or was laid out. `bottom`: it can't scroll further down. */
  fun onViewport(width: Int, height: Int, first: Int, offset: Int, bottom: Boolean) {
    val ch = chapter ?: return
    if (width <= 0 || height <= 0) return
    if (width != view.width || height != view.height) ch.pages.forEach { p -> dropTiles(p) { true } }
    view = View(width, height, first, offset)
    // The current page is the one crossing the upper third of the screen.
    var top = -offset
    var i = first
    while (i < ch.pages.lastIndex) {
      val h = heightOf(ch.pages[i], width, height)
      if (top + h > height / 3) break
      top += h
      i++
    }
    val page = i.coerceAtMost(ch.pages.lastIndex)
    // The bottom only counts once the pages from here on have their real height: placeholders are
    // shorter than most pages, so a fling could reach it without reading them.
    val end = bottom && (page..ch.pages.lastIndex).all { ch.pages[it].image != null || ch.pages[it].error != null }
    if (page != current || end != atEnd) {
      current = page
      atEnd = end
      scheduleSave()
    }
    pump()
    prepareNext(ch)
  }

  // ---- fetching and decoding ---------------------------------------------------------------
  private class Want(val page: ReaderPage, val tile: Int, val distance: Int, val sample: Int)

  /** How far a page can be shrunk while decoding and still fill `width` px. */
  private fun sampleFor(img: PageImage, width: Int): Int {
    var sample = 1
    while (img.width / (sample * 2) >= width) sample *= 2
    return sample
  }

  /** Starts the fetches and decodes that matter most for where the screen is now. */
  private fun pump() {
    val ch = chapter ?: return
    val last = ch.pages.lastIndex
    var fetching = ch.pages.count { it.fetching }
    // Reading order: the page on screen, the next ones, then the one before.
    val order = (current..minOf(last, current + FETCH_AHEAD)) + listOf(current - 1).filter { it >= 0 }
    for (i in order) {
      if (fetching >= MAX_FETCHES) break
      val p = ch.pages[i]
      if (p.fetching || p.image != null || p.error != null) continue
      fetching++
      fetch(ch, p)
    }
    if (view.width > 0) start(ch, if (session.paged) wantedPages(ch) else wantedStrips(ch))
  }

  private fun fetch(ch: LoadedChapter, p: ReaderPage) {
    p.fetching = true
    val refetch = p.refetched
    launchInChapter {
      try {
        p.image = withContext(Dispatchers.IO) {
          try {
            PageImage(ReaderNative.pagePath(ch.id, p.index, refetch))
          } catch (e: CancellationException) {
            throw e
          } catch (_: Exception) {
            delay(800) // one more try: a timeout, a reset, or a damaged cached file
            PageImage(ReaderNative.pagePath(ch.id, p.index, true))
          }
        }
      } catch (e: CancellationException) {
        throw e
      } catch (e: Exception) {
        onError("page ${p.index + 1} of chapter ${ch.id}", e)
        p.error = e.message ?: e.toString()
      } finally {
        p.fetching = false
      }
      pump()
    }
  }

  /** Paged: the page on screen, the next and the one before; every other page lets go of its strips. */
  private fun wantedPages(ch: LoadedChapter): List<Want> {
    val wanted = ArrayList<Want>()
    for (p in ch.pages) {
      val away = p.index - current
      if (away !in -1..1) {
        dropTiles(p) { true }
        p.sharp = false
        if (!p.decoding) p.image?.close()
        continue
      }
      val img = p.image ?: continue
      if (p.error != null) continue
      if (session.crop && p.inside == null) {
        measure(p, img)
        continue
      }
      val shown = (img.width * (place(p, 0, view.width, view.height) ?: continue).kx).roundToInt()
      val sample = sampleFor(img, if (p.sharp) shown * 3 else shown)
      val priority = if (away == 0) 0 else if (away > 0) 1 else 2
      for (i in 0..(img.height - 1) / PAGED_ROWS) {
        if ((p.samples[i] ?: Int.MAX_VALUE) > sample) wanted += Want(p, i, priority, sample)
      }
    }
    return wanted
  }

  private fun measure(p: ReaderPage, img: PageImage) {
    if (p.measuring) return
    p.measuring = true
    launchInChapter {
      val inside = withContext(decoders) { img.insideBorders() }
      p.measuring = false
      if (p.image === img) p.inside = inside
      pump()
    }
  }

  private fun wantedStrips(ch: LoadedChapter): List<Want> {
    val (w, h, first, offset) = view
    val wanted = ArrayList<Want>()

    // A page whose top is `top` px below the screen's top: drops far strips, lists missing ones.
    fun visit(p: ReaderPage, top: Int) {
      val img = p.image ?: return
      val rows = strip(img, w, h)
      val shown = stripWidth(img, w, h)
      val scale = shown.toDouble() / img.width
      fun distance(i: Int): Int { // 0 = on screen, negative = above it
        val a = top + (i * rows * scale).toInt()
        val b = top + (minOf((i + 1) * rows, img.height) * scale).toInt()
        return if (b < 0) b else if (a > h) a - h else 0
      }
      dropTiles(p) { i -> distance(i).let { it < -h || it > h * 2 } }
      if (p.error != null) return
      for (i in 0..(img.height - 1) / rows) {
        val d = distance(i)
        if (d > h * 3 / 2) break
        if (d < -h / 2 || p.tiles.containsKey(i)) continue
        wanted += Want(p, i, if (d < 0) -d * 3 else d, sampleFor(img, shown)) // what's ahead comes before what's behind
      }
    }

    var top = -offset
    var lastSeen = first - 1
    for (i in first..ch.pages.lastIndex) {
      if (top > h * 3) break
      visit(ch.pages[i], top)
      top += heightOf(ch.pages[i], w, h)
      lastSeen = i
    }
    var above = -offset
    var firstSeen = first
    for (i in minOf(first, ch.pages.size) - 1 downTo 0) {
      if (above < -h * 2) break
      above -= heightOf(ch.pages[i], w, h)
      visit(ch.pages[i], above)
      firstSeen = i
    }
    for (p in ch.pages) {
      if (p.index in firstSeen..lastSeen) continue
      dropTiles(p) { true }
      if (!p.decoding) p.image?.close()
    }
    return wanted
  }

  private fun start(ch: LoadedChapter, wanted: List<Want>) {
    var busy = ch.pages.count { it.decoding }
    for (want in wanted.sortedBy { it.distance }) {
      if (busy >= MAX_DECODES) break
      if (want.page.decoding) continue // one at a time per page
      busy++
      decodeTile(ch, want.page, want.tile, want.sample)
    }
  }

  private fun decodeTile(ch: LoadedChapter, p: ReaderPage, tile: Int, sample: Int) {
    val img = p.image ?: return
    val at = view
    val cut = layout
    val rows = rowsOf(img)
    p.decoding = true
    // Not tied to the chapter's job: a decode can't be interrupted, and its bitmap and decoder must
    // be let go when it ends.
    scope.launch {
      val result = withContext(decoders) {
        try {
          Result.success(img.decode(tile * rows, minOf((tile + 1) * rows, img.height), sample))
        } catch (e: Exception) {
          Result.failure(e)
        } catch (e: OutOfMemoryError) {
          Result.failure(e)
        }
      }
      p.decoding = false
      if (chapter !== ch) {
        result.getOrNull()?.recycle()
        img.close()
        return@launch
      }
      result.onSuccess { b ->
        if (layout == cut && view.width == at.width && view.height == at.height && p.image === img) {
          p.samples[tile] = sample
          p.tiles.put(tile, b)?.recycle()
        } else b.recycle()
      }
      result.onFailure { e ->
        onError("decoding page ${p.index + 1} of chapter ${ch.id}", e)
        img.close()
        if (p.refetched) p.error = e.message ?: e.toString()
        else {
          p.refetched = true // a damaged cached file: get it again, once
          dropTiles(p) { true }
          p.image = null
          p.inside = null
        }
      }
      pump()
    }
  }

  private inline fun dropTiles(p: ReaderPage, which: (Int) -> Boolean) {
    if (p.tiles.isEmpty()) return
    for (i in p.tiles.keys.toList()) if (which(i)) {
      p.samples.remove(i)
      p.tiles.remove(i)?.recycle()
    }
  }

  /** Near the end, the next chapter's page list and first pages are fetched, so it opens at once. */
  private fun prepareNext(ch: LoadedChapter) {
    val n = next ?: return
    if (preparedFor == n.id || current < ch.pages.size - 3) return
    preparedFor = n.id
    launchInChapter {
      try {
        withContext(Dispatchers.IO) {
          val info = ReaderNative.loadChapter(n.id)
          for (i in 0 until minOf(NEXT_PRELOAD_PAGES, info.pages)) {
            if (!isActive) break
            ReaderNative.pagePath(n.id, i)
          }
        }
      } catch (_: ReaderException) {
        preparedFor = -1 // try again later in the chapter
      }
    }
  }

  // ---- progress ---------------------------------------------------------------------------
  private fun scheduleSave() {
    pendingSave?.cancel()
    pendingSave = scope.launch {
      delay(500)
      saveNow()
    }
  }

  /** Saves now if something changed since the last save. */
  fun saveNow() {
    val p = pendingSave ?: return
    pendingSave = null
    p.cancel()
    val ch = chapter ?: return
    if (atEnd) ch.read = true
    val total = ch.pages.size
    // Same formula as the web reader (paragraphs.ts progressPercent).
    val percent = if (total <= 1 || atEnd) 100 else (current * 100 / (total - 1)).coerceIn(0, 100)
    save(ch.id, current, percent, ch.read)
  }

  private fun save(id: Long, page: Int, percent: Int, read: Boolean) {
    if (session.incognito || saver.isShutdown) return
    if (read) session.item(id)?.read = true
    saver.execute { ReaderNative.progress(id, page, percent, read) }
  }

  private companion object {
    const val MAX_FETCHES = 3
    const val MAX_DECODES = 2
    const val FETCH_AHEAD = 8
    const val NEXT_PRELOAD_PAGES = 3
    /** Source rows per strip in paged modes: most pages are one strip. */
    const val PAGED_ROWS = 4096
    val LAYOUT_SETTINGS = setOf("mangaFit", "mangaWidePages", "mangaCropBorders", "mangaMaxWidth")
  }
}
