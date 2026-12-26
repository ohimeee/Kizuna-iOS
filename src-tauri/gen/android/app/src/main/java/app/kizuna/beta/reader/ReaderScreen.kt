package app.kizuna.beta.reader

import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.Rect
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.animate
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlin.math.ceil
import kotlin.math.roundToInt

/** What the volume keys and tap zones do: 1 = later in the chapter, -1 = earlier. */
typealias Step = (Int) -> Unit

private enum class Sheet { Chapters, Settings }

/** The page images' colours: grayscale and invert. */
private fun pagePaint(grayscale: Boolean, invert: Boolean) = Paint(Paint.FILTER_BITMAP_FLAG).apply {
  if (!grayscale && !invert) return@apply
  val m = ColorMatrix()
  if (grayscale) m.setSaturation(0f)
  if (invert) m.postConcat(ColorMatrix(floatArrayOf(-1f, 0f, 0f, 0f, 255f, 0f, -1f, 0f, 0f, 255f, 0f, 0f, -1f, 0f, 255f, 0f, 0f, 0f, 1f, 0f)))
  colorFilter = ColorMatrixColorFilter(m)
}

private val BLENDS = mapOf(
  "multiply" to BlendMode.Multiply, "screen" to BlendMode.Screen, "overlay" to BlendMode.Overlay, "lighten" to BlendMode.Lighten, "darken" to BlendMode.Darken,
)

