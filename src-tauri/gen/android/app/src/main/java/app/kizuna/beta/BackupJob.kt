package app.kizuna.beta

import android.Manifest
import android.annotation.SuppressLint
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
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Automatic backups while the app is closed (More -> Data and storage -> Automatic backups): the
 * same Rust code as the in-app check (commands::auto_backup over JNI, android_bg.rs). Quiet when it
 * works, as in Mihon; a failure posts a notification that opens the backup settings.
 *
 * Runs about every half interval: the Rust side only makes a backup when the newest one is a full
 * interval old, so a run that comes a little early doesn't push the next backup a whole period out.
 */
class BackupJob : JobService() {
    @Volatile private var running: Thread? = null

    override fun onStartJob(params: JobParameters): Boolean {
        if (running != null) return false
        running = thread(name = "auto-backup") {
            try {
                run(applicationContext)
            } catch (e: Throwable) {
                Log.e(TAG, "backup crashed", e)
                notifyFailed(applicationContext, e.message ?: e.javaClass.simpleName)
            }
            running = null
            jobFinished(params, false)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean = true

    companion object {
        private const val TAG = "KizunaBackup"
        private const val CHANNEL = "backups"
        private const val FAILED_ID = 3
        private const val PERIODIC_JOB = 1003

        private external fun nativeBackup(dataDir: String, cacheDir: String): String

        private fun run(ctx: Context) {
            KizunaNative.init(ctx)
            val res = JSONObject(nativeBackup(ctx.dataDir.absolutePath, ctx.cacheDir.absolutePath))
            if (res.has("error")) {
                Log.w(TAG, "backup failed: ${res.getString("error")}")
                notifyFailed(ctx, res.getString("error"))
            } else {
                Log.i(TAG, "backup: ${if (res.isNull("name")) "not due" else res.getString("name")}")
                ctx.getSystemService(NotificationManager::class.java).cancel(FAILED_ID)
            }
        }

        fun createChannel(context: Context) {
            context.getSystemService(NotificationManager::class.java)
                .createNotificationChannel(NotificationChannel(CHANNEL, "Backups", NotificationManager.IMPORTANCE_DEFAULT))
        }

        /** Opens More -> Data and storage when tapped. */
        @SuppressLint("MissingPermission")
        @JvmStatic
        fun notifyFailed(ctx: Context, reason: String) {
            if (Build.VERSION.SDK_INT >= 33 &&
                ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) return
            createChannel(ctx)
            val open = PendingIntent.getActivity(
                ctx, FAILED_ID,
                Intent(ctx, MainActivity::class.java)
                    .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                    .putExtra(LibraryUpdateJob.EXTRA_ROUTE, "/more?section=data"),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            ctx.getSystemService(NotificationManager::class.java).notify(
                FAILED_ID,
                NotificationCompat.Builder(ctx, CHANNEL)
                    .setSmallIcon(R.drawable.ic_stat_kizuna)
                    .setContentTitle("Automatic backup failed")
                    .setContentText(reason)
                    .setStyle(NotificationCompat.BigTextStyle().bigText(reason))
                    .setContentIntent(open)
                    .setAutoCancel(true)
                    .build(),
            )
        }

        private const val RESTORE_ID = 4

        /** Called from Rust when a restore finishes (commands::backup_import). Only while the app
         *  isn't in front: in front, the restore dialog shows the result. Tap = open Kizuna. */
        @SuppressLint("MissingPermission")
        @JvmStatic
        fun notifyRestore(title: String, text: String) {
            if (MainActivity.resumed) return
            val ctx = LibraryUpdateJob.appContext ?: return
            if (Build.VERSION.SDK_INT >= 33 &&
                ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) return
            createChannel(ctx)
            val open = PendingIntent.getActivity(
                ctx, RESTORE_ID,
                Intent(ctx, MainActivity::class.java).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            ctx.getSystemService(NotificationManager::class.java).notify(
                RESTORE_ID,
                NotificationCompat.Builder(ctx, CHANNEL)
                    .setSmallIcon(R.drawable.ic_stat_kizuna)
                    .setContentTitle(title)
                    .setContentText(text)
                    .setStyle(NotificationCompat.BigTextStyle().bigText(text))
                    .setContentIntent(open)
                    .setAutoCancel(true)
                    .build(),
            )
        }

        /** Called from Rust (backup_schedule): about every `hours / 2`, or off with 0. */
        @JvmStatic
        fun schedulePeriodic(hours: Int) {
            val ctx = LibraryUpdateJob.appContext ?: return
            val js = ctx.getSystemService(JobScheduler::class.java)
            if (hours <= 0) {
                js.cancel(PERIODIC_JOB)
                return
            }
            val period = TimeUnit.HOURS.toMillis(hours.toLong()) / 2
            // Rescheduling an unchanged job would restart its period: keep it as it is.
            @Suppress("DEPRECATION")
            if (js.getPendingJob(PERIODIC_JOB)?.intervalMillis == period) return
            js.schedule(
                JobInfo.Builder(PERIODIC_JOB, ComponentName(ctx, BackupJob::class.java))
                    .setPeriodic(period, TimeUnit.MINUTES.toMillis(30))
                    .setRequiresBatteryNotLow(true)
                    .setRequiresStorageNotLow(true)
                    .setPersisted(true)
                    .build(),
            )
            Log.i(TAG, "automatic backups checked every ${hours / 2.0}h")
        }
    }
}
