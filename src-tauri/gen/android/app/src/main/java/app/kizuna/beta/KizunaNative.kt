package app.kizuna.beta

import android.content.Context
import kotlin.concurrent.thread

/** Process-wide setup for the Rust core (src-tauri/src/android_bg.rs). */
object KizunaNative {
  @Volatile private var ready = false
  private val initLock = Any()

  @JvmStatic private external fun initTls(context: Context)

  /** Connects the Rust manga code to the Mihon extensions (MihonBridge) and the update scheduler. */
  @JvmStatic private external fun initBridge()

  /** Opens the library on a thread of its own, for the app about to start (src-tauri/src/early.rs). */
  @JvmStatic private external fun openEarly(dataDir: String, cacheDir: String)

  /** Debug check (DebugHooks): a request through the Rust browser path (src/browser.rs). Blocks; not on the main thread. */
  @JvmStatic external fun browserFetch(url: String): String

  /** The download notification's Pause button (DownloadService): pauses the Rust download queue. */
  @JvmStatic external fun pauseDownloads()

  /** Loads the Rust library and gives rustls the app context (Android's certificate store). */
  fun init(context: Context) {
    if (ready) return
    synchronized(initLock) {
      if (ready) return
      installCrashLog(context.applicationContext)
      System.loadLibrary("kizuna_desktop_lib")
      initTls(context.applicationContext)
      app.kizuna.mihon.MihonBridge.init(context)
      LibraryUpdateJob.appContext = context.applicationContext
      DownloadService.createChannel(context.applicationContext)
      BackupJob.createChannel(context.applicationContext)
      initBridge()
      ready = true
    }
  }

  private var starting: Thread? = null

  /** `init` on a thread of its own, then the library starts opening too, while the web engine and
   *  the screen come up. Called by KizunaApp, or by MainActivity if the process was already there. */
  @Synchronized fun startForScreen(context: Context): Thread {
    val app = context.applicationContext
    return starting ?: thread(name = "kizuna-init") {
      init(app)
      openEarly(app.dataDir.absolutePath, app.cacheDir.absolutePath)
    }.also { starting = it }
  }

  /** An uncaught Kotlin/Java exception goes into the app log (src-tauri/src/applog.rs, same file and
   *  line format) before the usual crash, so More -> Data and storage -> Share logs can include it. */
  private fun installCrashLog(app: Context) {
    val previous = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, e ->
      AppLog.error(app, "crash", "thread '${thread.name}' ${e.stackTraceToString()}")
      previous?.uncaughtException(thread, e)
    }
  }
}
