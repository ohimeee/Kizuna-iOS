package app.kizuna.beta

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebView
import android.widget.Toast
import androidx.lifecycle.Lifecycle
import app.kizuna.beta.reader.ReaderActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen

class MainActivity : TauriActivity() {
  // The system splash is the app's only splash: it stays up until the UI is ready (with a
  // timeout in case the page never says so).
  @Volatile private var pageDrawn = false
  private val startedAt = SystemClock.uptimeMillis()
  private val main = Handler(Looper.getMainLooper())

  override fun onCreate(savedInstanceState: Bundle?) {
    // The Rust core loads beside the web engine: one after the other cost ~0.1 s of the start.
    val native = KizunaNative.startForScreen(this)
    val splash = installSplashScreen()
    splash.setKeepOnScreenCondition {
      !pageDrawn && SystemClock.uptimeMillis() - startedAt < SPLASH_TIMEOUT_MS
    }
    // The only splash: a quick fade over the ready library (220 ms kept the library waiting).
    splash.setOnExitAnimationListener { view ->
      view.view.animate().alpha(0f).setDuration(90L).withEndAction {
        view.remove()
        app.kizuna.browser.BrowserPlugin.reapplyAppearance(this)
      }.start()
    }
    enableEdgeToEdge()
    warmWebEngine()
    native.join() // before the Rust core makes any request
    super.onCreate(savedInstanceState)
    alive = true
    pendingRoute = routeOf(intent)
    if (intent?.getBooleanExtra(EXTRA_RENDERER_RESTART, false) == true) {
      Toast.makeText(this, "Kizuna restarted after its page stopped", Toast.LENGTH_LONG).show()
    }
    if (BuildConfig.DEBUG) DebugHooks.run(this, intent)
  }

  /** Starting the web engine and its separate page process takes a few hundred ms, and the app's own
   *  WebView only comes once the Rust core is up. An empty one gets both going; the real one then
   *  uses the same process. Gone once the page is on screen. */
  private var warmWebView: WebView? = null

  private fun warmWebEngine() {
    // No usable WebView on the phone: the real one reports that.
    warmWebView = runCatching { WebView(applicationContext).apply { loadUrl("about:blank") } }.getOrNull()
  }

  private fun dropWarmWebView() {
    warmWebView?.destroy()
    warmWebView = null
  }

  // A notification (LibraryUpdateJob's "new chapters") or the widget opens a screen: right away if the page is up,
  // else once it is (waitForPage).
  private var pendingRoute: String? = null

  private fun routeOf(intent: Intent?): String? {
    // Text shared to Kizuna from another app searches every source for it (Mihon does the same).
    // URL-encoded, so it can't break out of the JS string openPendingRoute puts it in.
    if (intent?.action == Intent.ACTION_SEND && intent.type == "text/plain") {
      val raw = intent.getStringExtra(Intent.EXTRA_TEXT)?.trim().orEmpty()
      // A page shared from a browser (some apps send "Title https://..."): just the link, which the
      // search page opens through the source on that site.
      val link = Regex("""https?://\S+""").findAll(raw).map { it.value }.toList().singleOrNull()?.take(500)
      val text = link ?: raw.take(200).takeIf { it.isNotEmpty() } ?: return null
      return "/browse/search?q=" + java.net.URLEncoder.encode(text, "UTF-8").replace("+", "%20")
    }
    // An extension repo site's "Add to Mihon" link (tachiyomi:// or mihon://add-repo?url=...): opens
    // Browse -> Manga -> Extensions with the link filled in; the user still taps Add.
    val data = intent?.data
    if (intent?.action == Intent.ACTION_VIEW && data != null && data.host == "add-repo") {
      val url = data.getQueryParameter("url")?.trim()?.take(500)?.takeIf { it.startsWith("https://") } ?: return null
      return "/browse?kind=manga&addRepo=" + java.net.URLEncoder.encode(url, "UTF-8").replace("+", "%20")
    }
    // Back to the page that was open when the renderer died (onRendererGone). Only characters that
    // can't end the JS string openPendingRoute puts it in.
    intent?.getStringExtra(EXTRA_RESUME_ROUTE)?.takeIf { it.length <= 300 && it.matches(Regex("^/[A-Za-z0-9/_.?=&%-]*$")) }?.let { return it }
    // A notification or the home-screen widget (UpdatesWidget: /novel/<id>).
    return intent?.getStringExtra(LibraryUpdateJob.EXTRA_ROUTE)?.takeIf { it.matches(Regex("^/[a-z0-9/-]*$")) }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    pendingRoute = routeOf(intent)
    if (BuildConfig.DEBUG) DebugHooks.run(this, intent)
    if (pageDrawn) openPendingRoute()
  }

  private fun openPendingRoute() {
    val route = pendingRoute ?: return
    pendingRoute = null
    webView?.evaluateJavascript("window.__kizunaNavigate && window.__kizunaNavigate('$route')", null)
  }

