package app.kizuna.browser

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import android.graphics.Color
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.webkit.CookieManager
import androidx.activity.result.ActivityResult
import android.webkit.WebChromeClient
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import org.json.JSONTokener

@InvokeArg class UrlArgs { lateinit var url: String }
@InvokeArg class PageArgs {
  lateinit var url: String
  var dark: Boolean = false
  var colours: List<String> = emptyList()
  var secure: Boolean = false
  var lockAfterMinutes: Int = -1
}
@InvokeArg class JsArgs { lateinit var js: String }
@InvokeArg class CookieArgs { lateinit var url: String; lateinit var name: String }
@InvokeArg class StatusBarArgs { var hidden: Boolean = false }
@InvokeArg class ShareArgs { lateinit var url: String; var title: String? = null }
@InvokeArg class AppearanceArgs { var style: String = "system" }
@InvokeArg class PathArgs { lateinit var path: String }
@InvokeArg class GoogleArgs { var interactive: Boolean = false; var stale: String? = null }
@InvokeArg class OnArgs { var on: Boolean = false }
@InvokeArg class ZoomArgs { var scale: Double = 1.0 }
@InvokeArg class OrientationArgs { var mode: String = "free" }
@InvokeArg class AuthArgs { var title: String = "Unlock Kizuna" }
@InvokeArg class ShareFileArgs { lateinit var path: String; var mime: String = "image/*"; var title: String? = null }
@InvokeArg class SaveFileArgs { lateinit var path: String; lateinit var name: String; var mime: String = "application/octet-stream" }

/**
 * Android side of Kizuna's browser fetching (`src/browser.rs`): a real WebView page, kept out of
 * sight over the app, that loads a site and runs JavaScript in it. When Cloudflare wants the user
 * to complete a check, the page is shown full screen with a Close button and the user solves it
 * themselves; nothing here automates or hides a check. Same commands as the iOS plugin.
 */
@TauriPlugin
class BrowserPlugin(private val activity: Activity) : Plugin(activity) {
  private var page: WebView? = null
  private var sheet: LinearLayout? = null
  /** The sheet's site name and loading bar, and what colours it (background, text, faint text, accent). */
  private var host: TextView? = null
  private var loading: ProgressBar? = null
  private var paint: ((Int, Int, Int, Int) -> Unit)? = null
  private var open = false
  private var closedByUser = false

  private var appView: WebView? = null
  /** True while a reader wants the volume keys (they turn pages instead of changing the volume). */
  @Volatile private var volumeKeysOn = false

  override fun load(webView: WebView) {
    super.load(webView)
    appView = webView
    // Key events never reach the page for the volume keys, so catch them on the window and pass
    // them to the page as a DOM event; everything else goes on as before.
    val win = activity.window
    val orig = win.callback
    win.callback = object : Window.Callback by orig {
      override fun dispatchKeyEvent(e: KeyEvent): Boolean {
        val up = e.keyCode == KeyEvent.KEYCODE_VOLUME_UP
        if (volumeKeysOn && (up || e.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN)) {
          if (e.action == KeyEvent.ACTION_DOWN) {
            val key = if (up) "up" else "down"
            appView?.evaluateJavascript("window.dispatchEvent(new CustomEvent('kizuna-volume-key',{detail:'$key'}))", null)
          }
          return true
        }
        return orig.dispatchKeyEvent(e)
      }
    }
  }

  /** Readers: keep the screen on while open (the WebView has no Screen Wake Lock API). */
  @Command fun keepScreenOn(invoke: Invoke) {
    val args = invoke.parseArgs(OnArgs::class.java)
    activity.runOnUiThread {
      if (args.on) activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      invoke.resolve()
    }
  }

  /** Novel reader double tap: undoes a pinch zoom of the app's page. `scale` is the page's current
   *  zoom (visualViewport.scale); the viewport meta can't do this in Android's WebView. */
  @Command fun resetZoom(invoke: Invoke) {
    val args = invoke.parseArgs(ZoomArgs::class.java)
    activity.runOnUiThread {
      if (args.scale > 1.0) appView?.zoomBy((1.0 / args.scale).coerceIn(0.01, 1.0).toFloat())
      invoke.resolve()
    }
  }

