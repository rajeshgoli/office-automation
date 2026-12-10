package com.rajesh.home.background

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.rajesh.home.MainActivity
import com.rajesh.home.R
import com.rajesh.home.data.HouseAlert
import com.rajesh.home.data.NotifyCategory

/** Posts the house's alerts as notifications, one channel per category. */
class HomeNotifier(private val context: Context) {

    fun ensureChannels() {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        val channels = listOf(
            NotificationChannel(CHANNEL_DOOR, "Front door", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "The front door is left unlocked at night"
            },
            // Air and monitor alerts can come at any hour: they arrive quietly.
            NotificationChannel(CHANNEL_AIR, "Air quality", NotificationManager.IMPORTANCE_LOW).apply {
                description = "A room's air is very stale or dusty"
            },
            NotificationChannel(CHANNEL_MONITORS, "Air monitors", NotificationManager.IMPORTANCE_LOW).apply {
                description = "An air monitor needs charging or stopped reporting"
            },
            NotificationChannel(CHANNEL_POLLEN, "Pollen", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "A high pollen day"
            },
            NotificationChannel(CHANNEL_HEARTS, "Love", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Someone at home is thinking of you"
            },
        )
        manager.createNotificationChannels(channels)
    }

    fun canNotify(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED

    /** [roomNames] maps the heat pumps' names to this phone's own. */
    fun postAlert(alert: HouseAlert, roomNames: Map<String, String>) {
        val category = NotifyCategory.forKind(alert.kind) ?: return
        var title = alert.title
        for ((serverName, localName) in roomNames) {
            title = title.replace(serverName, localName)
        }
        val notification = NotificationCompat.Builder(context, channelFor(category))
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(alert.body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(alert.body))
            .setContentIntent(openApp())
            .setAutoCancel(true)
            .setCategory(
                if (category == NotifyCategory.Door) NotificationCompat.CATEGORY_ALARM
                else NotificationCompat.CATEGORY_STATUS,
            )
            .build()
        post(alert.id.hashCode(), notification)
    }

    fun postHearts() {
        val notification = NotificationCompat.Builder(context, CHANNEL_HEARTS)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("❤️")
            .setContentText("Someone at home is thinking of you. Open Home.")
            .setContentIntent(openApp())
            .setAutoCancel(true)
            .build()
        post(HEARTS_NOTIFICATION_ID, notification)
    }

    private fun post(id: Int, notification: android.app.Notification) {
        if (!canNotify()) return
        try {
            NotificationManagerCompat.from(context).notify(id, notification)
        } catch (_: SecurityException) {
            // Permission was revoked between the check and the post.
        }
    }

    private fun openApp(): PendingIntent = PendingIntent.getActivity(
        context,
        0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun channelFor(category: NotifyCategory): String = when (category) {
        NotifyCategory.Door -> CHANNEL_DOOR
        NotifyCategory.Air -> CHANNEL_AIR
        NotifyCategory.Monitors -> CHANNEL_MONITORS
        NotifyCategory.Pollen -> CHANNEL_POLLEN
    }

    private companion object {
        const val CHANNEL_DOOR = "door"
        const val CHANNEL_AIR = "air"
        const val CHANNEL_MONITORS = "monitors"
        const val CHANNEL_POLLEN = "pollen"
        const val CHANNEL_HEARTS = "hearts"
        const val HEARTS_NOTIFICATION_ID = 0x4ea47
    }
}
