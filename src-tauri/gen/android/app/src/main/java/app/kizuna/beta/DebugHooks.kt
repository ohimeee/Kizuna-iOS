package app.kizuna.beta

import android.app.Activity
import android.content.Intent
import android.util.Log

/**
 * Debug builds only: end-to-end checks started from adb, e.g.
 * `adb shell "am start -n app.kizuna.beta/.MainActivity --es bg_test 20"`.
 * - `bg_test <seconds>`: schedule a background library update (LibraryUpdateJob)
 * - `cf_test "<url>|<url>"`: fetch through the browser page (src-tauri/src/browser.rs)
 * Results go to logcat (tags KizunaBg, KizunaCf).
 */
object DebugHooks {
  fun run(activity: Activity, intent: Intent) {
    intent.getStringExtra("bg_test")?.let { LibraryUpdateJob.schedule(activity, it.toLong()) }
    intent.getStringExtra("cf_test")?.let { urls ->
      Thread {
        Thread.sleep(4000) // let the app finish starting (the browser page needs the Tauri app)
        urls.split('|').forEach { Log.i("KizunaCf", "$it -> " + KizunaNative.browserFetch(it)) }
      }.start()
    }
  }
}