/** `onLeave(reason, chapter)`: closes the reader ("back" or "reopen"), see ReaderActivity. */
@Composable
fun ReaderScreen(
  c: ReaderController,
  session: ReaderSession,
  controls: Boolean,
  onControls: (Boolean) -> Unit,
  onStep: (Step?) -> Unit,
  onLeave: (String, Long) -> Unit,
) {
  val back = when (session.background) {
    "white" -> Color.White
    "gray" -> Color(0xFF6B6B6B)
    else -> Color.Black
  }
  val ink = if (session.background == "white") Color.Black else Color.White
  val showBars = controls || c.error != null // an error always keeps the way back
  val scope = rememberCoroutineScope()
  val context = LocalContext.current
  val view = LocalView.current
  val ch = c.chapter
  var sheet by remember { mutableStateOf<Sheet?>(null) }
  var held by remember(ch) { mutableStateOf<ReaderPage?>(null) }
  var flash by remember { mutableStateOf<Color?>(null) }
  val grayscale = session.on("mangaGrayscale")
  val invert = session.on("mangaInvert")
  val paint = remember(grayscale, invert) { pagePaint(grayscale, invert) }
  val hold: (ReaderPage) -> Unit = {
    view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
    held = it
  }
  Box(Modifier.fillMaxSize()) {
    var seek: (Int) -> Unit = {}
    // Over the pages and under the bars: the colour filter, the dimming, then the flash.
    val tinted = Modifier.fillMaxSize().drawWithContent {
      drawContent()
      if (session.on("mangaColorFilter")) {
        drawRect(
          colour(session.text("mangaFilterColor", "#ff9800")), alpha = session.number("mangaFilterAlpha", 30) / 100f,
          blendMode = BLENDS[session.text("mangaFilterBlend", "normal")] ?: BlendMode.SrcOver,
        )
      }
      val dim = session.number("mangaDim", 0)
      if (dim > 0) drawRect(Color.Black, alpha = dim / 100f)
      flash?.let { drawRect(it) }
    }
    val stripScale = remember { floatArrayOf(1f) }
    Box(tinted.background(back)) {
      val err = c.error
      when {
        err != null -> Message(err, ink, "Retry", c::retryChapter)
        ch == null -> Loading(session, Modifier.align(Alignment.Center))
        else -> {
          val step: Step
          // `zoomed`: a tap on a zoomed page only opens the menu, as in the web reader.
          fun tap(x: Float, y: Float, zoomed: Boolean, go: Step) {
            val d = if (showBars || zoomed) 0 else TapZones.step(session.tapLayout, session.tapInvert, x, y, session.rtl)
            if (d == 0) onControls(!showBars) else go(d)
          }
          // A fresh position per chapter and mode, starting on the current page (the saved one when
          // the chapter has just opened).
          val start = remember(ch, session.mode) { Snapshot.withoutReadObservation { c.current } }
          if (session.paged) {
            fun leafOf(page: Int) = c.leaves.indexOfFirst { it.page == page }.coerceAtLeast(0)
            val pager = remember(ch, session.mode) { PagerState(Snapshot.withoutReadObservation { leafOf(start) }) { c.leaves.size } }
            seek = { i -> scope.launch { pager.scrollToPage(leafOf(i)) } }
            step = { d ->
              val to = pager.targetPage + d
              when {
                to < 0 -> c.open(c.position - 1)
                to >= c.leaves.size -> c.finishAndNext()
                else -> scope.launch { pager.animateScrollToPage(to) }
              }
            }
            // E-ink: after each page turn, not when a chapter opens.
            LaunchedEffect(pager) {
              var last: Int? = null
              snapshotFlow { pager.layoutInfo.visiblePagesInfo.firstOrNull { it.index == pager.settledPage }?.key as? Int }
                .filterNotNull().distinctUntilChanged().collectLatest { key ->
                  val turned = last != null
                  last = key
                  val colours = when (session.text("mangaFlash", "off")) {
                    "black" -> listOf(Color.Black)
                    "white" -> listOf(Color.White)
                    "whiteblack" -> listOf(Color.White, Color.Black)
                    else -> emptyList()
                  }
                  if (turned) for (colour in colours) {
                    flash = colour
                    delay(100)
                  }
                  flash = null
                }
            }
            Pages(c, ch, pager, session, ink, paint, hold) { x, y, zoomed -> tap(x, y, zoomed, step) }
          } else {
            val list = remember(ch, session.mode) { LazyListState(start, 0) }
            // Zoomed out stays so in the next chapter; zoomed in starts over.
            val zoom = remember(list) { StripZoom(list, minOf(1f, stripScale[0])) }
            DisposableEffect(zoom) { onDispose { stripScale[0] = zoom.s } }
            seek = { i -> scope.launch { list.scrollToItem(i) } }
            step = { d -> scope.launch { list.animateScrollBy(d * list.layoutInfo.viewportSize.height * 0.75f / zoom.s) } }
            Strip(c, ch, list, zoom, session, ink, paint, hold) { x, y -> tap(x, y, false, step) }
          }
          DisposableEffect(ch, session.mode) {
            onStep(step)
            onDispose {
              onStep(null)
              flash = null
            }
          }
        }
      }
    }
    if (ch != null && c.error == null) {
      if (showBars) BottomBar(c, session, ch, seek, { sheet = Sheet.Chapters }, Modifier.align(Alignment.BottomCenter))
      else Text(
        "${c.current + 1} / ${ch.pages.size}", color = Color.White, fontSize = 12.sp,
        modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 8.dp)
          .background(Color(0x99000000), RoundedCornerShape(8.dp)).padding(horizontal = 8.dp, vertical = 2.dp),
      )
    }
    if (showBars) {
      TopBar(
        session.title, c.entry.name, Modifier.align(Alignment.TopCenter),
        { onLeave("back", c.entry.id) }, { scope.launch { openWebPage(context, c.entry.id, session) } }, { sheet = Sheet.Settings },
      )
    }
    when (sheet) {
      Sheet.Chapters -> ChapterList(session, c.entry.id, { id ->
        sheet = null
        // A chapter that next and previous skip isn't in this reader's order: ask for a new one.
        val at = session.chapters.indexOfFirst { it.id == id }
        if (at >= 0) c.open(at) else onLeave("reopen", id)
      }) { sheet = null }
      Sheet.Settings -> SettingsSheet(c, session, { onLeave("reopen", c.entry.id) }) { sheet = null }
      null -> {}
    }
    val page = held
    if (page != null && ch != null) PageMenu(c, session, ch, page) { held = null }
  }
}

