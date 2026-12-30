package app.croffle.client

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import org.json.JSONObject

/** Called on workers by the Firebase service and the native plugin. Use the
 * storage lock across read/modify/write and posting, so clearing the key also
 * retires in-flight previews. Only the latest plain tap waits for the page. */
internal object Alerts {
    private const val LEGACY_CHANNEL = "messages"
    private const val CHANNEL = "alerts"
    private const val UNREAD = "unread"
    private const val PREVIEW = "preview"
    private const val OPEN = "app.croffle.client.OPEN."
    private const val TICKET = "app.croffle.client.ticket"
    private var pending: JSONObject? = null

    private fun manager(context: Context) =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    /** For a changed system language. Creating a channel again with its own
     * values only renames it; what the user chose for it stays. */
    private fun rename(manager: NotificationManager, channel: NotificationChannel, name: String) {
        if (Build.VERSION.SDK_INT < 26 || channel.name.toString() == name) return
        channel.name = name
        manager.createNotificationChannel(channel)
    }

    fun ensureChannel(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < 26) return true
        val manager = manager(context)
        val name = context.getString(R.string.croffle_alerts_channel)
        val existing = manager.getNotificationChannel(CHANNEL)
        if (existing != null) {
            rename(manager, existing, name)
            return existing.importance != NotificationManager.IMPORTANCE_NONE
        }
        // Android won't change showBadge on an existing channel. Keep old
        // alerts and their taps intact, and carry forward mute/sound choices.
        val old = manager.getNotificationChannel(LEGACY_CHANNEL)
        if (old?.importance == NotificationManager.IMPORTANCE_NONE) return false
        val alerts = NotificationChannel(
            CHANNEL, name, old?.importance ?: NotificationManager.IMPORTANCE_HIGH
        )
        if (old != null) {
            alerts.setSound(old.sound, old.audioAttributes)
            alerts.vibrationPattern = old.vibrationPattern
            alerts.enableVibration(old.shouldVibrate())
            alerts.lightColor = old.lightColor
            alerts.enableLights(old.shouldShowLights())
        }
        alerts.setShowBadge(false)
        manager.createNotificationChannel(alerts)
        return true
    }

    private fun registration(context: Context): Registration? {
        val record = Secrets.read(context, "notifications") ?: return null
        val active = Registration.active(record, System.currentTimeMillis() / 1000) ?: return null
        if (Secrets.read(context, "device:${active.origin}") == null) return null
        return active
    }

    fun previewKey(context: Context, origin: String, binding: String): String = synchronized(Secrets) {
        val saved = Secrets.read(context, PREVIEW)?.let { Preview.restore(it) }
        if (saved != null && saved.matches(origin, binding)) return@synchronized saved.key
        if (saved != null) clear(context)
        val preview = Preview.create(origin, binding)
        Secrets.write(context, PREVIEW, preview.encode())
        preview.key
    }

    fun clear(context: Context) {
        synchronized(Secrets) {
            pending = null
            val manager = manager(context)
            try {
                Secrets.write(context, PREVIEW, null)
            } finally {
                manager.cancel(UNREAD, 1)
            }
            for (notice in manager.activeNotifications) {
                if (notice.tag?.startsWith(OPEN) == true) manager.cancel(notice.tag, notice.id)
            }
        }
    }

    private fun current(context: Context, active: Registration): Preview? {
        if (active.binding == null) return null
        val saved = Secrets.read(context, PREVIEW) ?: return null
        return Preview.restore(saved).takeIf { it.matches(active.origin, active.binding) }
    }

    /** Android 8+ launchers derive badges from active notifications. Keep a
     * single silent count, independent of the alerts and their tap tickets. */
    fun setUnreadCount(context: Context, count: Long) {
        if (Build.VERSION.SDK_INT < 26) return
        val manager = manager(context)
        synchronized(Secrets) {
            if (count == 0L || !manager.areNotificationsEnabled() ||
                registration(context) == null || !ensureChannel(context)
            ) {
                manager.cancel(UNREAD, 1)
                return
            }
            postUnread(context, manager, count)
        }
    }

    private fun postUnread(context: Context, manager: NotificationManager, count: Long) {
        if (Build.VERSION.SDK_INT < 26) return
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        val name = context.getString(R.string.croffle_unread_channel)
        var channel = manager.getNotificationChannel(UNREAD)
        if (channel != null) {
            rename(manager, channel, name)
        } else {
            val unread = NotificationChannel(UNREAD, name, NotificationManager.IMPORTANCE_LOW)
            unread.setShowBadge(manager.getNotificationChannel(LEGACY_CHANNEL)?.canShowBadge() != false)
            unread.setSound(null, null)
            unread.enableVibration(false)
            manager.createNotificationChannel(unread)
            channel = manager.getNotificationChannel(UNREAD)
        }
        if (channel == null || !channel.canShowBadge() || channel.importance == NotificationManager.IMPORTANCE_NONE) {
            manager.cancel(UNREAD, 1)
            return
        }
        val open = Intent(context, MainActivity::class.java).setAction(Intent.ACTION_MAIN)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val click = PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE)
        val number = count.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
        val summary = NotificationCompat.Builder(context, UNREAD)
            .setSmallIcon(R.drawable.croffle_mark)
            .setContentTitle(
                if (number == 1) context.getString(R.string.croffle_unread_one)
                else context.getString(R.string.croffle_unread_many, number)
            )
            .setNumber(number)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setContentIntent(click)
            .setAutoCancel(true)
            .setShowWhen(false)
            .setLocalOnly(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .build()
        manager.notify(UNREAD, 1, summary)
    }

    fun receive(context: Context, data: Map<String, String>) {
        val notice = Notice.parse(data) ?: return
        val manager = manager(context)
        if (!manager.areNotificationsEnabled()) return
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        synchronized(Secrets) {
            if (CrofflePlugin.foreground) return
            val active = registration(context) ?: return
            if (!ensureChannel(context)) return
            // No URL, text, key or destination in the intent.
            val tag = OPEN + notice.id
            val intent = Intent(context, MainActivity::class.java).setAction(tag)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            // An unreadable or unauthenticated preview gets generic text
            // but no route or count. A duplicate keeps the original alert.
            val alert = accessStore {
                val preview = current(context, active) ?: return@accessStore null
                if (!preview.remember(notice.id)) return
                val opened = notice.open(preview.binding, preview.key) ?: return@accessStore null
                val ticket = preview.issue(opened.session)
                Secrets.write(context, PREVIEW, preview.encode())
                intent.putExtra(TICKET, ticket)
                opened
            }
            val click = PendingIntent.getActivity(context, 0, intent,
                PendingIntent.FLAG_CANCEL_CURRENT or PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_ONE_SHOT)
            val inbox = alert?.session == "inbox"
            val body = alert?.body
                ?: context.getString(if (inbox) R.string.croffle_review_inbox else notice.genericBody)
            val notification = NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.croffle_mark)
                .setContentTitle(alert?.title ?: "Croffle")
                .setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body))
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setContentIntent(click)
                .setAllowSystemGeneratedContextualActions(!inbox)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .build()
            manager.notify(tag, 1, notification)
            if (Build.VERSION.SDK_INT >= 26 && alert?.reply == true && !CrofflePlugin.foreground) {
                // The OS keeps the estimate through process death. Dismissing
                // it drops the estimate; the next page total always replaces it.
                val previous = manager.activeNotifications.firstOrNull { it.tag == UNREAD }
                postUnread(context, manager, (previous?.notification?.number ?: 0) + 1L)
            }
        }
    }

    /** MainActivity is exported. Extras are untrusted: consume a random ticket
     * against the current authenticated record, even after a cold start. */
    fun acceptTap(context: Context, intent: Intent): Boolean {
        if (intent.action?.startsWith(OPEN) != true) return false
        val ticket = intent.getStringExtra(TICKET) ?: return false
        if (ticket.length != 32) return false
        synchronized(Secrets) {
            val active = registration(context) ?: return false
            val preview = current(context, active) ?: return false
            val target = preview.consume(ticket) ?: return false
            Secrets.write(context, PREVIEW, preview.encode())
            pending = target
            return true
        }
    }

    fun takeOpen(): JSONObject? = synchronized(Secrets) { pending.also { pending = null } }
}
