package app.croffle.client

import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

/** The gateway must send data-only messages: Android displays notification payloads itself. */
class CroffleMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        CrofflePlugin.tokenChanged()
    }

    override fun onMessageReceived(message: RemoteMessage) {
        if (message.notification != null) return
        val data = message.data
        when (data["kind"]) {
            // A challenge is silent and expected even with the app in front.
            "registration", null -> CrofflePlugin.registration(data)
            "reply_finished", "answer_needed" -> if (!CrofflePlugin.foreground) {
                accessStore { Alerts.receive(applicationContext, data) }
            }
        }
    }
}
