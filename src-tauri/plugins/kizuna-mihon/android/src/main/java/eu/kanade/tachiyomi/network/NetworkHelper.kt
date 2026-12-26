package eu.kanade.tachiyomi.network

import android.content.Context
import android.webkit.WebSettings
import eu.kanade.tachiyomi.network.interceptor.CloudflareInterceptor
import eu.kanade.tachiyomi.network.interceptor.UncaughtExceptionInterceptor
import eu.kanade.tachiyomi.network.interceptor.UserAgentInterceptor
import okhttp3.Cache
import okhttp3.Cookie
import okhttp3.CookieJar
import okhttp3.HttpUrl
import okhttp3.Dns
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.dnsoverhttps.DnsOverHttps
import java.net.InetAddress
import java.io.File
import java.util.concurrent.TimeUnit

/**
 * What Mihon extensions get from `Injekt.get<NetworkHelper>()`. Same public surface as Mihon's
 * (client, cloudflareClient, defaultUserAgentProvider). Its CloudflareInterceptor is a pass-through:
 * like the desktop host, Cloudflare pages go through the real WebView where the user solves any check.
 */
class NetworkHelper(context: Context) {

    val cookieJar: CookieJar = WebViewCookieJar()

    private val userAgent: String = WebSettings.getDefaultUserAgent(context)

    val client: OkHttpClient = OkHttpClient.Builder()
        .cookieJar(cookieJar)
        .dns(KizunaDns(File(context.dataDir, "doh")))
        .connectTimeout(30, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .callTimeout(2, TimeUnit.MINUTES)
        .cache(Cache(File(context.cacheDir, "network_cache"), 5L * 1024 * 1024))
        .addInterceptor(UncaughtExceptionInterceptor())
        .addInterceptor(UserAgentInterceptor(::defaultUserAgentProvider))
        .addInterceptor(CloudflareInterceptor())
        .build()

    @Deprecated("The regular client handles Cloudflare by default")
    @Suppress("UNUSED")
    val cloudflareClient: OkHttpClient get() = client

    fun defaultUserAgentProvider() = userAgent
}

/**
 * DNS over HTTPS when the user picked a provider (More -> Settings -> Browse), else the system's DNS.
 * The Rust side (src-tauri/src/doh.rs) writes the choice to `<data dir>/doh`; it's read again
 * whenever the file changes, so a new choice applies without a restart. Same providers as Rust.
 */
private class KizunaDns(private val file: File) : Dns {
    private val bootstrap = OkHttpClient.Builder().connectTimeout(8, TimeUnit.SECONDS).readTimeout(10, TimeUnit.SECONDS).build()
    @Volatile private var stamp = -1L
    @Volatile private var doh: Dns? = null

    private fun current(): Dns? {
        val m = if (file.isFile) file.lastModified() else 0L
        if (m != stamp) {
            stamp = m
            val id = runCatching { file.readText().trim() }.getOrDefault("")
            doh = when (id) {
                "cloudflare" -> build("https://cloudflare-dns.com/dns-query", "1.1.1.1", "1.0.0.1")
                "google" -> build("https://dns.google/dns-query", "8.8.8.8", "8.8.4.4")
                "adguard" -> build("https://dns-unfiltered.adguard.com/dns-query", "94.140.14.140", "94.140.14.141")
                else -> null
            }
        }
        return doh
    }

    private fun build(url: String, vararg ips: String): Dns = DnsOverHttps.Builder()
        .client(bootstrap)
        .url(url.toHttpUrl())
        .bootstrapDnsHosts(ips.map { InetAddress.getByName(it) })
        .build()

    override fun lookup(hostname: String): List<InetAddress> {
        val d = current() ?: return Dns.SYSTEM.lookup(hostname)
        return try {
            d.lookup(hostname)
        } catch (e: java.net.UnknownHostException) {
            // The provider unreachable (a network that blocks DoH): the system's answer beats none.
            runCatching { Dns.SYSTEM.lookup(hostname) }.getOrElse { throw e }
        }
    }
}

/** Shares cookies with the app's WebView (so a check solved there carries over). */
private class WebViewCookieJar : CookieJar {
    private val manager = android.webkit.CookieManager.getInstance()

    override fun saveFromResponse(url: HttpUrl, cookies: List<Cookie>) {
        val u = url.toString()
        cookies.forEach { manager.setCookie(u, it.toString()) }
    }

    override fun loadForRequest(url: HttpUrl): List<Cookie> {
        val raw = manager.getCookie(url.toString()) ?: return emptyList()
        return raw.split(";").mapNotNull { Cookie.parse(url, it.trim()) }
    }
}
