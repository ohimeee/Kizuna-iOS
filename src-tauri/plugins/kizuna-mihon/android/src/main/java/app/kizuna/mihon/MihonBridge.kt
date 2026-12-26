package app.kizuna.mihon

import android.content.Context
import android.util.Log
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject

/**
 * The app's manga requests (src-tauri/src/manga/host.rs), called from Rust over JNI
 * (src-tauri/src/android_bg.rs). Works with or without a window, so the background library update
 * uses the same extensions as the UI. Replies `{"ok": result}` or `{"err": message}`, so no
 * exception crosses JNI.
 */
object MihonBridge {
    @Volatile private var context: Context? = null

    fun init(context: Context) {
        this.context = context.applicationContext
        LocalSource.init(context)
    }

    @JvmStatic
    fun call(method: String, params: String): String = try {
        val ctx = context ?: error("Manga extensions aren't set up yet")
        val t0 = System.nanoTime()
        val result = runBlocking { handle(MihonExtensions.registry(ctx), method, Json.parseToJsonElement(params).jsonObject) }
        // Page loading speed shows in logcat (adb logcat -s <TAG>): how long the source took.
        if (method == "image" || method == "imageUrl") {
            Log.i(MihonExtensions.TAG, "$method ${(System.nanoTime() - t0) / 1_000_000} ms")
        }
        buildJsonObject { put("ok", result) }.toString()
    } catch (e: Throwable) {
        Log.w(MihonExtensions.TAG, "$method failed", e)
        buildJsonObject { put("err", JsonPrimitive(describe(e))) }.toString()
    }
}