  /** More -> Secure screen: FLAG_SECURE blocks screenshots and blanks the app in Recents. */
  @Command fun secureScreen(invoke: Invoke) {
    val args = invoke.parseArgs(OnArgs::class.java)
    activity.runOnUiThread {
      if (args.on) activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
      else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
      invoke.resolve()
    }
  }

  /** Clears the WebView's cookies, which Mihon extensions and the hidden browser page share. */
  @Command fun clearCookies(invoke: Invoke) {
    activity.runOnUiThread {
      val cm = CookieManager.getInstance()
      cm.removeAllCookies {
        cm.flush()
        invoke.resolve()
      }
    }
  }

  /** Whether battery optimisation still applies to the app (it can stop background updates). */
  @Command fun batteryOptimized(invoke: Invoke) {
    val pm = activity.getSystemService(PowerManager::class.java)
    val out = JSObject()
    out.put("optimized", !pm.isIgnoringBatteryOptimizations(activity.packageName))
    invoke.resolve(out)
  }

  /** Opens the system dialog that leaves the app out of battery optimisation. */
  @SuppressLint("BatteryLife")
  @Command fun allowBackground(invoke: Invoke) {
    activity.runOnUiThread {
      try {
        activity.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${activity.packageName}")))
      } catch (e: Exception) {
        // Some phones lack that dialog: the full list instead.
        activity.startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
      }
      invoke.resolve()
    }
  }

  /** Manga reader: lock the screen to portrait or landscape ("free" follows the sensor again). */
  @Command fun orientation(invoke: Invoke) {
    val mode = invoke.parseArgs(OrientationArgs::class.java).mode
    activity.runOnUiThread {
      activity.requestedOrientation = when (mode) {
        "portrait" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        "landscape" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        else -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
      }
      invoke.resolve()
    }
  }

  /** Readers: volume keys turn pages while on (sent to the page as `kizuna-volume-key`). */
  @Command fun volumeKeys(invoke: Invoke) {
    volumeKeysOn = invoke.parseArgs(OnArgs::class.java).on
    invoke.resolve()
  }

  private val back = object : OnBackPressedCallback(false) {
    override fun handleOnBackPressed() = userClosed()
  }

  @SuppressLint("SetJavaScriptEnabled")
  private fun ensurePage(): WebView {
    page?.let { return it }
    val p = WebView(activity)
    p.settings.javaScriptEnabled = true
    p.settings.domStorageEnabled = true
    p.webViewClient = object : WebViewClient() {
      // All of the app's WebViews share one renderer. Unhandled, its death kills the whole app; the
      // app's own WebView restarts the app (MainActivity.onRendererGone), this page just goes away.
      override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        dropPage(view)
        return true
      }
    }
    // Sites made for a computer are fitted to the screen and can be pinched.
    p.settings.useWideViewPort = true
    p.settings.loadWithOverviewMode = true
    p.settings.builtInZoomControls = true
    p.settings.displayZoomControls = false
    p.webChromeClient = object : WebChromeClient() {
      override fun onProgressChanged(view: WebView, progress: Int) {
        loading?.let {
          it.progress = progress
          it.visibility = if (progress < 100) View.VISIBLE else View.INVISIBLE
        }
        host?.text = Uri.parse(view.url ?: "").host?.removePrefix("www.") ?: ""
      }
    }
    CookieManager.getInstance().setAcceptThirdPartyCookies(p, true)

