package app.croffle.client

import android.app.Activity
import android.app.AlertDialog
import android.app.UiModeManager
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.BadParcelableException
import android.os.Handler
import android.os.Looper
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.IOException
import java.lang.ref.WeakReference
import java.security.GeneralSecurityException
import java.security.ProviderException
import java.util.concurrent.Executors
import org.json.JSONException
import org.json.JSONObject

/** Internal to the shell. The Rust plugin rejects page invokes before Tauri's mobile fallback. */
@TauriPlugin
class CrofflePlugin(activity: Activity) : Plugin(activity) {
    private val context = activity.applicationContext
    private val token = PushToken(context, main)
    private val updates = PlayUpdates(context, main)
    // Keep taps, reads, writes and clearing in IPC order, off the Android UI thread.
    private val storage = Executors.newSingleThreadExecutor()
    private var backCallback: OnBackPressedCallback? = null
    private var backNavigation: TabBackNavigation? = null

    override fun load(webView: WebView) {
        if (window?.get() === webView) return
        window = WeakReference(webView)
        val host = webView.context as AppCompatActivity
        // Wry otherwise injects its bridge asynchronously in onPageStarted. The app
        // could mistake itself for a browser and save a device key in web storage.
        if (webView !is RustWebView || !webView.isDocumentStartScriptEnabled) {
            webView.settings.javaScriptEnabled = false
            AlertDialog.Builder(host)
                .setMessage(R.string.croffle_webview_outdated)
                .setCancelable(false)
                .setPositiveButton(R.string.croffle_close) { _, _ -> host.finish() }
                .show()
            return
        }
        installBackNavigation(host, webView)
        surroundPage()
        // A plugin can load after onResume. Cold launches do not call onNewIntent.
        foreground = host.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        if (foreground) updates.resume(host)
        host.intent?.let(::onNewIntent)
    }

    override fun onResume(activity: AppCompatActivity) {
        foreground = true
        val view = window?.get() ?: return
        if (view.context === activity && view.settings.javaScriptEnabled) updates.resume(activity)
    }

    override fun onPause(activity: AppCompatActivity) {
        foreground = false
        backNavigation?.cancel()
        updates.pause()
    }

    override fun onDestroy(activity: AppCompatActivity) {
        if (window?.get()?.context !== activity) return
        foreground = false
        backNavigation?.cancel()
        backNavigation = null
        backCallback?.remove()
        backCallback = null
        window = null
        // PluginManager survives activity recreation and otherwise skips load()
        // on the next WebView, including its document-start check and launch tap.
        handle?.loaded = false
        updates.destroy()
        token.cancel()
        proofs.cancel()
    }

