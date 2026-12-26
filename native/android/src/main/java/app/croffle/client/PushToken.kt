package app.croffle.client

import android.Manifest
import android.app.NotificationManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.PluginManager
import com.google.android.gms.tasks.Task
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import org.json.JSONObject

/** Main-thread only. Auto-init stays off, including after a successful registration. */
internal class PushToken(private val context: Context, private val main: Handler) {
    private var pending: Invoke? = null
    private val timeout = Runnable { cancel() }
    private var fetching: Task<String>? = null
    private var deleting: Task<Void>? = null

    fun request(invoke: Invoke, ask: Boolean, foreground: Boolean) {
        if (pending != null || FirebaseApp.getApps(context).isEmpty()) {
            return invoke.reject("unavailable")
        }
        pending = invoke
        try {
            if (ask && Build.VERSION.SDK_INT >= 33 && !permitted()) {
                if (!foreground) return cancel()
                // The OS prompt can outlive the requesting page. The callback only acts
                // on a still-pending request, and rechecks the actual permission.
                PluginManager.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS)) {
                    if (pending === invoke) fetch(invoke)
                }
            } else {
                fetch(invoke)
            }
        } catch (_: IllegalStateException) {
            // No activity available to present a permission prompt.
            cancel()
        } catch (_: SecurityException) {
            cancel()
        }
    }

    private fun permitted(): Boolean = Build.VERSION.SDK_INT < 33 ||
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun fetch(invoke: Invoke) {
        try {
            val manager = context.getSystemService(NotificationManager::class.java)
            if (!permitted() || manager?.areNotificationsEnabled() != true || !Alerts.ensureChannel(context)) {
                pending = null
                return invoke.resolve(JSObject().put("token", JSONObject.NULL))
            }
            main.postDelayed(timeout, 15_000)
            // A quick off/on must not publish the token that deleteToken is retiring.
            val retiring = deleting
            if (retiring != null) {
                retiring.addOnCompleteListener { if (pending === invoke) fetchAfterDelete(invoke) }
            } else {
                fetchAfterDelete(invoke)
            }
        } catch (_: SecurityException) {
            cancel()
        }
    }

    private fun fetchAfterDelete(invoke: Invoke) {
        try {
            val task = FirebaseMessaging.getInstance().token
            fetching = task
            task.addOnCompleteListener {
                if (fetching === task) fetching = null
                if (pending !== invoke) return@addOnCompleteListener
                main.removeCallbacks(timeout)
                pending = null
                if (it.isSuccessful && !it.result.isNullOrBlank()) {
                    invoke.resolve(JSObject().put("token", it.result))
                } else {
                    invoke.reject("unavailable")
                }
            }
        } catch (_: IllegalStateException) {
            cancel()
        } catch (_: SecurityException) {
            cancel()
        }
    }

    fun cancel() {
        main.removeCallbacks(timeout)
        val request = pending
        pending = null
        request?.reject("unavailable")
    }

    fun unregister() {
        cancel()
        if (deleting != null || FirebaseApp.getApps(context).isEmpty()) return
        // Deleting at Google is best effort. Do not hold up local disable or gateway
        // revocation if offline. A token request already in flight must finish first.
        val messaging = FirebaseMessaging.getInstance()
        val task = fetching?.continueWithTask { messaging.deleteToken() } ?: messaging.deleteToken()
        deleting = task
        task.addOnCompleteListener { deleting = null }
    }
}
