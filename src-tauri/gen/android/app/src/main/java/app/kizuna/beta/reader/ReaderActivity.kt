package app.kizuna.beta.reader

import android.app.ActivityOptions
import android.content.Intent
import android.content.pm.ActivityInfo
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import app.kizuna.beta.AppLog
import app.kizuna.beta.LibraryUpdateJob
import app.kizuna.beta.MainActivity
import org.json.JSONArray
import org.json.JSONObject

/**
 * The native manga reader, drawn over MainActivity, whose page waits for
 * [ReaderNative.closed]. Pages are decoded in strips here instead of in the WebView, which keeps
 * memory down on long chapters.
 */
class ReaderActivity : ComponentActivity() {
  private var session: ReaderSession? = null
  private var controller: ReaderController? = null
  private var step: Step? = null
  private var controls by mutableStateOf(false)
  private var reported = false
  private var stoppedAt = 0L

  override fun onCreate(savedInstanceState: Bundle?) {
    // Light bar icons over the pages; systemBars sets them for the reader's own bars.
    enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
    super.onCreate(savedInstanceState)
    val session = pending
    pending = null
    if (session == null) {
      // Android ended the process while the reader was in Recents: start at the app's front door
      // (app lock included); the saved page is where reading resumes.
      reported = true
      startActivity(Intent(this, MainActivity::class.java))
      finish()
      return
    }
    this.session = session
    openNovelId = session.novelId
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    if (session.secure) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    if (Build.VERSION.SDK_INT >= 28) {
      window.attributes = window.attributes.apply { layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES }
    }
    // Until Compose draws its first frame.
    window.decorView.setBackgroundColor(Color.parseColor(when (session.background) { "white" -> "#FFFFFF"; "gray" -> "#6B6B6B"; else -> "#000000" }))
    turn(session.orientation)
    val c = ReaderController(session, lifecycleScope, resources.displayMetrics.density) { what, e ->
      Log.w("Kizuna", "reader: $what", e)
      AppLog.error(this, "reader", "$what: ${e.message ?: e}")
    }
    controller = c
    c.open(session.start)
    val colours = readerColours(session.dark, session.theme)
    setContent {
      MaterialTheme(colorScheme = colours) {
        BackHandler { close("back") }
        LaunchedEffect(controls) { systemBars(controls) }
        LaunchedEffect(session.orientation) { turn(session.orientation) }
        ReaderScreen(c, session, controls, { controls = it }, { step = it }, ::close)
      }
    }
  }

  private fun turn(orientation: String) {
    requestedOrientation = when (orientation) {
      "portrait" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
      "landscape" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
      else -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }
  }

  private fun systemBars(show: Boolean) {
    val bars = WindowCompat.getInsetsController(window, window.decorView)
    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    val light = show && session?.dark == false
    bars.isAppearanceLightStatusBars = light
    bars.isAppearanceLightNavigationBars = light
    if (show) bars.show(WindowInsetsCompat.Type.systemBars()) else bars.hide(WindowInsetsCompat.Type.systemBars())
  }

  /** `reason`: "back", "reopen" (open
   *  `chapter` with the chapter order worked out again), "locked" (app lock) or "cleared" (Android
   *  closed it, e.g. the app was opened again from its icon, which clears what's above MainActivity). */
  private fun close(reason: String, chapter: Long? = null) {
    report(reason, chapter)
    finish()
  }

  private fun report(reason: String, chapter: Long? = null) {
    if (reported) return
    reported = true
    openNovelId = null
    countTime()
    val c = controller ?: return
    val result = JSONObject()
      .put("reason", reason)
      .put("chapterId", chapter ?: c.entry.id)
      .put("visited", JSONArray(c.visited.toList()))
      .put("seconds", readMs / 1000)
    c.close { ReaderNative.closed(result.toString()) }
  }

  override fun dispatchKeyEvent(event: KeyEvent): Boolean {
    val s = session
    val up = event.keyCode == KeyEvent.KEYCODE_VOLUME_UP
    if (s != null && s.volumeKeys && (up || event.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN)) {
      if (event.action == KeyEvent.ACTION_DOWN) step?.invoke(if (up == s.volumeKeysInverted) 1 else -1)
      return true
    }
    return super.dispatchKeyEvent(event)
  }

  // ---- reading time (More -> Statistics) -----------------------------------------------------
  // As usage.svelte.ts counts it: while in front, up to 15 minutes after the last touch.
  private var readMs = 0L
  private var countedAt = 0L

  private fun countTime() {
    val now = SystemClock.elapsedRealtime()
    if (countedAt > 0) {
      readMs += (now - countedAt).coerceAtMost(IDLE_MS)
      countedAt = now
    }
  }

  override fun onUserInteraction() {
    super.onUserInteraction()
    countTime()
  }

  override fun onResume() {
    super.onResume()
    countedAt = SystemClock.elapsedRealtime()
  }

  override fun onPause() {
    countTime()
    countedAt = 0
    controller?.saveNow()
    super.onPause()
  }

  // ---- app lock ------------------------------------------------------------------------------
  private fun lockDue(): Boolean {
    val after = session?.lockAfterMinutes ?: -1
    return after >= 0 && stoppedAt > 0 && SystemClock.elapsedRealtime() - stoppedAt >= after * 60_000L
  }

  override fun onStop() {
    if (stoppedAt == 0L) stoppedAt = SystemClock.elapsedRealtime()
    super.onStop()
  }

  override fun onStart() {
    super.onStart()
    if (lockDue()) close("locked")
    stoppedAt = 0
  }

  override fun onDestroy() {
    report(if (lockDue()) "locked" else "cleared")
    super.onDestroy()
  }

  companion object {
    private const val IDLE_MS = 15 * 60_000L
    @Volatile private var pending: ReaderSession? = null
    /** The title being read while the reader is open (MainActivity.onRendererGone). */
    @Volatile var openNovelId: Long? = null
      private set

    /** From Rust (android_bg::open_reader), on any thread. */
    @JvmStatic fun open(json: String) {
      val ctx = LibraryUpdateJob.appContext ?: throw IllegalStateException("the app isn't ready")
      pending = ReaderSession(json)
      ctx.startActivity(
        Intent(ctx, ReaderActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        ActivityOptions.makeCustomAnimation(ctx, android.R.anim.fade_in, android.R.anim.fade_out).toBundle(),
      )
    }
  }
}