/**
 * Zoom of the webtoon strip: the list is drawn `s` times larger, moved by (x, y). Scrolling still
 * scrolls the list; only at its ends does the enlarged list itself move, so every edge is reachable.
 * Below 1 the strip is smaller than the screen: centred, with a taller list laid out to fill it.
 */
class StripZoom(private val list: LazyListState, start: Float) {
  var s by mutableFloatStateOf(start)
    private set
  var x by mutableFloatStateOf(0f)
    private set
  var y by mutableFloatStateOf(0f)
    private set
  var width = 0f
  var height = 0f
  /** The widest page: at some fits wider than the screen. It's centred, so it sticks out on both sides. */
  var content = 0f
  val wide get() = content > width + 1

  private fun fitX(x: Float, s: Float): Float {
    val extra = (maxOf(content, width) - width) / 2
    val min = width - s * (width + extra)
    val max = s * extra
    return if (min > max) (min + max) / 2 else x.coerceIn(min, max)
  }

  fun panX(d: Float) {
    x = fitX(x + d, s)
  }

  /** Moves the enlarged list by up to `d` px; returns what it used. */
  fun panY(d: Float): Float {
    val before = y
    y = (y + d).coerceIn(minOf(0f, height * (1 - s)), 0f)
    return y - before
  }

  /** Moves the content by `d` px on screen: the list first, then the enlarged list. */
  fun scrollY(d: Float) {
    val used = list.dispatchRawDelta(-d / s)
    panY(d + used * s)
  }

  fun atEdge(end: Boolean) = s <= 1.01f || (if (end) y <= height * (1 - s) + 1 else y >= -1)

  /** Zooms to `to`, keeping the spot under the screen point `at` still. */
  fun zoom(to: Float, at: Offset) {
    val ns = to.coerceIn(LEAST_STRIP, 4f)
    val k = ns / s
    val nx = at.x - k * (at.x - x)
    val ny = at.y - k * (at.y - y)
    s = ns
    x = fitX(nx, ns)
    y = ny.coerceIn(minOf(0f, height * (1 - ns)), 0f)
    if (ny != y) list.dispatchRawDelta((y - ny) / ns) // the rest of the way by scrolling
  }
}

/** How far out the strip zooms (Mihon's too). */
private const val LEAST_STRIP = 0.5f

private data class Place(val first: Int, val offset: Int, val bottom: Boolean, val laidOut: Int)

