package app.kizuna.beta

import android.content.Context
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** Kotlin's way into the app log (src-tauri/src/applog.rs): same file and line format, for the
 *  moments Rust can't be asked (a crash, a dead WebView renderer). Errors only; never throws. */
object AppLog {
  fun error(ctx: Context, tag: String, msg: String) {
    try {
      val dir = File(ctx.dataDir, "logs").apply { mkdirs() }
      val at = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS", Locale.US).format(Date())
      File(dir, "kizuna.log").appendText("$at E [$tag] ${msg.trimEnd()}\n")
    } catch (_: Throwable) {}
  }
}