  /** Android 13+: ask once for notifications (library updates), after the splash is gone. */
  private fun askForNotifications() {
    if (Build.VERSION.SDK_INT < 33) return
    if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
    val prefs = getSharedPreferences("kizuna", MODE_PRIVATE)
    if (prefs.getBoolean("asked_notifications", false)) return
    prefs.edit().putBoolean("asked_notifications", true).apply()
    ActivityCompat.requestPermissions(this, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
    // Before the page loads: +layout.svelte calls it when it sets window.__kizunaReady.
    webView.addJavascriptInterface(object {
      @JavascriptInterface fun ready() { main.post { waitForPage(webView, again = false) } }
      /** Back on the library (androidBack.ts): to the background, still running. */
      @JavascriptInterface fun leave() { main.post { moveTaskToBack(true) } }
    }, "KizunaStart")
    ViewCompat.setOnApplyWindowInsetsListener(webView) { _, insets ->
      val b = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val d = resources.displayMetrics.density
      safeAreaJs = "(s=>{s.setProperty('--safe-top','${b.top / d}px');s.setProperty('--safe-bottom','${b.bottom / d}px');" +
        "s.setProperty('--safe-left','${b.left / d}px');s.setProperty('--safe-right','${b.right / d}px')})(document.documentElement?.style ?? {setProperty(){}})"
      applySafeArea()
      insets
    }
    waitForPage(webView)
    // wry sets its WebViewClient right after this callback, in the same main-thread task.
    main.post { guardRenderer(webView) }
  }

  private fun guardRenderer(webView: WebView) {
    val inner = webView.webViewClient
    if (inner is RendererGuardClient) return
    webView.webViewClient = RendererGuardClient(inner) { view, detail -> onRendererGone(view, detail) }
  }

  /** The WebView's renderer is gone (see RendererGuardClient): this WebView can't be used again and
   *  Tauri can't make a new one, so start the app again on the same page. In the background Android
   *  won't let an app start an activity; ending the process then is an ordinary process death, and
   *  the app starts fresh next time it's opened. */
  private fun onRendererGone(view: WebView, detail: RenderProcessGoneDetail) {
    val why = if (detail.didCrash()) "crashed" else "was stopped by the system"
    val uri = view.url?.let(android.net.Uri::parse)
    val route = uri?.path?.let { p -> p + (uri.encodedQuery?.let { "?$it" } ?: "") }?.takeIf { it != "/" }
    val inFront = lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
    AppLog.error(this, "webview", "renderer $why on ${route ?: "?"}; ${if (ReaderActivity.openNovelId != null) "restarting once the native reader closes" else if (inFront) "restarting the app" else "ending the app (in the background)"}")
    (view.parent as? ViewGroup)?.removeView(view)
    view.destroy()
    // The native reader is over this screen and doesn't need the WebView: let the user read on, and
    // restart on the title's page once the reader closes (onResume).
    ReaderActivity.openNovelId?.let { id ->
      webView = null
      restartRoute = "/novel/$id"
      return
    }
    if (inFront) restartOn(route)
    android.os.Process.killProcess(android.os.Process.myPid())
  }

  /** Set when the renderer died behind the native reader: where to start again (onResume). */
  private var restartRoute: String? = null

  private fun restartOn(route: String?) = startActivity(
    Intent(this, MainActivity::class.java)
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
      .putExtra(EXTRA_RESUME_ROUTE, route)
      .putExtra(EXTRA_RENDERER_RESTART, true),
  )

  // app.css reads --safe-* (WebView before 140 gets env(safe-area-inset-*) wrong), so set them from
  // the real insets: whenever they change, and again once the page is up (see waitForPage).
  // Insets can change (a rotation) before the document exists; the JS then does nothing instead
  // of throwing into the error log.
  private var webView: WebView? = null
  private var safeAreaJs: String? = null

  private fun applySafeArea() {
    val js = safeAreaJs ?: return
    webView?.evaluateJavascript(js, null)
  }

  // Wait until the layout says the app is ready (+layout.svelte sets window.__kizunaReady after
  // settings load), then postVisualStateCallback fires once that state is on screen. The page also
  // calls KizunaStart.ready(); asking every so often is the fallback.
  private var pageReady = false

  private fun waitForPage(webView: WebView, again: Boolean = true) {
    if (pageDrawn || pageReady) return
    webView.evaluateJavascript("window.__kizunaReady === true") { found ->
      if (pageReady) return@evaluateJavascript
      if (found == "true") {
        pageReady = true
        applySafeArea()
        webView.postVisualStateCallback(0, object : WebView.VisualStateCallback() {
          override fun onComplete(requestId: Long) {
            pageDrawn = true
            window.decorView.invalidate() // the splash checks pageDrawn when a frame is drawn
            openPendingRoute()
            main.postDelayed({ dropWarmWebView() }, 1000)
            main.postDelayed({ askForNotifications() }, 800)
          }
        })
      } else if (again) {
        main.postDelayed({ waitForPage(webView) }, 100)
      }
    }
  }

  override fun onResume() {
    super.onResume()
    resumed = true
    restartRoute?.let {
      restartOn(it)
      android.os.Process.killProcess(android.os.Process.myPid())
    }
  }

  override fun onPause() {
    resumed = false
    super.onPause()
  }

  override fun onDestroy() {
    alive = false
    dropWarmWebView()
    super.onDestroy()
  }

  companion object {
    private const val SPLASH_TIMEOUT_MS = 6000L
    private const val EXTRA_RESUME_ROUTE = "app.kizuna.RESUME_ROUTE"
    private const val EXTRA_RENDERER_RESTART = "app.kizuna.RENDERER_RESTART"
    @Volatile @JvmStatic var alive = false
    /** In front right now (BackupJob.notifyRestore skips its notification then). */
    @Volatile @JvmStatic var resumed = false
  }
}
