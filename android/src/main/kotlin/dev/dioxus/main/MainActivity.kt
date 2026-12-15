package dev.dioxus.main

import android.os.Bundle
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.webkit.WebView
import java.lang.ref.WeakReference
import com.suyashyadav21.whytify.poc.WhytifyAudioBridge

typealias BuildConfig = com.suyashyadav21.whytify.poc.BuildConfig

class MainActivity : WryActivity() {
    override fun onCreate(state: Bundle?) {
        // The native process context is an Application, not this Activity.
        WhytifyAudioBridge.attachActivity(this)
        super.onCreate(state)
        if (BuildConfig.DEBUG) {
            activities.add(WeakReference(this))
            Log.i("WhytifyHost", "created generation=$hostGeneration")
        }
    }

    override fun onWebViewReady(webView: WebView) {
        WhytifyAudioBridge.restoreAppearance(this)
        if (BuildConfig.DEBUG) {
            views.add(WeakReference(webView))
            Log.i("WhytifyHost", "ready generation=$hostGeneration")
        }
    }

    override fun onDestroy() {
        if (BuildConfig.DEBUG) Log.i("WhytifyHost", "destroy generation=$hostGeneration")
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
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
