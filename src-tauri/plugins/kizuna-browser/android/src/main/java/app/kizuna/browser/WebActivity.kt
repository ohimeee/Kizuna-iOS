package app.kizuna.browser

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.app.AppCompatDelegate
import androidx.appcompat.widget.PopupMenu
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

/** What the web page screen needs from the app: its theme, and the privacy settings. */
class WebLook(
  val dark: Boolean,
  /** Background, text, fainter text, accent. */
  val colours: IntArray,
  val secure: Boolean,
  /** App lock: minutes in the background before it locks, or -1 when it's off. */
  val lockAfterMinutes: Int,
)

/**
 * "Open in WebView", as in Mihon: a title's or chapter's page on its site, inside the app. Its cookies
 * are the ones Mihon extensions and the site check page use, so a login or a check done here counts
 * for them too. An ordinary WebView with its ordinary user agent.
 */
class WebActivity : AppCompatActivity() {
  private var web: WebView? = null
  private var stoppedAt = 0L
  private var lockAfterMinutes = -1

  @SuppressLint("SetJavaScriptEnabled")
  override fun onCreate(savedInstanceState: Bundle?) {
    val look = current
    val url = intent.getStringExtra(URL)
    if (look != null) delegate.localNightMode = if (look.dark) AppCompatDelegate.MODE_NIGHT_YES else AppCompatDelegate.MODE_NIGHT_NO
    super.onCreate(null)
    if (look == null || url == null) {
      // Android ended the process while this was in Recents: start at the app's front door, app
      // lock included.
      packageManager.getLaunchIntentForPackage(packageName)?.let { startActivity(it) }
      finish()
      return
    }
    lockAfterMinutes = look.lockAfterMinutes
    if (look.secure) window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    WindowCompat.setDecorFitsSystemWindows(window, false)
    window.statusBarColor = Color.TRANSPARENT
    window.navigationBarColor = Color.TRANSPARENT
    WindowCompat.getInsetsController(window, window.decorView).let {
      it.isAppearanceLightStatusBars = !look.dark
      it.isAppearanceLightNavigationBars = !look.dark
    }

    val (back, ink, faint, accent) = look.colours
    val dp = resources.displayMetrics.density
    fun px(v: Int) = (v * dp).toInt()
    fun line(size: Float, colour: Int) = TextView(this).apply {
      textSize = size
      setTextColor(colour)
      isSingleLine = true
      ellipsize = TextUtils.TruncateAt.END
    }
    fun button(icon: Int, label: String, run: (View) -> Unit) = ImageButton(this).apply {
      setImageResource(icon)
      setColorFilter(ink)
      contentDescription = label
      val ripple = TypedValue()
      theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true)
      setBackgroundResource(ripple.resourceId)
      setOnClickListener(run)
    }
    val title = line(16f, ink).apply { text = hostOf(url) }
    val site = line(13f, faint).apply { text = hostOf(url) }
    val progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
      max = 100
      progressTintList = ColorStateList.valueOf(accent)
    }
    val w = WebView(this)
    web = w
    val goBack = button(R.drawable.kizuna_back, "Back") { w.goBack() }
    val goForward = button(R.drawable.kizuna_forward, "Forward") { w.goForward() }
    val backPress = object : OnBackPressedCallback(false) {
      override fun handleOnBackPressed() = w.goBack()
    }
    onBackPressedDispatcher.addCallback(this, backPress)
    fun refresh() {
      for ((b, on) in listOf(goBack to w.canGoBack(), goForward to w.canGoForward())) {
        b.isEnabled = on
        b.alpha = if (on) 1f else 0.38f
      }
      backPress.isEnabled = w.canGoBack()
      site.text = hostOf(w.url ?: url)
    }

    w.settings.javaScriptEnabled = true
    w.settings.domStorageEnabled = true
    w.settings.allowFileAccess = false
    w.settings.allowContentAccess = false
    w.settings.useWideViewPort = true
    w.settings.loadWithOverviewMode = true
    w.settings.builtInZoomControls = true
    w.settings.displayZoomControls = false
    CookieManager.getInstance().setAcceptThirdPartyCookies(w, true)
    w.webViewClient = object : WebViewClient() {
      // Web pages only: ads on these sites like to open other apps.
      override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) = !isWeb(request.url.toString())
      override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) = refresh()
      override fun onPageFinished(view: WebView, url: String?) = refresh()
      // Unhandled, a dead renderer kills the app (see BrowserPlugin).
      override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        finish()
        return true
      }
    }
    w.webChromeClient = object : WebChromeClient() {
      override fun onProgressChanged(view: WebView, value: Int) {
        progress.progress = value
        progress.visibility = if (value < 100) View.VISIBLE else View.INVISIBLE
      }
      override fun onReceivedTitle(view: WebView, text: String?) {
        title.text = text?.takeIf { it.isNotBlank() } ?: hostOf(view.url ?: url)
      }
    }
    w.setDownloadListener { _, _, _, _, _ -> toast("Open this page in your browser to download files") }

    val more = button(R.drawable.kizuna_more, "More") { anchor ->
      PopupMenu(this, anchor, Gravity.END).apply {
        menu.add("Refresh").setOnMenuItemClickListener { w.reload(); true }
        menu.add("Share").setOnMenuItemClickListener { share(w.url ?: url); true }
        menu.add("Open in browser").setOnMenuItemClickListener { openOutside(w.url ?: url); true }
        menu.add("Clear cookies").setOnMenuItemClickListener {
          clearCookies(w.url ?: url)
          toast("Cookies cleared for ${hostOf(w.url ?: url)}")
          w.reload()
          true
        }
        show()
      }
    }
    val bar = LinearLayout(this).apply {
      gravity = Gravity.CENTER_VERTICAL
      setPadding(px(4), px(8), px(4), px(8))
      addView(button(R.drawable.kizuna_close, "Close") { finish() }, LinearLayout.LayoutParams(px(48), px(48)))
      addView(LinearLayout(this@WebActivity).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(px(8), 0, px(8), 0)
        addView(title)
        addView(site)
      }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
      for (b in listOf(goBack, goForward, more)) addView(b, LinearLayout.LayoutParams(px(48), px(48)))
    }
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(back)
      addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
      addView(progress, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, px(3)))
      addView(w, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
    }
    ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
      val b = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
      v.setPadding(b.left, b.top, b.right, b.bottom)
      WindowInsetsCompat.CONSUMED
    }
    setContentView(root)
    refresh()
    w.loadUrl(url)
  }

  private fun share(url: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
    startActivity(Intent.createChooser(send, null))
  }

  private fun openOutside(url: String) {
    runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }.onFailure { toast("No browser found") }
  }

  private fun toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_SHORT).show()

  /** This site's cookies only, also the ones it set for its whole domain. */
  private fun clearCookies(url: String) {
    val jar = CookieManager.getInstance()
    val names = jar.getCookie(url)?.split(";")?.map { it.substringBefore('=').trim() }.orEmpty()
    val host = Uri.parse(url).host ?: return
    val domains = generateSequence(host) { it.substringAfter('.', "").takeIf { d -> '.' in d } }.toList()
    for (n in names) {
      jar.setCookie(url, "$n=; Max-Age=0; Path=/; Secure")
      for (d in domains) jar.setCookie(url, "$n=; Max-Age=0; Path=/; Domain=$d; Secure")
    }
    jar.flush()
  }

  override fun onResume() {
    super.onResume()
    web?.onResume()
  }

  override fun onPause() {
    web?.onPause()
    CookieManager.getInstance().flush()
    super.onPause()
  }

  // App lock: this screen goes away when the lock is due, and the app under it asks.
  override fun onStop() {
    if (stoppedAt == 0L) stoppedAt = SystemClock.elapsedRealtime()
    super.onStop()
  }

  override fun onStart() {
    super.onStart()
    if (lockAfterMinutes >= 0 && stoppedAt > 0 && SystemClock.elapsedRealtime() - stoppedAt >= lockAfterMinutes * 60_000L) finish()
    stoppedAt = 0
  }

  override fun onDestroy() {
    web?.let {
      (it.parent as? ViewGroup)?.removeView(it)
      it.destroy()
    }
    web = null
    super.onDestroy()
  }

  companion object {
    private const val URL = "url"
    @Volatile private var current: WebLook? = null

    private fun isWeb(url: String) = url.startsWith("https://", true) || url.startsWith("http://", true)
    private fun hostOf(url: String) = Uri.parse(url).host?.removePrefix("www.") ?: url

    /** False when `url` isn't a web page. */
    @JvmStatic fun open(from: Context, url: String, look: WebLook): Boolean {
      if (!isWeb(url)) return false
      current = look
      from.startActivity(Intent(from, WebActivity::class.java).putExtra(URL, url))
      return true
    }
  }
}
