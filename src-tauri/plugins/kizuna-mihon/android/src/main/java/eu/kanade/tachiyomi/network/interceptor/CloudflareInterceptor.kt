package eu.kanade.tachiyomi.network.interceptor

import okhttp3.Interceptor
import okhttp3.Response

/**
 * A pass-through stand-in, NOT a Cloudflare solver (same as Kizuna Desktop's ext-host).
 *
 * Keiyoushi extensions refuse to run unless the default client contains an interceptor with this
 * name ("CloudflareInterceptor must be present in default client"). Kizuna doesn't bypass bot
 * checks: requests go through unchanged, and a check is solved by the user in the real WebView
 * (cookies are shared with it through NetworkHelper's cookie jar).
 */
class CloudflareInterceptor : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response = chain.proceed(chain.request())
}
