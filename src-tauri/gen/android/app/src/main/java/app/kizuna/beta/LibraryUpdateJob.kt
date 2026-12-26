package app.kizuna.beta

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Background library update, also while the app is closed: the same Rust code as the in-app update
 * (commands::update_library over JNI, android_bg.rs), then "Download new chapters". Shows progress,
 * then a notification listing the titles that got new chapters.
 *
 * A plain JobScheduler job rather than WorkManager: WorkManager may run work inside an already
 * running (cached) app process outside the job, and Android 16 cuts a cached app's network after a
 * few seconds, which broke downloads. A JobService run is always a job, with network for its length.
 */
class LibraryUpdateJob : JobService() {
    @Volatile private var running: Thread? = null

    override fun onStartJob(params: JobParameters): Boolean {
        if (running != null) return false
        running = thread(name = "library-update") {
            val ok = try {
                Updater(applicationContext).run()
            } catch (e: Throwable) {
                Log.e(TAG, "update crashed", e)
                false
            }
            running = null
            jobFinished(params, !ok)
        }
        return true
    }

    // Time limit or lost network: the Rust call can't be interrupted; ask to be retried.
    override fun onStopJob(params: JobParameters): Boolean = true

    /** One update run. `onProgress` is called from Rust. */
    class Updater(private val ctx: Context) {
        private val nm = ctx.getSystemService(NotificationManager::class.java)
        private var lastProgressAt = 0L

        fun run(): Boolean {
            createChannels(ctx)
            KizunaNative.init(ctx)
            notify(PROGRESS_ID, progressNotification("Starting…", 0, 0))
            val json = nativeUpdate(ctx.dataDir.absolutePath, ctx.cacheDir.absolutePath)
            nm.cancel(PROGRESS_ID)
            val res = JSONObject(json)
            if (res.has("error")) {
                Log.w(TAG, "update failed: ${res.getString("error")}")
                return false
            }
            val errors = res.optJSONArray("errors")
            Log.i(TAG, "checked ${res.optInt("checked")}, new ${res.optInt("newChapters")}, downloaded ${res.optInt("downloads")}, errors ${errors?.length() ?: 0}")
            errors?.let { for (i in 0 until minOf(it.length(), 10)) Log.w(TAG, "  ${it.getString(i)}") }
            val updated = res.optJSONArray("updated")
            if (updated != null && updated.length() > 0) notifyNewChapters(updated, res.optInt("downloads"), res.optBoolean("hideContent"))
            return true
        }

        /** Called from Rust before each title (phase 0) and each new chapter it downloads (phase 1). */
        @Suppress("unused")
        fun onProgress(phase: Int, done: Int, total: Int, text: String) {
            val now = System.currentTimeMillis()
            if (done < total && now - lastProgressAt < 400) return // Android drops rapid updates anyway
            lastProgressAt = now
            if (done >= total) return
            notify(PROGRESS_ID, progressNotification(text, done, total, downloading = phase == 1))
        }

        private fun progressNotification(text: String, done: Int, total: Int, downloading: Boolean = false) =
            NotificationCompat.Builder(ctx, CHANNEL_PROGRESS)
                .setSmallIcon(R.drawable.ic_stat_kizuna)
                .setContentTitle(
                    (if (downloading) "Downloading new chapters" else "Checking for new chapters") +
                        (if (total > 0) " (${done + 1}/$total)" else ""),
                )
                .setContentText(text)
                .setProgress(total, done, total == 0)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setSilent(true)
                .build()

