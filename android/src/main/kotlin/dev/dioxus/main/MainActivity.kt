package dev.dioxus.main

import android.os.Bundle
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.webkit.WebView
import java.lang.ref.WeakReference
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.suyashyadav21.whytify.poc.WhytifyAudioBridge

typealias BuildConfig = com.suyashyadav21.whytify.poc.BuildConfig

class MainActivity : WryActivity() {
    private var appWebView: WebView? = null
    private var insetsListenerAttached = false

    override fun onCreate(state: Bundle?) {
        // The native process context is an Application, not this Activity.
        WhytifyAudioBridge.attachActivity(this)
        // ANDROID-INSETS-01: Consistent edge-to-edge behavior across API 26–37.
        WindowCompat.setDecorFitsSystemWindows(window, false)
        // C03: Match launch window background and system bars to saved theme before first frame.
        WhytifyAudioBridge.applyInitialAppearance(this)
        super.onCreate(state)
        attachWindowInsetsPadding()
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val webView = appWebView
                if (webView == null) {
                    fallBackToActivityBack()
                    return
                }
                WhytifyAudioBridge.dispatchAndroidBack(this@MainActivity, webView) { handled ->
                    if (!handled) fallBackToActivityBack()
                }
            }

            private fun fallBackToActivityBack() {
                if (this@MainActivity.isFinishing || this@MainActivity.isDestroyed) return
                this@MainActivity.runOnUiThread {
                    isEnabled = false
                    this@MainActivity.onBackPressedDispatcher.onBackPressed()
                    isEnabled = true
                }
            }
        })
        if (intent?.action == WhytifyAudioBridge.ACTION_OPEN_NOW_PLAYING) {
            WhytifyAudioBridge.requestOpenNowPlaying()
        }
        if (BuildConfig.DEBUG) {
            activities.add(WeakReference(this))
            Log.i("WhytifyHost", "created generation=$hostGeneration")
        }
    }

    override fun onWebViewReady(webView: WebView) {
        appWebView = webView
        attachWindowInsetsPadding()
        findViewById<View>(android.R.id.content)?.let { ViewCompat.requestApplyInsets(it) }
        WhytifyAudioBridge.applyInitialWebViewBackground(this, webView)
        WhytifyAudioBridge.restoreAppearance(this)
        if (BuildConfig.DEBUG) {
            views.add(WeakReference(webView))
            Log.i("WhytifyHost", "ready generation=$hostGeneration")
        }
    }

    /**
     * ANDROID-INSETS-01: Authoritative native inset handling on the root content container.
     *
     * Consumes systemBars(), displayCutout(), and ime() once on android.R.id.content so:
     * - Three-button and gesture nav bars never overlap Whytify's bottom navigation.
     * - Base padding is captured once and never accumulates across repeated dispatches.
     * - Returning WindowInsetsCompat.CONSUMED prevents double padding from CSS env(safe-area-inset-*)
     *   and duplicate keyboard resize inside WebView (including WebView 131 on API 35).
     */
    private fun attachWindowInsetsPadding() {
        if (insetsListenerAttached) return
        val content = findViewById<View>(android.R.id.content) ?: return
        insetsListenerAttached = true
        val baseLeft = content.paddingLeft
        val baseTop = content.paddingTop
        val baseRight = content.paddingRight
        val baseBottom = content.paddingBottom
        ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
            )
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            val pad = WhytifyAudioBridge.computeInsetsPadding(
                baseLeft, baseTop, baseRight, baseBottom,
                bars.left, bars.top, bars.right, bars.bottom,
                ime.bottom,
            )
            view.setPadding(pad[0], pad[1], pad[2], pad[3])
            WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(content)
    }

    override fun onDestroy() {
        if (BuildConfig.DEBUG) Log.i("WhytifyHost", "destroy generation=$hostGeneration")
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (intent.action == WhytifyAudioBridge.ACTION_OPEN_NOW_PLAYING) {
            WhytifyAudioBridge.requestOpenNowPlaying()
            return
        }
        if (!BuildConfig.DEBUG) return
        when (intent.action) {
            "$packageName.TEST_RECREATE" -> recreate()
            "$packageName.TEST_HOST_STATS" -> {
                System.gc()
                Handler(Looper.getMainLooper()).postDelayed({
                    val oldActivities = activities.count { it.get()?.let { a -> a !== this && a.isDestroyed } == true }
                    val oldViews = views.mapNotNull { it.get() }.distinct().count { it.context !== this }
                    Log.i("WhytifyHost", "retained activities=$oldActivities views=$oldViews generation=$hostGeneration")
                    activities.removeAll { it.get() == null }
                    views.removeAll { it.get() == null }
                }, 500L)
            }
        }
    }

    companion object {
        // Debug-only weak observations, never ownership of retired Activities/views.
        private val activities = mutableListOf<WeakReference<MainActivity>>()
        private val views = mutableListOf<WeakReference<WebView>>()
    }
}
