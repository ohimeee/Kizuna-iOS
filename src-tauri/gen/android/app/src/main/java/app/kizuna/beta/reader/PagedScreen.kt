package app.kizuna.beta.reader

import android.graphics.Paint
import android.graphics.Rect
import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.splineBasedDecay
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.VerticalPager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs

/** How a page sits on the screen: around the screen's centre, moved by (x, y), at `s` times its fit. */
private class PageView {
  var s by mutableFloatStateOf(1f)
  var x by mutableFloatStateOf(0f)
  var y by mutableFloatStateOf(0f)
  /** The page at its fit, and the screen, in px. */
  var w = 0f
  var h = 0f
  var screenW = 0f
  var screenH = 0f

  private val maxX get() = maxOf(0f, (w * s - screenW) / 2)
  private val maxY get() = maxOf(0f, (h * s - screenH) / 2)

  fun moveTo(nx: Float, ny: Float) {
    x = nx.coerceIn(-maxX, maxX)
    y = ny.coerceIn(-maxY, maxY)
  }

  /** The smallest zoom that stays: the whole page on the screen (a page taller or wider than it
   *  at its fit), else the fit. */
  val least get() = if (w > 0 && h > 0) minOf(1f, screenW / w, screenH / h) else 1f

  /** Zooms to `to`, keeping the spot under the screen point `at` still. `give`: a pinch may go a
   *  little smaller than `least`; the page springs back when the fingers lift. */
  fun zoom(to: Float, at: Offset, give: Boolean = false) {
    val ns = to.coerceIn(if (give) least * 0.6f else least, MAX_SCALE)
    val k = ns / s
    val fx = at.x - screenW / 2
    val fy = at.y - screenH / 2
    s = ns
    moveTo(fx - k * (fx - x), fy - k * (fy - y))
  }

  /** Back to its fit: from the top, and for a page wider than the screen from `side` (-1 = left). */
  fun reset(side: Int) {
    s = 1f
    moveTo(-side * maxX, maxY)
  }

  /** Whether a drag by `d` would move the page, so it isn't a page turn. On a zoomed page a slanted
   *  drag counts for both directions. */
  fun canMove(d: Offset): Boolean {
    val slant = if (s > 1.01f) 2f else 1f
    val acrossX = abs(d.x) * slant > abs(d.y) && (if (d.x > 0) x < maxX - 1 else x > -maxX + 1)
    val acrossY = abs(d.y) * slant >= abs(d.x) && (if (d.y > 0) y < maxY - 1 else y > -maxY + 1)
    return acrossX || acrossY
  }
}

private const val MAX_SCALE = 4f
private const val DOUBLE_TAP_SCALE = 2.5f

/** The paged modes: left to right, right to left, and vertical. `onTap(x, y, zoomed)`: 0..1 across the screen. */
@Composable
fun Pages(c: ReaderController, ch: LoadedChapter, pager: PagerState, session: ReaderSession, ink: Color, paint: Paint, onHold: (ReaderPage) -> Unit, onTap: (Float, Float, Boolean) -> Unit) {
  val leaves = c.leaves
  BoxWithConstraints(Modifier.fillMaxSize()) {
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    val density = LocalDensity.current.density
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(pager, width, height, c.layout) {
      // By key, as laid out: positions move when an earlier page turns out to be two.
      snapshotFlow { pager.layoutInfo.visiblePagesInfo.firstOrNull { it.index == pager.currentPage }?.key as? Int }
        .collect { if (it != null) c.onPage(width, height, it) }
    }
    val pull = remember(ch, pager) { ChapterPull(c, pager, !session.vertical, session.rtl, density, view, scope) }
    val page: @Composable (Int) -> Unit = { i ->
      c.leaves.getOrNull(i)?.let { ZoomablePage(c, ch.pages[it.page], it.half, i == pager.settledPage, width, height, session, ink, paint, onTap, onHold) }
    }
    val key: (Int) -> Any = { leaves.getOrNull(it)?.key ?: -it - 1 }
    if (session.vertical) {
      VerticalPager(pager, pull.modifier.fillMaxSize(), key = key, beyondViewportPageCount = 1, overscrollEffect = null) { page(it) }
    } else {
      HorizontalPager(pager, pull.modifier.fillMaxSize(), key = key, beyondViewportPageCount = 1, reverseLayout = session.rtl, overscrollEffect = null) { page(it) }
    }
    pull.Hint(this)
  }
}

