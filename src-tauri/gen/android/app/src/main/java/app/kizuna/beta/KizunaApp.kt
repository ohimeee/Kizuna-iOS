package app.kizuna.beta

import android.app.ActivityManager
import android.app.ActivityManager.RunningAppProcessInfo
import android.app.Application

/** Opened by the user: the Rust core starts loading while Android is still setting up the screen.
 *  Background work (library updates, backups, the widget) starts the process too and loads it itself.
 *  (Loading the web engine from here as well was slower: the two held each other up.) */
class KizunaApp : Application() {
  override fun onCreate() {
    super.onCreate()
    val me = RunningAppProcessInfo().also(ActivityManager::getMyMemoryState)
    if (me.importance == RunningAppProcessInfo.IMPORTANCE_FOREGROUND) KizunaNative.startForScreen(this)
  }
}
