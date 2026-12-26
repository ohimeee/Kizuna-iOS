package app.kizuna.beta.reader

/** Tap zones, as in src/lib/reader/tapZones.ts. Positions are 0..1 across the screen. */
object TapZones {
  private class Zone(val x0: Float, val y0: Float, val x1: Float, val y1: Float, val region: String)

  private const val T = 1 / 3f
  private const val T2 = 2 / 3f
  private val layouts = mapOf(
    "lshaped" to listOf(Zone(0f, 0f, 1f, T, "prev"), Zone(0f, T, T, T2, "prev"), Zone(T2, T, 1f, T2, "next"), Zone(0f, T2, 1f, 1f, "next")),
    "kindle" to listOf(Zone(0f, 0f, 1f, T, "menu"), Zone(0f, T, T, 1f, "prev"), Zone(T, T, 1f, 1f, "next")),
    "edge" to listOf(Zone(0f, 0f, T, 1f, "next"), Zone(T2, 0f, 1f, 1f, "next"), Zone(T, T2, T2, 1f, "prev")),
    "rightLeft" to listOf(Zone(0f, 0f, T, 1f, "left"), Zone(T2, 0f, 1f, 1f, "right")),
  )

  /** Which way a tap moves: 1 later in the chapter, -1 earlier, 0 = the menu. */
  fun step(layout: String, invert: String, x: Float, y: Float, rtl: Boolean): Int {
    val px = if (invert == "horizontal" || invert == "both") 1 - x else x
    val py = if (invert == "vertical" || invert == "both") 1 - y else y
    return when (layouts[layout]?.firstOrNull { px >= it.x0 && px < it.x1 && py >= it.y0 && py < it.y1 }?.region) {
      "next" -> 1
      "prev" -> -1
      "left" -> if (rtl) 1 else -1
      "right" -> if (rtl) -1 else 1
      else -> 0
    }
  }
}
