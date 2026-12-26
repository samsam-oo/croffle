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
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.ProviderException
import org.json.JSONException
import org.json.JSONObject

/** Called on workers by the Firebase service and the native plugin. Use the
 * storage lock across read/modify/write and posting, so clearing the key also
 * retires in-flight previews. Only the latest plain tap waits for the page. */
internal object Alerts {
    private const val CHANNEL = "messages"
    private const val PREVIEW = "preview"
    private const val OPEN = "app.croffle.client.OPEN."
    private const val TICKET = "app.croffle.client.ticket"
    private var pending: JSONObject? = null

    private fun manager(context: Context) =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    fun ensureChannel(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < 26) return true
        val manager = manager(context)
        val existing = manager.getNotificationChannel(CHANNEL)
        if (existing != null) return existing.importance != NotificationManager.IMPORTANCE_NONE
        manager.createNotificationChannel(NotificationChannel(
            CHANNEL, "Replies and questions", NotificationManager.IMPORTANCE_HIGH
        ))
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
            Secrets.write(context, PREVIEW, null)
            val manager = manager(context)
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

    /** Failure to authenticate a preview or securely save its destination
     * leaves a generic notice. An unreadable registration never reaches here. */
    private fun prepare(context: Context, active: Registration, notice: Notice, intent: Intent): Notice.Alert? {
        try {
            val preview = current(context, active) ?: return null
            val alert = notice.open(preview.binding, preview.key) ?: return null
            val ticket = preview.issue(alert.session)
            Secrets.write(context, PREVIEW, preview.encode())
            intent.putExtra(TICKET, ticket)
            return alert
        } catch (_: IOException) {
            return null
        } catch (_: GeneralSecurityException) {
            return null
        } catch (_: ProviderException) {
            return null
        } catch (_: JSONException) {
            return null
        }
    }

    fun receive(context: Context, data: Map<String, String>) {
        val notice = Notice.parse(data) ?: return
        val manager = manager(context)
        if (!manager.areNotificationsEnabled()) return
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return
        synchronized(Secrets) {
            val active = registration(context) ?: return
            if (!ensureChannel(context)) return
            // No URL, text, key or destination in the intent. Distinct actions
            // keep alerts independent, replacing a redelivery of the same ID.
            val tag = OPEN + notice.id
            val intent = Intent(context, MainActivity::class.java).setAction(tag)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            val alert = prepare(context, active, notice, intent)
            val click = PendingIntent.getActivity(context, 0, intent,
                PendingIntent.FLAG_CANCEL_CURRENT or PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_ONE_SHOT)
            val body = alert?.body ?: notice.genericBody
            val notification = NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_notify_chat)
                .setContentTitle(alert?.title ?: "Croffle")
                .setContentText(body)
                .setStyle(NotificationCompat.BigTextStyle().bigText(body))
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setContentIntent(click)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .build()
            manager.notify(tag, 1, notification)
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