    val dp = activity.resources.displayMetrics.density
    fun px(v: Int) = (v * dp).toInt()
    fun line(size: Float) = TextView(activity).apply {
      textSize = size
      isSingleLine = true
      ellipsize = TextUtils.TruncateAt.END
    }
    fun button(icon: Int, label: String, run: () -> Unit) = ImageButton(activity).apply {
      setImageResource(icon)
      contentDescription = label
      val ripple = TypedValue()
      activity.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true)
      setBackgroundResource(ripple.resourceId)
      setOnClickListener { run() }
    }
    val title = line(16f).apply { text = "Complete the check to continue" }
    val site = line(13f)
    val close = button(R.drawable.kizuna_close, "Close") { userClosed() }
    val reload = button(R.drawable.kizuna_reload, "Reload") { page?.reload() }
    val bar = LinearLayout(activity).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(px(4), px(8), px(4), px(8))
      addView(close, LinearLayout.LayoutParams(px(48), px(48)))
      addView(LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(px(8), 0, px(8), 0)
        addView(title)
        addView(site)
      }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
      addView(reload, LinearLayout.LayoutParams(px(48), px(48)))
    }
    val progress = ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal).apply { max = 100 }
    host = site
    loading = progress
    val s = LinearLayout(activity).apply {
      orientation = LinearLayout.VERTICAL
      addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
      addView(progress, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, px(3)))
      addView(p, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
      // Kept laid out but invisible while hidden, so the page keeps running at full size.
      visibility = View.INVISIBLE
      isClickable = true
    }
    paint = { back, ink, faint, accent ->
      s.setBackgroundColor(back)
      title.setTextColor(ink)
      site.setTextColor(faint)
      close.setColorFilter(ink)
      reload.setColorFilter(ink)
      progress.progressTintList = ColorStateList.valueOf(accent)
    }
    val dark = activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    if (dark) paint?.invoke(0xFF1B1B1B.toInt(), Color.WHITE, 0xFFBDBDBD.toInt(), Color.WHITE)
    else paint?.invoke(Color.WHITE, Color.BLACK, 0xFF616161.toInt(), Color.BLACK)
    ViewCompat.setOnApplyWindowInsetsListener(s) { v, insets ->
      // The notch when the phone is on its side, and the keyboard, which covered the page's fields.
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      insets
    }
    val root = activity.findViewById<FrameLayout>(android.R.id.content)
    root.addView(s, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    (activity as? AppCompatActivity)?.onBackPressedDispatcher?.addCallback(back)
    page = p
    sheet = s
    return p
  }

  private fun dropPage(view: WebView) {
    if (page !== view) return
    sheet?.let { (it.parent as? ViewGroup)?.removeView(it) }
    back.remove()
    view.destroy()
    page = null
    sheet = null
    host = null
    loading = null
    paint = null
    open = false
  }

  /** The app theme's colours for the bar, read from the app's own page. */
  private fun matchTheme() {
    val js = """JSON.stringify(['--surface-container','--on-surface','--on-surface-variant','--primary'].map(v => {
      const e = document.createElement('i'); e.style.color = 'var(' + v + ')'; document.body.append(e)
      const c = getComputedStyle(e).color; e.remove(); return (c.match(/\d+/g) || []).slice(0, 3).map(Number) }))"""
    appView?.evaluateJavascript(js) { raw ->
      runCatching {
        val all = JSONArray(JSONTokener(raw).nextValue() as String)
        val c = List(4) { i -> all.getJSONArray(i).let { Color.rgb(it.getInt(0), it.getInt(1), it.getInt(2)) } }
        paint?.invoke(c[0], c[1], c[2], c[3])
      }
    }
  }

  private fun setShown(shown: Boolean) {
    val s = sheet ?: return
    open = shown
    back.isEnabled = shown
    s.visibility = if (shown) View.VISIBLE else View.INVISIBLE
    if (shown) {
      matchTheme()
      s.bringToFront()
      s.requestApplyInsets()
    }
  }

  private fun userClosed() {
    closedByUser = true
    setShown(false)
  }

  @Command fun navigate(invoke: Invoke) {
    val args = invoke.parseArgs(UrlArgs::class.java)
    activity.runOnUiThread {
      ensurePage().loadUrl(args.url)
      invoke.resolve()
    }
  }

  @Command fun eval(invoke: Invoke) {
    val args = invoke.parseArgs(JsArgs::class.java)
    activity.runOnUiThread {
      ensurePage().evaluateJavascript(args.js) { raw ->
        // `raw` is the script's value as JSON; callers make it a string with JSON.stringify.
        val v = runCatching { JSONTokener(raw ?: "null").nextValue() }.getOrNull()
        val out = JSObject()
        if (v is String) out.put("result", v)
        invoke.resolve(out)
      }
    }
  }

  /** A site's page in the app (WebActivity). */
  @Command fun openPage(invoke: Invoke) {
    val a = invoke.parseArgs(PageArgs::class.java)
    val fallback = if (a.dark) listOf("#1B1B1B", "#FFFFFF", "#BDBDBD", "#FFFFFF") else listOf("#FFFFFF", "#000000", "#616161", "#000000")
    val colours = IntArray(4) { i -> runCatching { Color.parseColor(a.colours[i]) }.getOrElse { Color.parseColor(fallback[i]) } }
    activity.runOnUiThread {
      if (WebActivity.open(activity, a.url, WebLook(a.dark, colours, a.secure, a.lockAfterMinutes))) invoke.resolve()
      else invoke.reject("This doesn't have a web page")
    }
  }

  @Command fun show(invoke: Invoke) {
    activity.runOnUiThread {
      ensurePage()
      closedByUser = false
      setShown(true)
      invoke.resolve()
    }
  }

  @Command fun hide(invoke: Invoke) {
    activity.runOnUiThread {
      setShown(false)
      invoke.resolve()
    }
  }

  @Command fun status(invoke: Invoke) {
    activity.runOnUiThread {
      val out = JSObject()
      out.put("open", open)
      out.put("closedByUser", closedByUser)
      invoke.resolve(out)
    }
  }

  @Command fun cookie(invoke: Invoke) {
    val args = invoke.parseArgs(CookieArgs::class.java)
    val all = CookieManager.getInstance().getCookie(args.url)
    val value = all?.split(";")?.map { it.trim() }?.firstOrNull { it.startsWith(args.name + "=") }?.substringAfter('=')
    val out = JSObject()
    if (value != null) out.put("value", value)
    invoke.resolve(out)
  }

  /** Reader immersive mode: hide the status and navigation bars (a swipe brings them back briefly). */
  @Command fun statusBar(invoke: Invoke) {
    val args = invoke.parseArgs(StatusBarArgs::class.java)
    activity.runOnUiThread {
      val c = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
      c.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      if (args.hidden) c.hide(WindowInsetsCompat.Type.systemBars()) else c.show(WindowInsetsCompat.Type.systemBars())
      invoke.resolve()
    }
  }

  @Command fun share(invoke: Invoke) {
    val args = invoke.parseArgs(ShareArgs::class.java)
    activity.runOnUiThread {
      val send = Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, args.url)
        args.title?.let { putExtra(Intent.EXTRA_SUBJECT, it) }
      }
      activity.startActivity(Intent.createChooser(send, args.title))
      invoke.resolve()
    }
  }

  /** App lock: whether the phone has a screen lock (PIN, pattern, password) to confirm with. */
  @Command fun canAuthenticate(invoke: Invoke) {
    val km = activity.getSystemService(android.content.Context.KEYGUARD_SERVICE) as android.app.KeyguardManager
    invoke.resolve(JSObject().put("ok", km.isDeviceSecure))
  }

  /**
   * App lock: asks for a fingerprint / face or the phone's screen lock. Resolves `{ ok }`, with
   * `error` when it was cancelled or failed. Android 10+: the system biometric prompt (screen
   * lock allowed); Android 8-9: the "confirm your screen lock" screen.
   */
  @Command fun authenticate(invoke: Invoke) {
    val args = invoke.parseArgs(AuthArgs::class.java)
    activity.runOnUiThread {
      val sdk = android.os.Build.VERSION.SDK_INT
      if (sdk >= android.os.Build.VERSION_CODES.Q) {
        val b = android.hardware.biometrics.BiometricPrompt.Builder(activity).setTitle(args.title)
        if (sdk >= android.os.Build.VERSION_CODES.R) {
          b.setAllowedAuthenticators(
            android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_WEAK or
              android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
          )
        } else {
          @Suppress("DEPRECATION") b.setDeviceCredentialAllowed(true)
        }
        b.build().authenticate(
          android.os.CancellationSignal(),
          activity.mainExecutor,
          object : android.hardware.biometrics.BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: android.hardware.biometrics.BiometricPrompt.AuthenticationResult?) {
              invoke.resolve(JSObject().put("ok", true))
            }
            override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
              invoke.resolve(JSObject().put("ok", false).put("error", errString?.toString() ?: "cancelled"))
            }
          },
        )
      } else {
        val km = activity.getSystemService(android.content.Context.KEYGUARD_SERVICE) as android.app.KeyguardManager
        @Suppress("DEPRECATION")
        val intent = km.createConfirmDeviceCredentialIntent(args.title, null)
        if (intent == null) invoke.resolve(JSObject().put("ok", true)) // no screen lock set
        else startActivityForResult(invoke, intent, "authResult")
      }
    }
  }

  @ActivityCallback
  private fun authResult(invoke: Invoke, result: ActivityResult) {
    invoke.resolve(JSObject().put("ok", result.resultCode == Activity.RESULT_OK))
  }

  /**
   * Sync: an access token for Kizuna's hidden folder in the user's Google Drive. Without
   * `interactive`, only when access was granted before (no screen shown): `{ token }` or
   * `{ needsSignIn: true }`. With it, Google's account chooser and consent screen show when needed.
   * `stale` = a token Drive refused: dropped from Google's cache first, so a fresh one comes back.
   */
  @Command fun googleDriveToken(invoke: Invoke) {
    val args = invoke.parseArgs(GoogleArgs::class.java)
    val client = com.google.android.gms.auth.api.identity.Identity.getAuthorizationClient(activity)
    val request = com.google.android.gms.auth.api.identity.AuthorizationRequest.builder()
      .setRequestedScopes(listOf(com.google.android.gms.common.api.Scope("https://www.googleapis.com/auth/drive.appdata")))
      .build()
    val ask = {
      client.authorize(request)
        .addOnSuccessListener { result ->
          val pending = result.pendingIntent
          when {
            !result.hasResolution() -> invoke.resolve(JSObject().put("token", result.accessToken))
            !args.interactive || pending == null -> invoke.resolve(JSObject().put("needsSignIn", true))
            else -> activity.runOnUiThread { askUser(invoke, client, pending) }
          }
        }
        .addOnFailureListener { e -> invoke.reject(e.message ?: "Google sign-in failed") }
    }
    val stale = args.stale
    if (stale == null) ask()
    else client.clearToken(com.google.android.gms.auth.api.identity.ClearTokenRequest.builder().setToken(stale).build())
      .addOnCompleteListener { ask() }
  }

  /** Google's own screens (account chooser, consent), through the activity's result registry. */
  private fun askUser(invoke: Invoke, client: com.google.android.gms.auth.api.identity.AuthorizationClient, pending: android.app.PendingIntent) {
    val owner = activity as androidx.activity.ComponentActivity
    var launcher: androidx.activity.result.ActivityResultLauncher<androidx.activity.result.IntentSenderRequest>? = null
    launcher = owner.activityResultRegistry.register(
      "kizuna-google-" + System.nanoTime(),
      androidx.activity.result.contract.ActivityResultContracts.StartIntentSenderForResult(),
    ) { res ->
      launcher?.unregister()
      if (res.resultCode != Activity.RESULT_OK) {
        invoke.resolve(JSObject().put("cancelled", true))
        return@register
      }
      try {
        val result = client.getAuthorizationResultFromIntent(res.data)
        invoke.resolve(JSObject().put("token", result.accessToken))
      } catch (e: Exception) {
        invoke.reject(e.message ?: "Google sign-in failed")
      }
    }
    launcher.launch(androidx.activity.result.IntentSenderRequest.Builder(pending.intentSender).build())
  }

  /** Shares a file in the app's cache (a manga page) through the app's FileProvider. */
  @Command fun shareFile(invoke: Invoke) {
    val args = invoke.parseArgs(ShareFileArgs::class.java)
    activity.runOnUiThread {
      try {
        val uri = androidx.core.content.FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", java.io.File(args.path))
        val send = Intent(Intent.ACTION_SEND).apply {
          type = args.mime
          putExtra(Intent.EXTRA_STREAM, uri)
          args.title?.let { putExtra(Intent.EXTRA_TEXT, it) }
          addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        activity.startActivity(Intent.createChooser(send, args.title))
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject("Couldn't share: ${e.message}")
      }
    }
  }

  /**
   * Saves a picture to the phone's gallery, in Pictures/Kizuna (MediaStore: no storage
   * permission needed, Android 10+). Resolves `{ saved: false }` on older Android, where the
   * caller falls back to the "Save to…" picker.
   */
  @Command fun savePicture(invoke: Invoke) {
    val args = invoke.parseArgs(SaveFileArgs::class.java)
    if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.Q) {
      invoke.resolve(JSObject().put("saved", false))
      return
    }
    Thread {
      try {
        val values = android.content.ContentValues().apply {
          put(android.provider.MediaStore.Images.Media.DISPLAY_NAME, args.name)
          put(android.provider.MediaStore.Images.Media.MIME_TYPE, args.mime)
          put(android.provider.MediaStore.Images.Media.RELATIVE_PATH, "Pictures/Kizuna")
        }
        val resolver = activity.contentResolver
        val uri = resolver.insert(android.provider.MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
          ?: throw IllegalStateException("the gallery refused the file")
        resolver.openOutputStream(uri)!!.use { out -> java.io.File(args.path).inputStream().use { it.copyTo(out) } }
        invoke.resolve(JSObject().put("saved", true))
      } catch (e: Exception) {
        invoke.reject("Couldn't save the picture: ${e.message}")
      }
    }.start()
  }

  /**
   * "Save to…": the system file picker (Files, Drive, Downloads…) for a new document named
   * [SaveFileArgs.name]; the file at [SaveFileArgs.path] (written by Rust in the app's cache) is
   * copied there. Resolves `{ saved: false }` when the user backs out.
   */
  @Command fun saveFile(invoke: Invoke) {
    val args = invoke.parseArgs(SaveFileArgs::class.java)
    val pick = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
      addCategory(Intent.CATEGORY_OPENABLE)
      type = args.mime
      putExtra(Intent.EXTRA_TITLE, args.name)
    }
    startActivityForResult(invoke, pick, "saveFileResult")
  }

  @ActivityCallback
  private fun saveFileResult(invoke: Invoke, result: ActivityResult) {
    val uri = result.data?.data
    if (result.resultCode != Activity.RESULT_OK || uri == null) {
      invoke.resolve(JSObject().put("saved", false))
      return
    }
    val args = invoke.parseArgs(SaveFileArgs::class.java)
    Thread {
      try {
        activity.contentResolver.openOutputStream(uri, "wt")!!.use { out ->
          java.io.File(args.path).inputStream().use { it.copyTo(out) }
        }
        invoke.resolve(JSObject().put("saved", true))
      } catch (e: Exception) {
        invoke.reject("Couldn't save the file: ${e.message}")
      }
    }.start()
  }

  /**
   * In-app update: opens the system installer for the APK at [PathArgs.path] (in the app's cache,
   * `updates/`). Android first needs "Install unknown apps" allowed for Kizuna; without it this
   * opens that setting instead and resolves `{ status: "permission" }`, so the user can come back
   * and tap Install again. Otherwise `{ status: "started" }`.
   */
  @Command fun installApk(invoke: Invoke) {
    val args = invoke.parseArgs(PathArgs::class.java)
    activity.runOnUiThread {
      try {
        if (!activity.packageManager.canRequestPackageInstalls()) {
          activity.startActivity(
            Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, android.net.Uri.parse("package:${activity.packageName}"))
          )
          invoke.resolve(JSObject().put("status", "permission"))
          return@runOnUiThread
        }
        val uri = androidx.core.content.FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", java.io.File(args.path))
        val install = Intent(Intent.ACTION_VIEW).apply {
          setDataAndType(uri, "application/vnd.android.package-archive")
          addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        activity.startActivity(install)
        invoke.resolve(JSObject().put("status", "started"))
      } catch (e: Exception) {
        invoke.reject("Couldn't open the installer: ${e.message}")
      }
    }
  }

  /** Status bar / navigation bar icon colour for the app's Light/Dark choice ("system" follows the phone). */
  @Command fun appearance(invoke: Invoke) {
    val args = invoke.parseArgs(AppearanceArgs::class.java)
    style = args.style
    activity.runOnUiThread {
      reapplyAppearance(activity)
      invoke.resolve()
    }
  }

  companion object {
    @Volatile private var style = "system"

    /** Applies the last Light/Dark choice again (the splash screen resets the bars when it goes). */
    @JvmStatic fun reapplyAppearance(activity: Activity) {
      val systemDark = (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
      val dark = when (style) { "dark" -> true; "light" -> false; else -> systemDark }
      val c = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
      c.isAppearanceLightStatusBars = !dark
      c.isAppearanceLightNavigationBars = !dark
    }
  }
}
