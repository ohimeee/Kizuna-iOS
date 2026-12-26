package app.kizuna.mihon

import android.app.Activity
import android.content.Intent
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import android.util.Log
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject

@InvokeArg
class CallArgs {
    lateinit var method: String
    /** JSON text of the params. */
    var params: String = "{}"
}

/**
 * The app's manga requests (src-tauri/src/manga/host.rs on Android), answered by Mihon extensions
 * running in this process. Requests run concurrently off the main thread.
 */
@TauriPlugin
class MihonPlugin(private val activity: Activity) : Plugin(activity) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    init {
        LocalSource.init(activity)
    }

    /** The system folder picker for the local source; resolves `{name}` (null when cancelled). */
    @Command
    fun pickLocalFolder(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(
            Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION,
        )
        LocalSource.tree()?.let { intent.putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI, it) }
        startActivityForResult(invoke, intent, "localFolderPicked")
    }

    @ActivityCallback
    private fun localFolderPicked(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            invoke.resolve(JSObject().apply { put("name", null) })
            return
        }
        try {
            activity.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            LocalSource.setTree(uri)
            invoke.resolve(JSObject().apply { put("name", LocalSource.folderName()) })
        } catch (e: Exception) {
            invoke.reject(describe(e))
        }
    }

    /** The system folder picker for the old app's folder (moving its downloads in); resolves `{uri}`. */
    @Command
    fun pickLegacyFolder(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(
            Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION,
        )
        startActivityForResult(invoke, intent, "legacyFolderPicked")
    }

    @ActivityCallback
    private fun legacyFolderPicked(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            invoke.resolve(JSObject().apply { put("uri", null) })
            return
        }
        try {
            activity.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            invoke.resolve(JSObject().apply { put("uri", uri.toString()) })
        } catch (e: Exception) {
            invoke.reject(describe(e))
        }
    }

    @Command
    fun call(invoke: Invoke) {
        val args = invoke.parseArgs(CallArgs::class.java)
        scope.launch {
            try {
                val params = Json.parseToJsonElement(args.params).jsonObject
                val result = handle(MihonExtensions.registry(activity), args.method, params)
                invoke.resolve(JSObject().apply { put("json", result.toString()) })
            } catch (e: Throwable) {
                Log.w(MihonExtensions.TAG, "${args.method} failed", e)
                invoke.reject(describe(e))
            }
        }
    }
}
