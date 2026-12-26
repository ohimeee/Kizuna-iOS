package app.kizuna.beta

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Keeps the download queue running while Kizuna is in the background: a foreground service whose
 * only job is the "Downloading" notification, which keeps the process (and the Rust download
 * workers in src/downloads.rs) alive. Rust calls [update] whenever the queue's state changes.
 */
class DownloadService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_PAUSE) {
            KizunaNative.pauseDownloads()
            return START_NOT_STICKY
        }
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        try {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, latest ?: build(this, "Downloading", "", 0, 0, 0), type)
            running = true
        } catch (e: Exception) {
            Log.w(TAG, "couldn't start the download service: $e")
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** Android 15+: data-sync services get about 6 hours a day; then the queue waits for the app. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.i(TAG, "download service timed out")
        stopSelf()
    }

    override fun onDestroy() {
        running = false
        super.onDestroy()
    }

    companion object {
        private const val TAG = "KizunaDl"
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION_ID = 3
        private const val ACTION_PAUSE = "app.kizuna.beta.PAUSE_DOWNLOADS"

        @Volatile private var running = false
        @Volatile private var latest: Notification? = null

        fun createChannel(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Download progress", NotificationManager.IMPORTANCE_LOW))
        }

        private fun build(ctx: Context, title: String, text: String, done: Int, total: Int, left: Int): Notification {
            val open = PendingIntent.getActivity(
                ctx, 3,
                Intent(ctx, MainActivity::class.java)
                    .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                    .putExtra(LibraryUpdateJob.EXTRA_ROUTE, "/more/downloads"),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val pause = PendingIntent.getService(
                ctx, 4,
                Intent(ctx, DownloadService::class.java).setAction(ACTION_PAUSE),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            return NotificationCompat.Builder(ctx, CHANNEL)
                .setSmallIcon(R.drawable.ic_stat_kizuna)
                .setContentTitle(title)
                .setContentText(text)
                .setSubText(if (left > 0) "$left left" else null)
                .setProgress(total, done, total == 0)
                .setContentIntent(open)
                .addAction(0, "Pause", pause)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setSilent(true)
                .setCategory(NotificationCompat.CATEGORY_PROGRESS)
                .build()
        }

        /**
         * Called from Rust (downloads.rs): `show` while the queue is running, with the current
         * chapter (`title` / `text`, already blank when notification content is hidden), its page
         * progress (0/0 = unknown) and how many chapters are left. `show = false` stops the service.
         */
        @JvmStatic
        @SuppressLint("MissingPermission")
        fun update(show: Boolean, title: String, text: String, done: Int, total: Int, left: Int) {
            val ctx = LibraryUpdateJob.appContext ?: return
            if (!show) {
                latest = null
                if (running) ctx.stopService(Intent(ctx, DownloadService::class.java))
                return
            }
            val n = build(ctx, title, text, done, total, left)
            latest = n
            if (running) {
                val allowed = Build.VERSION.SDK_INT < 33 ||
                    ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
                if (allowed) ctx.getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, n)
                return
            }
            // Only allowed while the app is in the foreground (Android 12+), which is where a queue
            // starts; if it can't start, downloads still run while the app is open.
            try {
                ContextCompat.startForegroundService(ctx, Intent(ctx, DownloadService::class.java))
            } catch (e: Exception) {
                Log.w(TAG, "couldn't start the download service: $e")
            }
        }
    }
}