@Composable
private fun Strip(c: ReaderController, ch: LoadedChapter, list: LazyListState, zoom: StripZoom, session: ReaderSession, ink: Color, paint: Paint, onHold: (ReaderPage) -> Unit, onTap: (Float, Float) -> Unit) {
  BoxWithConstraints(Modifier.fillMaxSize()) {
    val density = LocalDensity.current
    val screen = constraints.maxHeight
    val screenWidth = constraints.maxWidth
    val width = if (session.fit == "width") minOf(screenWidth, with(density) { session.maxWidth.dp.roundToPx() }) else screenWidth
    val content by remember(ch, width, screen) {
      derivedStateOf { maxOf(screenWidth, ch.pages.maxOf { p -> p.image?.let { c.stripWidth(it, width, screen) } ?: 0 }) }
    }
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val tap by rememberUpdatedState(onTap)
    val hold by rememberUpdatedState(onHold)
    zoom.width = screenWidth.toFloat()
    zoom.height = screen.toFloat()
    LaunchedEffect(zoom, content, screenWidth) {
      zoom.content = content.toFloat()
      zoom.panX(0f) // a narrower strip: back inside
    }

    LaunchedEffect(list, width, screen, c.layout) {
      snapshotFlow {
        val info = list.layoutInfo
        Place(
          list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset,
          info.totalItemsCount > 0 && !list.canScrollForward && zoom.atEdge(true),
          info.visibleItemsInfo.sumOf { it.size }, // a page got its size: look again
        )
      }.collect { c.onViewport(width, screen, it.first, it.offset, it.bottom) }
    }

    val pull = remember(list) {
      ChapterPull(
        c, list, horizontal = false, reversed = false, density.density, view, scope,
        absorb = { d -> if (zoom.s > 1.01f) zoom.panY(d * zoom.s) / zoom.s else 0f },
        atEdge = zoom::atEdge,
      )
    }

    // The finger moved: nothing but the list takes sideways drags, so one would end as a tap.
    val dragged = remember(zoom) { booleanArrayOf(false) }
    Box(
      Modifier.fillMaxSize()
        .pointerInput(zoom) {
          // Two fingers zoom; one finger on a zoomed strip also moves it sideways, while the list
          // scrolls up and down as usual.
          awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            var pinching = false
            var moved = Offset.Zero
            dragged[0] = false
            while (true) {
              val e = awaitPointerEvent(PointerEventPass.Initial)
              val down = e.changes.count { it.pressed }
              if (down == 0) break
              if (down > 1) {
                pinching = true
                val at = e.calculateCentroid(useCurrent = false)
                if (at != Offset.Unspecified) zoom.zoom(zoom.s * e.calculateZoom(), at)
              }
              val d = e.calculatePan()
              moved += d
              if (pinching || moved.getDistance() > viewConfiguration.touchSlop) dragged[0] = true
              if (zoom.s != 1f || zoom.wide) zoom.panX(d.x)
              if (pinching) {
                zoom.scrollY(d.y)
                e.changes.forEach { it.consume() }
              }
            }
            // Nearly the normal size: exactly it.
            if (pinching && zoom.s in 0.95f..1.05f) zoom.zoom(1f, Offset(zoom.width / 2, zoom.height / 2))
          }
        }
        .pointerInput(zoom) {
          detectTapGestures(
            onDoubleTap = { at ->
              val to = if (zoom.s > 1.01f || zoom.s < 0.99f) 1f else 2f
              scope.launch { animate(zoom.s, to) { s, _ -> zoom.zoom(s, at) } }
            },
            onLongPress = { at ->
              val y = (at.y - zoom.y) / zoom.s
              val item = list.layoutInfo.visibleItemsInfo.firstOrNull { y >= it.offset && y < it.offset + it.size }
              val page = item?.let { ch.pages.getOrNull(it.index) }
              if (page?.image != null) hold(page)
            },
            onTap = { at -> if (!dragged[0]) tap(at.x / size.width, at.y / size.height) },
          )
        },
    ) {
      LazyColumn(
        state = list,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(if (session.pageGap) 12.dp else 0.dp),
        overscrollEffect = null,
        modifier = Modifier.fillMaxSize()
          .graphicsLayer {
            transformOrigin = TransformOrigin(0f, 0f)
            scaleX = zoom.s
            scaleY = zoom.s
            translationX = zoom.x
            translationY = zoom.y
          }
          .layout { measurable, c ->
            // At least the screen's size after zooming, so a zoomed out strip has no dead edges.
            val out = minOf(1f, zoom.s)
            val w = maxOf(content, ceil(c.maxWidth / out).toInt())
            val p = measurable.measure(Constraints.fixed(w, ceil(c.maxHeight / out).toInt()))
            layout(c.maxWidth, c.maxHeight) { p.place((c.maxWidth - w) / 2, 0) }
          }
          .then(pull.modifier),
      ) {
        items(ch.pages.size, key = { it }, contentType = { 0 }) { i -> PageStrip(c, session, ch.pages[i], width, screen, ink, paint) }
        item(key = "end", contentType = 1) { EndCard(c, ch, ink) }
      }
    }
    pull.Hint(this)
  }
}

