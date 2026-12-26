package eu.kanade.tachiyomi

import android.app.Application
import android.os.Build
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.get

/** Read by some extensions (extensions-lib API): the app's own version. */
@Suppress("UNUSED")
object AppInfo {
    private val info by lazy {
        val app = Injekt.get<Application>()
        app.packageManager.getPackageInfo(app.packageName, 0)
    }

    fun getVersionCode(): Int =
        if (Build.VERSION.SDK_INT >= 28) info.longVersionCode.toInt() else @Suppress("DEPRECATION") info.versionCode

    fun getVersionName(): String = info.versionName ?: "0"

    fun getSupportedImageMimeTypes(): List<String> =
        listOf("image/avif", "image/gif", "image/heif", "image/jpeg", "image/jxl", "image/png", "image/webp")
}