@Composable
private fun ZoomablePage(
  c: ReaderController, page: ReaderPage, half: Int, settled: Boolean, width: Int, height: Int, session: ReaderSession, ink: Color, paint: Paint,
  onTap: (Float, Float, Boolean) -> Unit, onHold: (ReaderPage) -> Unit,
) {
  val err = page.error
  val img = page.image
  val tap by rememberUpdatedState(onTap)
  val hold by rememberUpdatedState(onHold)
  val side = session.startSide
  val placed = remember(page, half, width, height, img, page.inside, c.layout, session.mode) { c.place(page, half, width, height) }
  val v = remember(page, width, height, placed, side) {
    PageView().apply {
      screenW = width.toFloat()
      screenH = height.toFloat()
      if (placed != null) {
        w = placed.width.toFloat()
        h = placed.height.toFloat()
        reset(side)
      }
    }
  }
  // A page left behind goes back to its fit.
  LaunchedEffect(settled, v) {
    if (!settled) v.reset(side)
    else snapshotFlow { v.s > 1.2f }.collect { if (it) c.sharpen(page) }
  }
  val scope = rememberCoroutineScope()
  Box(
    Modifier.fillMaxSize().clipToBounds()
      .pointerInput(v) {
        coroutineScope {
          var fling: Job? = null
          awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            fling?.cancel()
            val speed = VelocityTracker()
            var moved = Offset.Zero
            var ours = false // moving or zooming the page
            var theirs = false // the pager's drag, until a second finger comes down
            while (true) {
              val e = awaitPointerEvent()
              val down = e.changes.filter { it.pressed }
              if (down.isEmpty()) break
              val d = e.calculatePan()
              if (down.size > 1) {
                ours = true
                speed.resetTracking()
                val at = e.calculateCentroid(useCurrent = false)
                if (at != Offset.Unspecified) v.zoom(v.s * e.calculateZoom(), at, give = true)
                v.moveTo(v.x + d.x, v.y + d.y)
                e.changes.forEach { it.consume() }
                continue
              }
              if (!ours) {
                if (theirs) continue
                moved += d
                if (moved.getDistance() < viewConfiguration.touchSlop) continue
                if (!v.canMove(moved)) {
                  theirs = true
                  continue
                }
                ours = true
              }
              speed.addPosition(down[0].uptimeMillis, down[0].position)
              v.moveTo(v.x + d.x, v.y + d.y)
              down[0].consume()
            }
            if (!ours) return@awaitEachGesture
            if (v.s < v.least) {
              fling = launch { animate(v.s, v.least) { s, _ -> v.zoom(s, Offset(v.screenW / 2, v.screenH / 2), give = true) } }
              return@awaitEachGesture
            }
            val vel = speed.calculateVelocity()
            if (abs(vel.x) + abs(vel.y) > 100f) fling = launch {
              var last = Offset.Zero
              AnimationState(Offset.VectorConverter, Offset.Zero, Offset(vel.x, vel.y)).animateDecay(splineBasedDecay(this@pointerInput)) {
                v.moveTo(v.x + value.x - last.x, v.y + value.y - last.y)
                last = value
              }
            }
          }
        }
      }
      .pointerInput(v) {
        detectTapGestures(
          onDoubleTap = { at ->
            if (page.image != null) scope.launch {
              if (v.s > 1.01f || v.s < 0.99f) {
                val (s0, x0, y0) = Triple(v.s, v.x, v.y)
                animate(0f, 1f) { f, _ ->
                  v.s = s0 + (1 - s0) * f
                  v.moveTo(x0 * (1 - f), y0 * (1 - f))
                }
              } else animate(1f, DOUBLE_TAP_SCALE) { s, _ -> v.zoom(s, at) }
            }
          },
          onLongPress = { if (page.image != null) hold(page) },
          onTap = { at -> tap(at.x / width, at.y / height, v.s > 1.01f) },
        )
      },
    contentAlignment = Alignment.Center,
  ) {
    when {
      err != null -> Message("Page ${page.index + 1}: $err", ink, "Retry") { c.retryPage(page) }
      img == null || placed == null || !c.ready(page) -> Loading(session)
      else -> {
        val dst = remember { Rect() }
        Canvas(Modifier.fillMaxSize()) {
          drawIntoCanvas { canvas ->
            val n = canvas.nativeCanvas
            n.save()
            n.translate(v.screenW / 2 + v.x, v.screenH / 2 + v.y)
            n.scale(v.s, v.s)
            if (placed.turned) n.rotate(90f)
            // From here on in the page's own px.
            n.scale(placed.kx, placed.ky)
            n.translate(-placed.src.exactCenterX(), -placed.src.exactCenterY())
            n.clipRect(placed.src)
            c.forEachTile(page, img.height) { bitmap, top, bottom ->
              dst.set(0, top, img.width, bottom)
              n.drawBitmap(bitmap, null, dst, paint)
            }
            n.restore()
          }
        }
      }
    }
  }
}