@Composable
private fun PageStrip(c: ReaderController, session: ReaderSession, page: ReaderPage, strip: Int, screen: Int, ink: Color, paint: Paint) {
  val width = page.image?.let { c.stripWidth(it, strip, screen) } ?: strip
  val height = c.heightOf(page, strip, screen)
  Box(with(LocalDensity.current) { Modifier.width(width.toDp()).height(height.toDp()) }, contentAlignment = Alignment.Center) {
    val err = page.error
    when {
      err != null -> Message("Page ${page.index + 1}: $err", ink, "Retry") { c.retryPage(page) }
      page.image == null -> Loading(session)
      else -> {
        val dst = remember { Rect() }
        Canvas(Modifier.fillMaxSize()) {
          drawIntoCanvas { canvas ->
            c.forEachTile(page, height) { bitmap, top, bottom ->
              dst.set(0, top, width, bottom)
              canvas.nativeCanvas.drawBitmap(bitmap, null, dst, paint)
            }
          }
        }
      }
    }
  }
}

@Composable
private fun EndCard(c: ReaderController, ch: LoadedChapter, ink: Color) {
  Column(
    Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 24.dp, bottom = 64.dp).navigationBarsPadding(), // clear of the page counter
    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp),
  ) {
    Text("Finished: ${ch.name}", color = ink, textAlign = TextAlign.Center)
    val next = c.next
    if (next == null) Text("No more chapters", color = ink.copy(alpha = 0.6f))
    else {
      val missing = c.entry.missing
      if (missing > 0) Text("$missing ${if (missing == 1) "chapter" else "chapters"} missing before the next one", color = ink.copy(alpha = 0.7f), fontSize = 13.sp)
      Button(onClick = c::finishAndNext) { Text("Next: ${next.name}", maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
  }
}

@Composable
private fun TopBar(title: String, chapter: String, modifier: Modifier, onBack: () -> Unit, onWebView: () -> Unit, onSettings: () -> Unit) {
  Row(
    modifier.fillMaxWidth().background(Bar).pointerInput(Unit) { detectTapGestures { } }.statusBarsPadding().padding(4.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    IconAction(ReaderIcons.Back, "Back", onClick = onBack)
    Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
      Text(title, color = Ink, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 15.sp)
      Text(chapter, color = Faint, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp)
    }
    IconAction(ReaderIcons.Browser, "Open in WebView", onClick = onWebView)
    IconAction(ReaderIcons.Settings, "Reader settings", onClick = onSettings)
  }
}

@Composable
private fun BottomBar(c: ReaderController, session: ReaderSession, ch: LoadedChapter, onSeek: (Int) -> Unit, onChapters: () -> Unit, modifier: Modifier) {
  Column(
    // Taps on the bar mustn't reach the strip behind it.
    modifier.fillMaxWidth().background(Bar).pointerInput(Unit) { detectTapGestures { } }
      .navigationBarsPadding().padding(horizontal = 12.dp, vertical = 4.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
  ) {
    Text("${c.current + 1} / ${ch.pages.size}", color = Ink, fontSize = 13.sp)
    if (ch.pages.size > 1) {
      // Right to left: the slider runs the way the pages do.
      CompositionLocalProvider(LocalLayoutDirection provides if (session.rtl) LayoutDirection.Rtl else LayoutDirection.Ltr) {
        Slider(
          value = c.current.toFloat(),
          onValueChange = { v -> onSeek(v.roundToInt()) },
          valueRange = 0f..ch.pages.lastIndex.toFloat(),
        )
      }
    }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
      IconAction(ReaderIcons.Previous, "Previous chapter", c.previous != null) { c.open(c.position - 1) }
      IconAction(ReaderIcons.ToTop, "Scroll to top") { onSeek(0) }
      IconAction(ReaderIcons.Chapters, "Chapters", onClick = onChapters)
      val item = session.item(ch.id)
      if (item != null) {
        IconAction(if (item.bookmark) ReaderIcons.Bookmarked else ReaderIcons.Bookmark, if (item.bookmark) "Remove bookmark" else "Bookmark") { c.bookmark(item) }
      }
      IconAction(ReaderIcons.Next, "Next chapter", c.next != null) { c.open(c.position + 1) }
    }
  }
}

@Composable
internal fun Message(text: String, ink: Color, action: String, onAction: () -> Unit) {
  Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
    Text(text, color = ink, textAlign = TextAlign.Center)
    Button(onClick = onAction) { Text(action) }
  }
}