    /**
     * Tauri's AppPlugin otherwise sends every system Back to WebView.goBack(),
     * including an edge swipe on a tab. At a tab root Back leaves the app;
     * details and overlays keep the existing dispatcher and history behavior.
     */
    private fun installBackNavigation(host: AppCompatActivity, webView: WebView) {
        backNavigation?.cancel()
        backCallback?.remove()
        val callback = object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                backNavigation?.back()
            }
        }
        backNavigation = TabBackNavigation(
            readRoot = { answer ->
                webView.evaluateJavascript(
                    """
                    (() => {
                      if (!document.documentElement.hasAttribute('data-croffle-tab-root')) return false;
                      for (const overlay of document.querySelectorAll('[aria-modal="true"],[role="menu"],[role="listbox"]')) {
                        if (overlay.getClientRects().length && getComputedStyle(overlay).visibility !== 'hidden') return false;
                      }
                      return true;
                    })()
                    """.trimIndent(),
                ) { result ->
                    if (window?.get() === webView && foreground &&
                        !host.isFinishing && !host.isDestroyed
                    ) {
                        answer(result == "true")
                    }
                }
            },
            rootBack = { host.moveTaskToBack(true) },
            detailBack = {
                callback.isEnabled = false
                try {
                    host.onBackPressedDispatcher.onBackPressed()
                } finally {
                    callback.isEnabled = true
                }
            },
        )
        backCallback = callback
        host.onBackPressedDispatcher.addCallback(host, callback)
    }

    override fun onNewIntent(intent: Intent) {
        storage.execute {
            if (accessStore { Alerts.acceptTap(context, intent) } == true) {
                main.post {
                    window?.get()?.evaluateJavascript(
                        "window.dispatchEvent(new Event('croffle-notification-open'))", null,
                    )
                }
            }
        }
    }

    /**
     * Pins the app to a theme; null follows the system. Android 12 and later remember it for the
     * next start, launch screen included. MainActivity handles uiMode, so nothing restarts.
     */
    @Command
    fun setTheme(invoke: Invoke) {
        val args = invoke.getArgs()
        val dark = if (args.isNull("dark")) null else args.getBoolean("dark")
        main.post {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                context.getSystemService(UiModeManager::class.java).setApplicationNightMode(
                    when (dark) {
                        null -> UiModeManager.MODE_NIGHT_AUTO
                        true -> UiModeManager.MODE_NIGHT_YES
                        false -> UiModeManager.MODE_NIGHT_NO
                    },
                )
            } else {
                AppCompatDelegate.setDefaultNightMode(
                    when (dark) {
                        null -> AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM
                        true -> AppCompatDelegate.MODE_NIGHT_YES
                        false -> AppCompatDelegate.MODE_NIGHT_NO
                    },
                )
            }
            surroundPage()
        }
        invoke.resolve()
    }

    override fun onConfigurationChanged(newConfig: Configuration) = surroundPage()

    /** Matches the area behind the page and the system bars' icons to the app's theme of now. */
    private fun surroundPage() {
        val view = window?.get() ?: return
        val host = view.context as AppCompatActivity
        val config = host.resources.configuration
        val dark = config.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        val color = if (dark) DARK else Color.WHITE
        host.window.decorView.setBackgroundColor(color)
        view.setBackgroundColor(color)
        WindowCompat.getInsetsController(host.window, view).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
        // The WebView reads prefers-color-scheme off the activity's theme, which AppCompat may
        // have changed without telling the views, or only after them.
        view.dispatchConfigurationChanged(config)
    }

    @Command
    fun offerUpdate(invoke: Invoke) {
        updates.offer()
        invoke.resolve()
    }

    @Command
    fun pushToken(invoke: Invoke) {
        token.request(invoke, invoke.getArgs().getBoolean("ask"), foreground)
    }

    @Command
    fun expectProof(invoke: Invoke) {
        invoke.resolve(JSObject().put("nonce", proofs.expect()))
    }

    @Command
    fun proof(invoke: Invoke) {
        proofs.take { value ->
            if (value == null) invoke.reject("unavailable")
            else invoke.resolve(JSObject().put("proof", value))
        }
    }

    @Command
    fun unregisterPush(invoke: Invoke) {
        proofs.cancel()
        token.unregister()
        invoke.resolve()
    }

    @Command
    fun previewKey(invoke: Invoke) = stored(invoke) {
        val args = invoke.getArgs()
        val key = Alerts.previewKey(context, args.getString("origin"), args.getString("binding"))
        invoke.resolve(JSObject().put("key", key))
    }

    @Command
    fun setUnreadCount(invoke: Invoke) = stored(invoke) {
        Alerts.setUnreadCount(context, invoke.getArgs().getLong("count"))
        invoke.resolve()
    }

    @Command
    fun clearPreview(invoke: Invoke) = stored(invoke) {
        Alerts.clear(context)
        invoke.resolve()
    }

    @Command
    fun takeOpen(invoke: Invoke) = stored(invoke) {
        invoke.resolve(JSObject().put("target", Alerts.takeOpen() ?: JSONObject.NULL))
    }

    @Command
    fun readSecret(invoke: Invoke) = stored(invoke) {
        val value = Secrets.read(context, invoke.getArgs().getString("name"))
        invoke.resolve(JSObject().put("value", value ?: JSONObject.NULL))
    }

    @Command
    fun writeSecret(invoke: Invoke) = stored(invoke) {
        val args = invoke.getArgs()
        val value = args.get("value")
        require(value === JSONObject.NULL || value is String)
        Secrets.write(context, args.getString("name"), value as? String)
        invoke.resolve()
    }

    private fun stored(invoke: Invoke, work: () -> Unit) {
        storage.execute {
            if (accessStore(work) == null) invoke.reject("unavailable")
        }
    }

    internal companion object {
        /** `--background` of the dark theme in web/src/tokens.css: oklch(0.194 0 0), in sRGB. */
        private val DARK = Color.rgb(21, 21, 21)
        private val main = Handler(Looper.getMainLooper())
        private var window: WeakReference<WebView>? = null
        private val proofs = RegistrationProof(
            schedule = { task, delay -> main.postDelayed(task, delay) },
            remove = main::removeCallbacks,
        )

        @Volatile
        var foreground = false
            private set

        fun registration(data: Map<String, String>) {
            main.post { proofs.receive(data) }
        }

        fun tokenChanged() {
            // No payload. Rust asks Firebase for the current token on the next sync.
            main.post {
                window?.get()?.evaluateJavascript(
                    "window.dispatchEvent(new Event('croffle-push-token-changed'))", null,
                )
            }
        }
    }
}

// Neither IPC nor the OS log may see store errors, untrusted extras or secret values.
internal inline fun <T> accessStore(work: () -> T): T? = try {
    work()
} catch (_: IOException) {
    null
} catch (_: GeneralSecurityException) {
    null
} catch (_: ProviderException) {
    null
} catch (_: SecurityException) {
    null
} catch (_: BadParcelableException) {
    null
} catch (_: JSONException) {
    null
} catch (_: IllegalArgumentException) {
    null
}
