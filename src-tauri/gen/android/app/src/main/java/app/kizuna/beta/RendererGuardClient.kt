package app.kizuna.beta

import android.graphics.Bitmap
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient

/**
 * Wraps wry's RustWebViewClient (generated/, rewritten on every build, so it can't be edited) to add
 * onRenderProcessGone. Without it, when Android kills the WebView's renderer (low memory, or a
 * renderer crash) the whole app is killed a few seconds later. Every method RustWebViewClient
 * overrides is passed through, so the custom protocol, IPC (wry's Ipc reads the inner client's
 * currentUrl, set in onPageStarted) and navigation work as before. Keep this list in step with
 * generated/RustWebViewClient.kt after a Tauri upgrade.
 */
class RendererGuardClient(
  private val inner: WebViewClient,
  private val onGone: (WebView, RenderProcessGoneDetail) -> Unit,
) : WebViewClient() {
  override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
    inner.shouldInterceptRequest(view, request)

  override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
    inner.shouldOverrideUrlLoading(view, request)

  override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) = inner.onPageStarted(view, url, favicon)

  override fun onPageFinished(view: WebView, url: String) = inner.onPageFinished(view, url)

  override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) =
    inner.doUpdateVisitedHistory(view, url, isReload)

  override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) =
    inner.onReceivedError(view, request, error)

  override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
    onGone(view, detail)
    return true // handled: the app stays alive
  }
}
