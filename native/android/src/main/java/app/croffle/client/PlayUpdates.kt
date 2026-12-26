package app.croffle.client

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.widget.Toast
import com.google.android.gms.tasks.Task
import com.google.android.play.core.appupdate.AppUpdateInfo
import com.google.android.play.core.appupdate.AppUpdateManagerFactory
import com.google.android.play.core.appupdate.AppUpdateOptions
import com.google.android.play.core.install.model.AppUpdateType
import com.google.android.play.core.install.model.UpdateAvailability

/** A foreground check alone can only resume an update the user already started. */
internal class UpdateOffer {
    enum class Action { START, RESUME, LISTING }

    private var pending = false
    var handled = false
        private set

    fun request() {
        if (!handled) pending = true
    }

    fun pause() {
        // An engine offer survives a pause while waiting for Play, not after presentation.
        handled = false
    }

    fun close() {
        pending = false
        handled = true
    }

    fun decide(availability: Int?, immediate: Boolean): Action? {
        if (handled) return null
        val action = when {
            availability == UpdateAvailability.DEVELOPER_TRIGGERED_UPDATE_IN_PROGRESS -> Action.RESUME
            !pending -> return null
            availability == UpdateAvailability.UPDATE_AVAILABLE && immediate -> Action.START
            else -> Action.LISTING
        }
        close()
        return action
    }
}

/** Main-thread only. PluginManager can outlive the activity that created this plugin. */
internal class PlayUpdates(context: Context, private val main: Handler) {
    private val manager by lazy { AppUpdateManagerFactory.create(context) }
    private val options = AppUpdateOptions.newBuilder(AppUpdateType.IMMEDIATE).build()
    private val offer = UpdateOffer()
    private var host: Activity? = null
    private var checking: Task<AppUpdateInfo>? = null
    private val timeout = Runnable { checked(null) }
    private var flow: Task<Int>? = null
    private var dialog: AlertDialog? = null

    fun offer() {
        if (flow != null || dialog != null) return
        offer.request()
        checkPlay()
    }

    fun resume(activity: Activity) {
        host = activity
        checkPlay()
    }

    fun pause() {
        host = null
        checking = null
        main.removeCallbacks(timeout)
        offer.pause()
    }

    fun destroy() {
        pause()
        flow = null
        dialog?.dismiss()
        dialog = null
    }

    private fun checkPlay() {
        if (host == null || checking != null || dialog != null || offer.handled) return
        try {
            val task = manager.appUpdateInfo
            checking = task
            main.postDelayed(timeout, 10_000)
            task.addOnCompleteListener {
                if (checking === it) checked(if (it.isSuccessful) it.result else null)
            }
        } catch (_: SecurityException) {
            checked(null)
        }
    }

    private fun checked(info: AppUpdateInfo?) {
        checking = null
        main.removeCallbacks(timeout)
        val activity = host ?: return
        if (activity.isFinishing || activity.isDestroyed) return
        val action = offer.decide(info?.updateAvailability(), info?.isUpdateTypeAllowed(options) == true)
            ?: return
        if (action == UpdateOffer.Action.LISTING) return showListing()

        // The Task API works even if the plugin first loads after onResume, too late
        // to register an activity result launcher. Never reuse a consumed AppUpdateInfo.
        val task = try {
            manager.startUpdateFlow(checkNotNull(info), activity, options)
        } catch (_: ActivityNotFoundException) {
            null
        } catch (_: SecurityException) {
            null
        }
        flow = task
        if (task == null) {
            if (action == UpdateOffer.Action.START) showListing()
            return
        }
        task.addOnCompleteListener {
            if (flow !== it) return@addOnCompleteListener
            flow = null
            // Returning from Play can race the resume check. A displayed flow's
            // result (including RESULT_CANCELED) must never trigger another prompt.
            offer.close()
            if (!it.isSuccessful && !it.isCanceled && action == UpdateOffer.Action.START) showListing()
        }
    }

    private fun showListing() {
        val activity = host ?: return
        if (activity.isFinishing || activity.isDestroyed) return
        dialog = AlertDialog.Builder(activity)
            .setTitle("Update Croffle?")
            .setMessage("Your server needs a newer version of Croffle. Check Google Play for an update.")
            .setNegativeButton("Not now", null)
            .setPositiveButton("Open Google Play") { _, _ ->
                if (host === activity) openListing(activity)
            }
            .setOnDismissListener { if (dialog === it) dialog = null }
            .show()
    }

    private fun openListing(activity: Activity) {
        val listing = Uri.parse("https://play.google.com/store/apps/details?id=app.croffle.client")
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, listing))
            return
        } catch (_: ActivityNotFoundException) {
            // Neither Play nor a browser is installed.
        } catch (_: SecurityException) {
            // Opening external links is restricted.
        }
        Toast.makeText(activity, "Couldn’t open Google Play.", Toast.LENGTH_SHORT).show()
    }
}
