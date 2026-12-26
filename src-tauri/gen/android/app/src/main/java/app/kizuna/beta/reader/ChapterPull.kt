package app.kizuna.beta.reader

import android.view.HapticFeedbackConstants
import android.view.View
import androidx.compose.animation.core.animate
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs

/**
 * Pulling past either end of a chapter for the next / previous one, as in the web reader
 * (chapterPull.ts). `reversed`: later pages are to the left (right-to-left reading).
 * `absorb` may use up leftover movement first (a zoomed strip moving inside the screen), and
 * `atEdge(end)` says whether that strip is as far as it goes.
 */
class ChapterPull(
  private val c: ReaderController,
  private val state: ScrollableState,
  private val horizontal: Boolean,
  private val reversed: Boolean,
  private val density: Float,
  private val view: View,
  private val scope: CoroutineScope,
  private val absorb: (Float) -> Float = { 0f },
  private val atEdge: (Boolean) -> Boolean = { true },
) : NestedScrollConnection {
  /** The finger's travel past the end in dp, positive towards the next chapter. */
  private var travel by mutableFloatStateOf(0f)
  private var done = false
  /** Where the pages were when the finger went down: a swipe that only reaches the end stops there. */
  private var fromStart = false
  private var fromEnd = false

  private fun main(o: Offset) = (if (horizontal) o.x else o.y) * (if (reversed) -1 else 1)
  private fun along(v: Float) = (if (reversed) -v else v).let { if (horizontal) Offset(it, 0f) else Offset(0f, it) }

  override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
    if (travel == 0f || done || source != NestedScrollSource.UserInput) return Offset.Zero
    val d = -main(available) / density
    if (d * travel >= 0) return Offset.Zero
    // Dragging back: undo the pull before the pages scroll again.
    val before = travel
    travel = if (abs(d) >= abs(travel)) 0f else travel + d
    return along(-(travel - before) * density)
  }

  override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
    val used = if (travel == 0f) absorb(main(available)) else 0f
    val left = main(available) - used
    if (done || source != NestedScrollSource.UserInput || abs(left) < 0.01f) return along(used)
    if (travel == 0f && !(if (left < 0) fromEnd else fromStart)) return along(used)
    travel += -left / density
    val forward = travel > 0
    val has = if (forward) c.next != null else c.previous != null
    if (has && pullDistance(abs(travel), true) >= PULL_HARD) {
      done = true
      travel = 0f
      view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
      if (forward) c.finishAndNext() else c.open(c.position - 1)
    }
    return available
  }

  override suspend fun onPreFling(available: Velocity): Velocity {
    if (travel == 0f) return Velocity.Zero
    scope.launch { animate(travel, 0f) { v, _ -> travel = v } }
    return available
  }

  /** For the scrolling element: listens for the pull and follows the finger. */
  val modifier: Modifier = Modifier
    .nestedScroll(this)
    .pointerInput(this) {
      awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        fromStart = !state.canScrollBackward && atEdge(false)
        fromEnd = !state.canScrollForward && atEdge(true)
      }
    }
    .graphicsLayer {
      val has = if (travel > 0) c.next != null else c.previous != null
      val px = -pullDistance(abs(travel), has) * this@ChapterPull.density * (if (travel > 0) 1 else -1) * (if (reversed) -1 else 1)
      if (horizontal) translationX = px else translationY = px
    }

  @Composable
  fun Hint(box: BoxScope) {
    if (travel == 0f) return
    val forward = travel > 0
    val target = if (forward) c.next else c.previous
    val side = when {
      !horizontal -> if (forward) Alignment.BottomCenter else Alignment.TopCenter
      forward != reversed -> Alignment.CenterEnd
      else -> Alignment.CenterStart
    }
    with(box) {
      Text(
        target?.let { "Keep pulling: ${it.name}" } ?: if (forward) "No next chapter" else "No previous chapter",
        color = Ink, fontSize = 13.sp, textAlign = TextAlign.Center,
        modifier = Modifier.align(side).statusBarsPadding().navigationBarsPadding().padding(20.dp)
          .background(Bar, RoundedCornerShape(16.dp)).padding(horizontal = 14.dp, vertical = 8.dp),
      )
    }
  }

  private companion object {
    // chapterPull.ts, in dp.
    const val PULL_HARD = 70f
    fun pullDistance(travel: Float, hasTarget: Boolean): Float = when {
      !hasTarget -> minOf(travel * 0.2f, 36f)
      travel <= 80f -> travel * 0.5f
      else -> minOf(PULL_HARD, 40f + (travel - 80f) * 0.25f)
    }
  }
}