        /** `hideContent` (More -> Hide notification content): counts only, no titles. */
        private fun notifyNewChapters(updated: JSONArray, downloaded: Int, hideContent: Boolean) {
            val titles = (0 until updated.length()).map { updated.getJSONObject(it) }
            val total = titles.sumOf { it.optInt("newChapters") }
            val style = NotificationCompat.InboxStyle()
            if (!hideContent) {
                titles.take(6).forEach { style.addLine("${it.optString("title")}: ${it.optInt("newChapters")} new") }
                if (titles.size > 6) style.setSummaryText("and ${titles.size - 6} more")
            }
            val open = PendingIntent.getActivity(
                ctx, 0,
                Intent(ctx, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP).putExtra(EXTRA_ROUTE, "/updates"),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            notify(
                RESULT_ID,
                NotificationCompat.Builder(ctx, CHANNEL_NEW)
                    .setSmallIcon(R.drawable.ic_stat_kizuna)
                    .setContentTitle(
                        (if (total == 1) "1 new chapter" else "$total new chapters") +
                            (if (downloaded > 0) " · $downloaded downloaded" else ""),
                    )
                    .setContentText(
                        if (hideContent) (if (titles.size == 1) "1 title updated" else "${titles.size} titles updated")
                        else titles.joinToString(", ") { it.optString("title") },
                    )
                    .apply { if (!hideContent) setStyle(style) }
                    .setContentIntent(open)
                    .setAutoCancel(true)
                    .build(),
            )
        }

        @SuppressLint("MissingPermission")
        private fun notify(id: Int, n: Notification) {
            if (Build.VERSION.SDK_INT >= 33 &&
                ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) return
            nm.notify(id, n)
        }

        private external fun nativeUpdate(dataDir: String, cacheDir: String): String
    }

    companion object {
        private const val TAG = "KizunaBg"
        private const val CHANNEL_PROGRESS = "library"
        private const val CHANNEL_NEW = "new_chapters"
        private const val PROGRESS_ID = 1
        private const val RESULT_ID = 2
        private const val PERIODIC_JOB = 1001
        private const val ONE_SHOT_JOB = 1002
        const val EXTRA_ROUTE = "kizuna_route"

        /** Set by KizunaNative.init: Rust schedules through the static method below. */
        @Volatile var appContext: Context? = null

        fun createChannels(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(NotificationChannel(CHANNEL_PROGRESS, "Library update progress", NotificationManager.IMPORTANCE_LOW))
            nm.createNotificationChannel(NotificationChannel(CHANNEL_NEW, "New chapters", NotificationManager.IMPORTANCE_DEFAULT))
        }

        private fun job(context: Context, id: Int) = JobInfo.Builder(id, ComponentName(context, LibraryUpdateJob::class.java))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)

        /** Rust (downloads, "Download only on Wi-Fi"): true on an unmetered network such as Wi-Fi. */
        @JvmStatic
        fun isUnmetered(): Boolean {
            val ctx = appContext ?: return true
            val cm = ctx.getSystemService(ConnectivityManager::class.java) ?: return true
            val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
            return caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
        }

        /**
         * Called from Rust (library_schedule_updates): every `hours`, or off with 0. `wifiOnly` waits
         * for an unmetered network, `charging` for the charger (More -> Library -> Only run when).
         */
        @JvmStatic
        fun schedulePeriodic(hours: Int, wifiOnly: Boolean, charging: Boolean) {
            val ctx = appContext ?: return
            val js = ctx.getSystemService(JobScheduler::class.java)
            if (hours <= 0) {
                js.cancel(PERIODIC_JOB)
                Log.i(TAG, "automatic updates off")
                return
            }
            val period = TimeUnit.HOURS.toMillis(hours.toLong())
            val network = if (wifiOnly) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY
            // Rescheduling an unchanged job would restart its period: keep it as it is.
            js.getPendingJob(PERIODIC_JOB)?.let {
                @Suppress("DEPRECATION")
                if (it.intervalMillis == period && it.networkType == network && it.isRequireCharging == charging) return
            }
            js.schedule(
                job(ctx, PERIODIC_JOB)
                    .setRequiredNetworkType(network)
                    .setRequiresCharging(charging)
                    .setPeriodic(period, TimeUnit.MINUTES.toMillis(30))
                    .setRequiresBatteryNotLow(true)
                    .setPersisted(true)
                    .build(),
            )
            Log.i(TAG, "automatic updates every ${hours}h (wifi only: $wifiOnly, charging: $charging)")
        }

        /** Debug (DebugHooks `bg_test`): one run after a delay. */
        fun schedule(context: Context, delaySeconds: Long) {
            context.getSystemService(JobScheduler::class.java).schedule(
                job(context, ONE_SHOT_JOB).setMinimumLatency(TimeUnit.SECONDS.toMillis(delaySeconds)).build(),
            )
            Log.i(TAG, "one run in ${delaySeconds}s")
        }
    }
}
