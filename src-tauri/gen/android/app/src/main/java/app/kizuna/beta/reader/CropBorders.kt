package app.kizuna.beta.reader

import android.graphics.Bitmap
import android.graphics.Rect
import kotlin.math.abs

/** Crop borders, as in src/lib/reader/cropBorders.ts: the plain white or black margins around a
 *  scanned page, found on a small copy of it. */
object CropBorders {
  private const val TOLERANCE = 28
  /** Never more than this off one side (a mostly blank page stays a page). */
  private const val MAX_SIDE = 0.35f
  private const val MIN_SIDE = 0.01f

  /** The part of a `width` x `height` page inside its margins. */
  fun find(small: Bitmap, width: Int, height: Int): Rect {
    val whole = Rect(0, 0, width, height)
    val w = small.width
    val h = small.height
    if (w < 8 || h < 8) return whole
    val px = IntArray(w * h)
    small.getPixels(px, 0, w, 0, 0, w, h)
    fun r(p: Int) = p shr 16 and 255
    fun g(p: Int) = p shr 8 and 255
    fun b(p: Int) = p and 255
    val c = px[0]
    val light = r(c) > 220 && g(c) > 220 && b(c) > 220
    val dark = r(c) < 35 && g(c) < 35 && b(c) < 35
    if (!light && !dark) return whole
    fun stray(x: Int, y: Int): Boolean {
      val p = px[y * w + x]
      return abs(r(p) - r(c)) > TOLERANCE || abs(g(p) - g(c)) > TOLERANCE || abs(b(p) - b(c)) > TOLERANCE
    }
    // At most 0.5 % of a border row or column strays (scanner dust, jpeg noise).
    fun rowPlain(y: Int) = (0 until w).count { stray(it, y) } <= w * 0.005
    fun colPlain(x: Int, y0: Int, y1: Int) = (y0 until y1).count { stray(x, it) } <= (y1 - y0) * 0.005
    var top = 0
    while (top < h && rowPlain(top)) top++
    if (top == h) return whole // a blank page
    var bottom = h - 1
    while (bottom > top && rowPlain(bottom)) bottom--
    var left = 0
    while (left < w && colPlain(left, top, bottom + 1)) left++
    var right = w - 1
    while (right > left && colPlain(right, top, bottom + 1)) right--
    fun side(px: Int, size: Int, full: Int): Int {
      val f = px.toFloat() / size
      return if (f < MIN_SIDE) 0 else (minOf(MAX_SIDE, f) * full).toInt()
    }
    return Rect(side(left, w, width), side(top, h, height), width - side(w - 1 - right, w, width), height - side(h - 1 - bottom, h, height))
  }
}
