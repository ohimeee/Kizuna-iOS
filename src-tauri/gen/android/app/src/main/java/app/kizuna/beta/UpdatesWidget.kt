package app.kizuna.beta

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.os.Build
import android.util.Log
import android.widget.RemoteViews
import android.widget.RemoteViewsService
import org.json.JSONObject
import java.io.File
import kotlin.concurrent.thread

/**
 * Home-screen widget: covers of library titles with unread chapters from recent updates (Mihon's
 * updates grid). Tapping a cover opens the title. The list comes from a snapshot Rust writes
 * (src-tauri/src/widget.rs: <data dir>/widget/updates.json + cover JPEGs) whenever it changes; Rust
 * then calls [redraw]. Plain RemoteViews (no Glance), so it needs no Compose.
 */
class UpdatesWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    draw(context, manager, ids)
    // Placed for the first time, or after a reboot: bring the snapshot up to date. Rust redraws
    // when it's done. Off the main thread: covers may need fetching.
    val app = context.applicationContext
    thread(name = "widget-refresh") {
      try {
        KizunaNative.init(app)
        nativeRefresh(app.dataDir.absolutePath, app.cacheDir.absolutePath)
      } catch (e: Throwable) {
        Log.e(TAG, "refresh failed", e)
      }
    }
  }

  companion object {
    private const val TAG = "KizunaWidget"

    private external fun nativeRefresh(dataDir: String, cacheDir: String)

    private fun ids(ctx: Context): IntArray =
      AppWidgetManager.getInstance(ctx).getAppWidgetIds(ComponentName(ctx, UpdatesWidget::class.java))

    /** Rust: how many of these widgets are on the home screen (no snapshot work without one). */
    @JvmStatic
    fun count(): Int = LibraryUpdateJob.appContext?.let { ids(it).size } ?: 0

    /** Rust: the snapshot changed. */
    @JvmStatic
    fun redraw() {
      val ctx = LibraryUpdateJob.appContext ?: return
      val manager = AppWidgetManager.getInstance(ctx)
      val ids = ids(ctx)
      if (ids.isEmpty()) return
      draw(ctx, manager, ids)
      if (Build.VERSION.SDK_INT < 31) {
        @Suppress("DEPRECATION")
        manager.notifyAppWidgetViewDataChanged(ids, R.id.widget_grid)
      }
    }

    private fun emptyText(snap: JSONObject?) = when {
      snap == null -> "Loading…"
      snap.optBoolean("locked") -> "Unlock Kizuna to see updates"
      else -> "No recent updates"
    }

    fun snapshot(ctx: Context): JSONObject? =
      try {
        File(ctx.dataDir, "widget/updates.json").takeIf { it.isFile }?.readText()?.let(::JSONObject)
      } catch (e: Exception) {
        null
      }

    data class Item(val id: Long, val title: String, val cover: File?)

    /** The snapshot's titles (none while app lock is on). */
    fun items(ctx: Context, snap: JSONObject?): List<Item> {
      val list = snap?.optJSONArray("items") ?: return emptyList()
      if (snap.optBoolean("locked")) return emptyList()
      val dir = File(ctx.dataDir, "widget")
      return (0 until list.length()).map {
        val o = list.getJSONObject(it)
        val cover = o.optString("cover").takeIf { c -> c.isNotEmpty() && c != "null" && !c.contains('/') }
        Item(o.getLong("id"), o.optString("title"), cover?.let { c -> File(dir, c) })
      }
    }

    fun coverView(ctx: Context, item: Item): RemoteViews {
      val views = RemoteViews(ctx.packageName, R.layout.widget_cover)
      val bitmap = item.cover?.takeIf { it.isFile }?.let { BitmapFactory.decodeFile(it.absolutePath) }
      if (bitmap != null) views.setImageViewBitmap(R.id.widget_cover, bitmap)
      else views.setImageViewResource(R.id.widget_cover, R.drawable.widget_cover_missing)
      views.setContentDescription(R.id.widget_cover, item.title)
      views.setOnClickFillInIntent(R.id.widget_cover, Intent().putExtra(LibraryUpdateJob.EXTRA_ROUTE, "/novel/${item.id}"))
      return views
    }

    private fun draw(ctx: Context, manager: AppWidgetManager, ids: IntArray) {
      val snap = snapshot(ctx)
      val empty = emptyText(snap)
      // Android 12+: the covers go along with the widget itself. (With the service-backed list,
      // Android 15+ converts it to such a list in the app and kept old covers in some slots.)
      val collection = if (Build.VERSION.SDK_INT >= 31) {
        val b = RemoteViews.RemoteCollectionItems.Builder().setViewTypeCount(1)
        items(ctx, snap).forEach { b.addItem(it.id, coverView(ctx, it)) }
        b.build()
      } else null
      for (id in ids) {
        val views = RemoteViews(ctx.packageName, R.layout.widget_updates)
        if (collection != null && Build.VERSION.SDK_INT >= 31) {
          views.setRemoteAdapter(R.id.widget_grid, collection)
        } else {
          @Suppress("DEPRECATION")
          views.setRemoteAdapter(
            R.id.widget_grid,
            Intent(ctx, UpdatesWidgetService::class.java).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id),
          )
        }
        views.setEmptyView(R.id.widget_grid, R.id.widget_empty)
        views.setTextViewText(R.id.widget_empty, empty)
        // Each cover fills in its own route (coverView); the template must be mutable for that.
        val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        views.setPendingIntentTemplate(
          R.id.widget_grid,
          PendingIntent.getActivity(ctx, 10, openApp(ctx), PendingIntent.FLAG_UPDATE_CURRENT or mutable),
        )
        // The message (empty, locked) opens the Updates screen.
        views.setOnClickPendingIntent(
          R.id.widget_empty,
          PendingIntent.getActivity(
            ctx, 11, openApp(ctx).putExtra(LibraryUpdateJob.EXTRA_ROUTE, "/updates"),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
          ),
        )
        manager.updateAppWidget(id, views)
      }
    }

    private fun openApp(ctx: Context) =
      Intent(ctx, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
  }
}

/** The widget's cover grid on Android 8-11 (newer Android gets the covers with the widget). */
class UpdatesWidgetService : RemoteViewsService() {
  override fun onGetViewFactory(intent: Intent): RemoteViewsFactory = Factory(applicationContext)

  private class Factory(private val ctx: Context) : RemoteViewsFactory {
    private var items: List<UpdatesWidget.Companion.Item> = emptyList()

    override fun onCreate() {}

    override fun onDataSetChanged() {
      items = UpdatesWidget.items(ctx, UpdatesWidget.snapshot(ctx))
    }

    override fun onDestroy() {}

    override fun getCount() = items.size

    override fun getViewAt(position: Int): RemoteViews =
      items.getOrNull(position)?.let { UpdatesWidget.coverView(ctx, it) } ?: blank()

    override fun getLoadingView(): RemoteViews = blank()

    private fun blank() = RemoteViews(ctx.packageName, R.layout.widget_cover)

    override fun getViewTypeCount() = 1

    override fun getItemId(position: Int) = items.getOrNull(position)?.id ?: position.toLong()

    override fun hasStableIds() = true
  }
}
