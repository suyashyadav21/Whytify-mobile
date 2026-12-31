package com.suyashyadav21.whytify.poc

import android.Manifest
import android.app.Application
import android.os.Bundle
import java.lang.ref.WeakReference
import org.json.JSONObject
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import android.view.View
import android.webkit.WebView
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture

object WhytifyAudioBridge {
    // R7DIAG_DECL
    const val ACTION_OPEN_NOW_PLAYING = "com.suyashyadav21.whytify.poc.OPEN_NOW_PLAYING"
    private const val PREFS_NAME = "whytify_playback_prefs"
    private const val KEY_STOP_ON_TASK_REMOVED = "stop_on_task_removed"
    private const val APPEARANCE_PREFS = "whytify_appearance_prefs"
    private const val KEY_THEME = "theme"
    private const val KEY_ACCENT = "accent"
    private const val KEY_COVER_BG = "cover_bg"
    private val VALID_THEMES = setOf("system", "dark", "light")
    private val VALID_ACCENTS = setOf("indigo", "teal", "blue", "violet", "rose", "orange", "green")
    private val HEX_COLOR = Regex("^#[0-9a-fA-F]{6}$")
    private val DARK_BG = Color.rgb(15, 15, 14)   // #0f0f0e (Gece)
    private val LIGHT_BG = Color.rgb(233, 230, 223) // #e9e6df (Kağıt)

    private const val STATE_IDLE = 0
    private const val STATE_LOADING = 1
    private const val STATE_PLAYING = 2
    private const val STATE_PAUSED = 3
    private const val STATE_ENDED = 4

    private val mainHandler = Handler(Looper.getMainLooper())
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var controller: MediaController? = null
    private var currentGen: Long = 0L
    private var nextGen: Long = 0L
    private var nextRecoveryLoad: PendingLoad? = null
    private var pendingLoad: PendingLoad? = null
    private var polling = false
    private var sequence = 0L
    private var appContext: Context? = null
    private var activityRef = WeakReference<Activity>(null)
    private var lifecycleRegistered = false
    private var lifecycleEpoch = 0L
    private var networkCallbackRegistered = false
    private var idleReceiverRegistered = false
    @Volatile private var pendingOpenNowPlaying = false
    @Volatile private var bridgeConnected = false
    private var recoveryLoad: PendingLoad? = null
    private var pendingPlay: Boolean? = null
    private var reconnectAttempts = 0

    @Volatile
    var canSeekNext: Boolean = false
    @Volatile
    var canSeekPrev: Boolean = false

    @JvmStatic
    fun setQueueCapabilities(canNext: Boolean, canPrev: Boolean) {
        canSeekNext = canNext
        canSeekPrev = canPrev
    }

    fun onTransportNext() {
        mainHandler.post { nativeOnTransport(1) }
    }

    fun onTransportPrev() {
        mainHandler.post { nativeOnTransport(2) }
    }

    fun onTransportPlay() {
        mainHandler.post { nativeOnTransport(3) }
    }

    private fun onTransportPersist(activity: Activity? = null, epoch: Long = lifecycleEpoch) {
        mainHandler.post {
            if (epoch != lifecycleEpoch) return@post
            if (activity != null) {
                val current = activityRef.get()
                if (current != null && current !== activity) return@post
            }
            nativeOnTransport(4)
        }
    }

    @JvmStatic
    fun requestOpenNowPlaying() {
        mainHandler.post {
            if (bridgeConnected) {
                pendingOpenNowPlaying = false
                nativeOnTransport(5)
            } else {
                pendingOpenNowPlaying = true
            }
        }
    }

    private fun registerNetworkCallback(context: Context) {
        val appCtx = context.applicationContext
        if (!networkCallbackRegistered) {
            val cm = appCtx.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            if (cm != null) {
                try {
                    cm.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                        override fun onAvailable(network: Network) {
                            mainHandler.post {
                                // Transport 8 triggers network recovery only; it never alters
                                // Activity foreground ownership or triggers UI reconciliation.
                                if (bridgeConnected) nativeOnTransport(8)
                            }
                        }
                    })
                    networkCallbackRegistered = true
                } catch (_: Exception) {
                    // Best-effort event-driven recovery hook; never crashes or polls.
                }
            }
        }
        if (!idleReceiverRegistered) {
            try {
                val filter = IntentFilter(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED)
                val receiver = object : BroadcastReceiver() {
                    override fun onReceive(ctx: Context?, intent: Intent?) {
                        val pm = appCtx.getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return
                        if (!pm.isDeviceIdleMode) {
                            mainHandler.post {
                                // Transport 8 triggers Doze-exit recovery only; never foreground.
                                if (bridgeConnected) nativeOnTransport(8)
                            }
                        }
                    }
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    appCtx.registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED)
                } else {
                    appCtx.registerReceiver(receiver, filter)
                }
                idleReceiverRegistered = true
            } catch (_: Exception) {
                // Best-effort Doze-exit listener; Activity resume remains as fallback.
            }
        }
    }

    private fun nextSequence(): Long {
        check(Looper.myLooper() == Looper.getMainLooper())
        return ++sequence
    }

    private fun registerLifecycle(context: Context) {
        if (context is Activity && !context.isDestroyed) activityRef = WeakReference(context)
        appContext = context.applicationContext
        if (lifecycleRegistered) return
        val app = appContext as? Application ?: return
        lifecycleRegistered = true
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityResumed(activity: Activity) {
                if (activity.javaClass.name != "dev.dioxus.main.MainActivity") return
                if (activity.isDestroyed || activity.isFinishing) return
                // R7DIAG_RESUME
                lifecycleEpoch++
                activityRef = WeakReference(activity)
                // Reapplying the last validated DOM appearance after an external picker returns
                // keeps the WebView palette and system bars aligned if Android recreated its view.
                replayDomState(activity)
                ensureController(app)
                emitState()
                if (bridgeConnected) nativeOnTransport(6)
            }
            override fun onActivityDestroyed(activity: Activity) {
                // R7DIAG_DESTROY
                if (activityRef.get() === activity) activityRef.clear()
                // Service/controller survive a UI recreation and background playback.
            }
            override fun onActivityCreated(a: Activity, state: Bundle?) {
                // R7DIAG_CREATE
            }
            override fun onActivityStarted(a: Activity) {
                // R7DIAG_START
            }
            override fun onActivityPaused(a: Activity) {
                if (a.javaClass.name == "dev.dioxus.main.MainActivity") {
                    // R7DIAG_PAUSE
                }
            }
            override fun onActivityStopped(a: Activity) {
                if (a.javaClass.name == "dev.dioxus.main.MainActivity") {
                    // Ignore a delayed onStop from an obsolete Activity when a replacement
                    // MainActivity is already attached and owns foreground state.
                    val current = activityRef.get()
                    if (current != null && current !== a) return
                    val stopEpoch = ++lifecycleEpoch
                    // R7DIAG_STOP
                    onTransportPersist(a, stopEpoch)
                }
            }
            override fun onActivitySaveInstanceState(a: Activity, state: Bundle) {}
        })
    }

    @JvmStatic
    fun attachActivity(activity: Activity) {
        check(Looper.myLooper() == Looper.getMainLooper())
        registerLifecycle(activity)
    }

    private val appearance = linkedMapOf<String, String>()

    @JvmStatic
    fun restoreAppearance(activity: Activity) {
        registerLifecycle(activity)
        replayDomState(activity)
        ensureController(activity)
        emitState()
    }

    private fun replayDomState(activity: Activity) {
        mainHandler.post {
            if (activity.isDestroyed || activity.isFinishing) return@post
            val current = activityRef.get()
            if (current != null && current !== activity) return@post
            // Read latest cached appearance state at execution time on mainHandler so an earlier
            // queued applyDom() update from Rust can never be overwritten by a stale replay.
            appearance.values.toList().forEach { payload -> evalTrustedDom(activity, payload) }
        }
    }

    @JvmStatic
    fun dispatchAndroidBack(activity: Activity, webView: android.webkit.WebView, onHandled: (Boolean) -> Unit) {
        mainHandler.post {
            if (activity.isDestroyed || activity.isFinishing ||
                findWebView(activity.window?.decorView) !== webView) {
                onHandled(false)
                return@post
            }
            val page = Uri.parse(webView.url ?: "")
            if (page.scheme !in listOf("http", "https") || page.host != "dioxus.index.html" ||
                page.port != -1 || page.userInfo != null) {
                onHandled(false)
                return@post
            }
            try {
                webView.evaluateJavascript(
                    """
                    (function () {
                        var menu = document.querySelector('dialog[open][data-ow-overlay="menu"]');
                        if (menu) {
                            var dismiss = document.getElementById(menu.id + '-dismiss');
                            if (dismiss) { dismiss.click(); return true; }
                        }
                        var shell = document.querySelector('.ow-mobile-shell');
                        var canBack = !!shell &&
                            shell.getAttribute('data-mobile-can-back') === 'true';
                        var dispatch = document.querySelector('[data-mobile-back-dispatch="true"]');
                        var handled = canBack && !!dispatch;
                        if (handled) dispatch.click();
                        return handled;
                    })()
                    """.trimIndent()
                ) { result ->
                    val handled = result == "true"
                    onHandled(handled)
                }
            } catch (_: Exception) {
                onHandled(false)
            }
        }
    }

    @JvmStatic
    fun connect(context: Context) {
        mainHandler.post {
            registerLifecycle(context)
            registerNetworkCallback(context)
            bridgeConnected = true
            reconnectAttempts = 0
            ensureController(context)
            emitState()
            if (pendingOpenNowPlaying) {
                pendingOpenNowPlaying = false
                nativeOnTransport(5)
            }
        }
    }

    private data class PendingLoad(
        val gen: Long,
        val uri: String,
        val playWhenReady: Boolean,
        val startMs: Long,
        val title: String,
        val artist: String,
        val album: String,
        val artworkUri: String
    )

    @JvmStatic
    external fun nativeOnState(gen: Long, sequence: Long, state: Int, durationMs: Long)

    @JvmStatic
    external fun nativeOnPosition(gen: Long, sequence: Long, posMs: Long)

    @JvmStatic
    external fun nativeOnError(gen: Long, sequence: Long, message: String)

    @JvmStatic
    external fun nativeOnSafPicked(uri: String, displayName: String)

    @JvmStatic
    external fun nativeOnLocalLibraryResult(requestId: Long, payload: String)

    @JvmStatic
    external fun nativeOnTransport(action: Int)

    // R7DIAG_DUMP_DECL

    @JvmStatic
    external fun nativeOnBackupResult(requestId: Long, action: String, path: String, error: String)

    private val positionTicker = object : Runnable {
        override fun run() {
            val c = controller ?: run { polling = false; return }
            if (c.isPlaying || (c.playWhenReady && c.playbackState == Player.STATE_READY)) {
                recoveryLoad = recoveryLoad?.copy(startMs = c.currentPosition, playWhenReady = c.playWhenReady)
                nativeOnPosition(currentGen, nextSequence(), c.currentPosition.coerceAtLeast(0L))
                mainHandler.postDelayed(this, 250L)
            } else {
                polling = false
            }
        }
    }

    private fun startTicker() {
        if (!polling) {
            polling = true
            mainHandler.removeCallbacks(positionTicker)
            mainHandler.postDelayed(positionTicker, 250L)
        }
    }

    private fun stopTicker() {
        polling = false
        mainHandler.removeCallbacks(positionTicker)
    }

    private val playerListener = object : Player.Listener {
        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            val id = mediaItem?.mediaId ?: return
            if (nextGen > 0L && id == "whytify:$nextGen") {
                currentGen = nextGen
                nextGen = 0L
                recoveryLoad = nextRecoveryLoad
                nextRecoveryLoad = null
                controller?.let { c -> pruneCompletedItems(c) }
                val isNet = isNetworkUri(mediaItem.localConfiguration?.uri?.toString() ?: "")
                serviceRef.get()?.updateWakeMode(isNet, controller?.playWhenReady == true)
                emitState()
            }
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_READY && controller?.playWhenReady == true) {
                startTicker()
            } else if (playbackState == Player.STATE_ENDED || playbackState == Player.STATE_IDLE) {
                stopTicker()
            }
            emitState()
        }

        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            // R7DIAG_PLAY_WHEN_READY
            android.util.Log.d("WhytifyBridge", "onPlayWhenReadyChanged gen=$currentGen pwr=$playWhenReady reason=$reason")
            val isNet = isNetworkUri(controller?.currentMediaItem?.localConfiguration?.uri?.toString() ?: "")
            serviceRef.get()?.updateWakeMode(isNet, playWhenReady)
            if (playWhenReady) startTicker() else stopTicker()
            emitState()
        }

        override fun onIsPlayingChanged(isPlaying: Boolean) {
            if (isPlaying) startTicker() else stopTicker()
            emitState()
        }

        override fun onPlayerError(error: PlaybackException) {
            val c = controller ?: return
            if (c.currentMediaItem?.mediaId != "whytify:$currentGen" || c.playerError !== error) return
            stopTicker()
            serviceRef.get()?.updateWakeMode(false, false)
            nativeOnError(currentGen, nextSequence(), error.errorCodeName + ": " + (error.message ?: "Playback error"))
        }
    }

    private fun emitState() {
        val c = controller ?: return
        if (currentGen <= 0 || c.currentMediaItem?.mediaId != "whytify:$currentGen") return
        recoveryLoad = recoveryLoad?.copy(startMs = c.currentPosition, playWhenReady = c.playWhenReady)
        val dur = c.duration.let { if (it > 0) it else 0L }
        val state = when (c.playbackState) {
            Player.STATE_IDLE -> STATE_IDLE
            Player.STATE_BUFFERING -> STATE_LOADING
            Player.STATE_ENDED -> STATE_ENDED
            Player.STATE_READY -> if (c.isPlaying) STATE_PLAYING else STATE_PAUSED
            else -> STATE_IDLE
        }
        android.util.Log.d("WhytifyBridge", "emitState gen=$currentGen pb=${c.playbackState} pwr=${c.playWhenReady} playing=${c.isPlaying} state=$state dur=$dur")
        nativeOnState(currentGen, nextSequence(), state, dur)
        nativeOnPosition(currentGen, nextSequence(), c.currentPosition.coerceAtLeast(0L))
    }

    private val connectionListener = object : MediaController.Listener {
        override fun onDisconnected(disconnected: MediaController) {
            if (controller !== disconnected) return
            stopTicker()
            disconnected.removeListener(playerListener)
            controller = null
            controllerFuture = null
            // The service may have died. Recover from the last native snapshot, paused.
            pendingLoad = pendingLoad ?: recoveryLoad?.copy(playWhenReady = false)
            if (currentGen > 0) nativeOnState(currentGen, nextSequence(), STATE_PAUSED, 0L)
            if (reconnectAttempts++ < 1) {
                mainHandler.postDelayed({ appContext?.let { ensureController(it) } }, 250L)
            }
        }
    }

    private fun ensureController(context: Context) {
        check(Looper.myLooper() == Looper.getMainLooper())
        if (controller != null || controllerFuture != null) return
        val appCtx = context.applicationContext
        appContext = appCtx
        val token = SessionToken(appCtx, ComponentName(appCtx, WhytifyMediaService::class.java))
        val future = MediaController.Builder(appCtx, token)
            .setApplicationLooper(Looper.getMainLooper())
            .setListener(connectionListener)
            .buildAsync()
        controllerFuture = future
        future.addListener({
            if (controllerFuture !== future) return@addListener
            try {
                val c = future.get()
                controller = c
                c.addListener(playerListener)
                try {
                    c.volume = pendingVolume
                } catch (t: Throwable) {
                    android.util.Log.w("WhytifyBridge", "audio_param_err kind=volume type=${t.javaClass.simpleName}")
                }
                try {
                    c.playbackParameters = androidx.media3.common.PlaybackParameters(pendingSpeed, pendingPitch)
                } catch (t: Throwable) {
                    android.util.Log.w("WhytifyBridge", "audio_param_err kind=params type=${t.javaClass.simpleName}")
                }
                val load = pendingLoad
                pendingLoad = null
                if (load != null) {
                    if (c.currentMediaItem?.mediaId == "whytify:${load.gen}") {
                        currentGen = load.gen
                    } else {
                        applyLoad(c, load)
                    }
                }
                pendingPlay?.let { c.playWhenReady = it }
                pendingPlay = null
                if (c.isPlaying) startTicker()
                emitState()
            } catch (_: Exception) {
                stopTicker()
                val failed = controller
                controller = null
                controllerFuture = null
                failed?.removeListener(playerListener)
                MediaController.releaseFuture(future)
                if (currentGen > 0) nativeOnError(currentGen, nextSequence(), "MediaController connection failed")
            }
        }, ContextCompat.getMainExecutor(appCtx))
    }

    private fun isNetworkUri(uri: String): Boolean {
        if (uri.isEmpty()) return false
        val scheme = Uri.parse(uri).scheme?.lowercase() ?: return false
        return scheme == "http" || scheme == "https"
    }

    private fun artworkCacheDir(context: Context): File {
        return File(context.cacheDir, "whytify-art").apply { if (!exists()) mkdirs() }
    }

    private fun artworkCacheKey(url: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(url.toByteArray(Charsets.UTF_8))
        return digest.take(16).joinToString("") { "%02x".format(it) }
    }

    private val artworkExecutor = ThreadPoolExecutor(
        1, 1, 10L, TimeUnit.SECONDS,
        ArrayBlockingQueue<Runnable>(8),
        ThreadPoolExecutor.DiscardOldestPolicy(),
    ).apply { allowCoreThreadTimeOut(true) }

    private fun pruneArtworkCache(dir: File, maxFiles: Int = 48) {
        val files = dir.listFiles()?.filter { it.isFile && !it.name.endsWith(".tmp") } ?: return
        if (files.size <= maxFiles) return
        files.sortedBy { it.lastModified() }.take(files.size - maxFiles).forEach { it.delete() }
    }

    private val allowedArtworkHosts = listOf(
        "ytimg.com",
        "ggpht.com",
        "googleusercontent.com",
        "sndcdn.com",
        "audius.co",
        "jamendo.com",
        "archive.org",
    )
    private val allowedArtworkMimeTypes = setOf(
        "image/jpeg",
        "image/jpg",
        "image/png",
        "image/webp",
        "image/gif",
    )

    private fun isAllowedArtworkHttps(parsed: Uri): Boolean {
        if (parsed.scheme?.lowercase() != "https") return false
        if (parsed.userInfo != null) return false
        if (parsed.port != -1 && parsed.port != 443) return false
        val host = parsed.host?.lowercase() ?: return false
        return allowedArtworkHosts.any { domain -> host == domain || host.endsWith(".$domain") }
    }

    private fun hasImageMagicBytes(header: ByteArray, length: Int): Boolean {
        if (length >= 3 &&
            (header[0].toInt() and 0xFF) == 0xFF &&
            (header[1].toInt() and 0xFF) == 0xD8 &&
            (header[2].toInt() and 0xFF) == 0xFF
        ) return true
        if (length >= 8 &&
            (header[0].toInt() and 0xFF) == 0x89 &&
            header[1] == 0x50.toByte() &&
            header[2] == 0x4E.toByte() &&
            header[3] == 0x47.toByte() &&
            header[4] == 0x0D.toByte() &&
            header[5] == 0x0A.toByte() &&
            header[6] == 0x1A.toByte() &&
            header[7] == 0x0A.toByte()
        ) return true
        if (length >= 6 &&
            header[0] == 'G'.code.toByte() &&
            header[1] == 'I'.code.toByte() &&
            header[2] == 'F'.code.toByte() &&
            header[3] == '8'.code.toByte() &&
            (header[4] == '7'.code.toByte() || header[4] == '9'.code.toByte()) &&
            header[5] == 'a'.code.toByte()
        ) return true
        if (length >= 12 &&
            header[0] == 'R'.code.toByte() &&
            header[1] == 'I'.code.toByte() &&
            header[2] == 'F'.code.toByte() &&
            header[3] == 'F'.code.toByte() &&
            header[8] == 'W'.code.toByte() &&
            header[9] == 'E'.code.toByte() &&
            header[10] == 'B'.code.toByte() &&
            header[11] == 'P'.code.toByte()
        ) return true
        return false
    }

    private fun prefetchArtwork(context: Context, artworkUri: String) {
        val parsed = Uri.parse(artworkUri)
        if (!isAllowedArtworkHttps(parsed)) return
        val dir = artworkCacheDir(context)
        val target = File(dir, artworkCacheKey(artworkUri))
        if (target.isFile && target.length() > 0L) {
            target.setLastModified(System.currentTimeMillis())
            return
        }
        artworkExecutor.execute {
            val tmp = File(dir, "${target.name}.tmp")
            var conn: HttpURLConnection? = null
            try {
                conn = (URL(artworkUri).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 5000
                    readTimeout = 5000
                    instanceFollowRedirects = false
                    useCaches = true
                }
                val code = conn.responseCode
                val contentType = conn.contentType?.substringBefore(';')?.trim()?.lowercase() ?: ""
                if (code !in 200..299 || contentType !in allowedArtworkMimeTypes) return@execute
                val maxBytes = 512 * 1024
                var total = 0
                val header = ByteArray(12)
                var headerLen = 0
                var magicVerified = false
                conn.inputStream.use { input ->
                    tmp.outputStream().use { out ->
                        val buf = ByteArray(8192)
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            if (headerLen < header.size) {
                                val copy = minOf(n, header.size - headerLen)
                                System.arraycopy(buf, 0, header, headerLen, copy)
                                headerLen += copy
                                if (headerLen >= 12) {
                                    if (!hasImageMagicBytes(header, headerLen)) {
                                        tmp.delete()
                                        return@execute
                                    }
                                    magicVerified = true
                                }
                            }
                            total += n
                            if (total > maxBytes) {
                                tmp.delete()
                                return@execute
                            }
                            out.write(buf, 0, n)
                        }
                    }
                }
                if (total > 0 && (magicVerified || hasImageMagicBytes(header, headerLen))) {
                    tmp.renameTo(target)
                    pruneArtworkCache(dir)
                } else {
                    tmp.delete()
                }
            } catch (_: Exception) {
                tmp.delete()
            } finally {
                try { conn?.disconnect() } catch (_: Exception) {}
            }
        }
    }

    private fun resolveArtworkUri(context: Context?, artworkUri: String): Uri? {
        if (artworkUri.isEmpty()) return null
        val parsed = Uri.parse(artworkUri)
        val scheme = parsed.scheme?.lowercase() ?: return null
        when (scheme) {
            "https" -> {
                if (!isAllowedArtworkHttps(parsed)) return null
                if (context != null) {
                    val cached = File(artworkCacheDir(context), artworkCacheKey(artworkUri))
                    if (cached.isFile && cached.length() > 0L) {
                        cached.setLastModified(System.currentTimeMillis())
                        return Uri.fromFile(cached)
                    }
                    prefetchArtwork(context, artworkUri)
                }
                return parsed
            }
            "http" -> {
                return if (parsed.host == "127.0.0.1" && parsed.userInfo == null) parsed else null
            }
            "content", "android.resource" -> return parsed
            else -> return null
        }
    }

    private fun applyLoad(c: MediaController, load: PendingLoad) {
        if (load.gen < currentGen) return
        currentGen = load.gen
        nextGen = 0L
        nextRecoveryLoad = null
        recoveryLoad = load
        serviceRef.get()?.updateWakeMode(isNetworkUri(load.uri), load.playWhenReady)
        val metaBuilder = MediaMetadata.Builder()
            .setTitle(load.title)
            .setArtist(load.artist)
        if (load.album.isNotEmpty()) {
            metaBuilder.setAlbumTitle(load.album)
        }
        resolveArtworkUri(appContext, load.artworkUri)?.let { metaBuilder.setArtworkUri(it) }
        val metadata = metaBuilder.build()
        val item = MediaItem.Builder()
            .setMediaId("whytify:${load.gen}")
            .setUri(Uri.parse(load.uri))
            .setMediaMetadata(metadata)
            .build()
        c.setMediaItem(item, load.startMs.coerceAtLeast(0L))
        c.playWhenReady = load.playWhenReady
        c.prepare()
        if (load.playWhenReady) startTicker()
        emitState()
    }

    @JvmStatic
    fun requestNotificationPermission(context: Context) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && context is Activity) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                ActivityCompat.requestPermissions(
                    context,
                    arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                    4102
                )
            }
        }
    }

    @JvmStatic
    fun load(
        context: Context,
        gen: Long,
        uri: String,
        playWhenReady: Boolean,
        startMs: Long,
        title: String,
        artist: String,
        album: String,
        artworkUri: String
    ) {
        mainHandler.post {
            if (gen <= 0 || gen < currentGen || startMs < 0 ||
                Uri.parse(uri).scheme !in listOf("content", "android.resource", "http", "https")) return@post
            registerLifecycle(context)
            activityRef.get()?.let { requestNotificationPermission(it) }
            pendingPlay = null
            reconnectAttempts = 0
            ensureController(context)
            val req = PendingLoad(gen, uri, playWhenReady, startMs, title, artist, album, artworkUri)
            val c = controller
            if (c != null) {
                applyLoad(c, req)
            } else {
                currentGen = gen
                pendingLoad = req
            }
        }
    }

    @JvmStatic
    fun play(context: Context) {
        mainHandler.post {
            registerLifecycle(context)
            ensureController(context)
            pendingLoad = pendingLoad?.copy(playWhenReady = true)
            val c = controller
            if (c == null || (c.mediaItemCount == 0 && pendingLoad == null)) {
                onTransportPlay()
                return@post
            }
            c.play()
        }
    }

    @JvmStatic
    fun pause() {
        mainHandler.post {
            pendingLoad = pendingLoad?.copy(playWhenReady = false)
            if (controller == null) pendingPlay = false
            serviceRef.get()?.updateWakeMode(false, false)
            controller?.pause()
        }
    }

    @JvmStatic
    fun seekTo(posMs: Long) {
        mainHandler.post {
            pendingLoad = pendingLoad?.copy(startMs = posMs.coerceAtLeast(0L))
            controller?.seekTo(posMs.coerceAtLeast(0L))
            controller?.let {
                nativeOnPosition(currentGen, nextSequence(), it.currentPosition.coerceAtLeast(0L))
            }
        }
    }

    @JvmStatic
    fun setStopOnTaskRemoved(context: Context, enabled: Boolean) {
        context.applicationContext
            .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(KEY_STOP_ON_TASK_REMOVED, enabled)
            .apply()
    }

    @JvmStatic
    fun shouldStopOnTaskRemoved(context: Context): Boolean {
        return context.applicationContext
            .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getBoolean(KEY_STOP_ON_TASK_REMOVED, true)
    }

    fun handleTaskRemovedFromService(posMs: Long) {
        val run = {
            stopTicker()
            pendingLoad = null
            recoveryLoad = null
            pendingPlay = null
            val safePos = posMs.coerceAtLeast(0L)
            if (bridgeConnected) {
                try {
                    if (currentGen > 0L) {
                        nativeOnPosition(currentGen, nextSequence(), safePos)
                    }
                } catch (_: Throwable) {
                }
                try {
                    nativeOnTransport(7)
                } catch (_: Throwable) {
                }
            }
        }
        if (Looper.myLooper() == Looper.getMainLooper()) {
            run()
        } else {
            mainHandler.post(run)
        }
    }

    @JvmStatic
    fun stopAndRelease() {
        mainHandler.post {
            stopTicker()
            pendingLoad = null
            recoveryLoad = null
            pendingPlay = null
            serviceRef.get()?.updateWakeMode(false, false)
            val c = controller
            controller = null // Ignore the intentional release's disconnection callback.
            val future = controllerFuture
            controllerFuture = null
            c?.removeListener(playerListener)
            c?.stop()
            c?.clearMediaItems()
            if (future != null) MediaController.releaseFuture(future)
        }
    }

    @JvmStatic
    fun pickAudioUri(context: Context) {
        mainHandler.post {
            val intent = Intent(context, SafPickerActivity::class.java).apply {
                if (context !is Activity) {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
            }
            context.startActivity(intent)
        }
    }

    @JvmStatic
    fun startLocalLibraryAction(context: Context, action: String, requestId: Long) {
        mainHandler.post {
            val activity = activityRef.get()
            if (activity == null || activity.isFinishing || activity.isDestroyed || requestId <= 0L) {
                nativeOnLocalLibraryResult(
                    requestId,
                    "{\"items\":[],\"complete\":true,\"error\":\"scan_failed\"}"
                )
                return@post
            }
            val intent = Intent(activity, SafPickerActivity::class.java).apply {
                putExtra(SafPickerActivity.EXTRA_ACTION, action)
                putExtra(SafPickerActivity.EXTRA_REQUEST_ID, requestId)
            }
            try {
                activity.startActivity(intent)
            } catch (failure: Exception) {
                Log.e("WhytifyLocalScan", "picker could not start request=$requestId", failure)
                nativeOnLocalLibraryResult(
                    requestId,
                    "{\"items\":[],\"complete\":true,\"error\":\"picker_unavailable\"}"
                )
            }
        }
    }

    private fun findWebView(view: android.view.View?): android.webkit.WebView? {
        if (view is android.webkit.WebView) return view
        if (view is android.view.ViewGroup) {
            for (i in 0 until view.childCount) {
                val found = findWebView(view.getChildAt(i))
                if (found != null) return found
            }
        }
        return null
    }

    private var domScript: String? = null
    private val domEphemeralOps = setOf("capture", "menu_open", "menu_close", "eq_watch", "mini_observe", "set_input_value", "tab_scroll")
    private val domAppearanceOps = setOf("theme", "blur", "palette", "clear_palette", "custom", "user_css")
    private val domAllowedOps = domAppearanceOps + domEphemeralOps

    @JvmStatic
    fun applyDom(context: Context, payload: String) {
        if (payload.length > 262144) return
        mainHandler.post {
            registerLifecycle(context)
            val update = try { JSONObject(payload) } catch (_: Exception) { return@post }
            val op = update.optString("op")
            if (op !in domAllowedOps) return@post
            if (op in domAppearanceOps) appearance[if (op == "clear_palette") "palette" else op] = payload
            val activity = activityRef.get() ?: return@post
            if (activity.isDestroyed || activity.isFinishing) return@post
            evalTrustedDom(activity, payload, update, op)
        }
    }

    private fun evalTrustedDom(
        activity: Activity,
        payload: String,
        parsed: JSONObject? = null,
        parsedOp: String? = null,
    ) {
        val update = parsed ?: try { JSONObject(payload) } catch (_: Exception) { return }
        val op = parsedOp ?: update.optString("op")
        if (op !in domAllowedOps) return
        val webView = findWebView(activity.window?.decorView) ?: return
        // Only the packaged Dioxus document is trusted; never an external navigation.
        val page = Uri.parse(webView.url ?: return)
        if (page.scheme !in listOf("http", "https") || page.host != "dioxus.index.html" ||
            page.port != -1 || page.userInfo != null) return
        try {
            if (op == "theme") {
                val t = update.optString("theme")
                val a = update.optString("accent")
                persistAppearanceBootstrap(activity, t, a)
                val light = resolveIsLight(activity, t)
                webView.setBackgroundColor(if (light) LIGHT_BG else DARK_BG)
                applySystemBars(
                    activity,
                    update.optString("system_bars_theme", t),
                )
            } else if (op == "clear_palette") {
                persistCoverBg(activity, null)
            }
            val script = domScript ?: activity.applicationContext.assets.open("whytify-dom.js")
                .bufferedReader().use { it.readText() }.also { domScript = it }
            webView.evaluateJavascript("($script)(${JSONObject.quote(payload)});", null)
        } catch (_: Exception) {
            // Malformed data or an unavailable document must not execute a fallback script.
        }
    }

    @JvmStatic
    fun localTzOffsetMinutes(): Int {
        return java.util.TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
    }

    private fun resolveIsLight(context: Context, theme: String): Boolean {
        val night = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        return when (theme) {
            "light" -> true
            "dark" -> false
            else -> night == Configuration.UI_MODE_NIGHT_NO
        }
    }

    private fun savedTheme(context: Context): String {
        val raw = context.applicationContext
            .getSharedPreferences(APPEARANCE_PREFS, Context.MODE_PRIVATE)
            .getString(KEY_THEME, "system")
        return if (raw in VALID_THEMES) raw!! else "system"
    }

    private fun persistAppearanceBootstrap(context: Context, theme: String, accent: String) {
        if (theme !in VALID_THEMES || accent !in VALID_ACCENTS) return
        context.applicationContext
            .getSharedPreferences(APPEARANCE_PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_THEME, theme)
            .putString(KEY_ACCENT, accent)
            .apply()
    }

    private fun persistCoverBg(context: Context, hex: String?) {
        val edit = context.applicationContext
            .getSharedPreferences(APPEARANCE_PREFS, Context.MODE_PRIVATE)
            .edit()
        if (hex != null && HEX_COLOR.matches(hex)) edit.putString(KEY_COVER_BG, hex)
        else edit.remove(KEY_COVER_BG)
        edit.apply()
    }

    @JvmStatic
    fun applyInitialAppearance(activity: Activity) {
        val theme = savedTheme(activity)
        val light = resolveIsLight(activity, theme)
        val color = if (light) LIGHT_BG else DARK_BG
        val window = activity.window ?: return
        window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(color))
        applySystemBars(activity, theme)
    }

    @JvmStatic
    fun applyInitialWebViewBackground(activity: Activity, webView: WebView) {
        val theme = savedTheme(activity)
        val color = if (resolveIsLight(activity, theme)) LIGHT_BG else DARK_BG
        webView.setBackgroundColor(color)
    }

    private fun applySystemBars(activity: Activity, theme: String) {
        if (theme !in VALID_THEMES) return
        val light = resolveIsLight(activity, theme)
        val window = activity.window ?: return
        val color = if (light) LIGHT_BG else DARK_BG
        val decor = window.decorView
        decor.setBackgroundColor(color)
        val controller = androidx.core.view.WindowInsetsControllerCompat(window, decor)
        controller.isAppearanceLightStatusBars = light
        controller.isAppearanceLightNavigationBars = light
        // Under API 35+ enforced edge-to-edge, bar backgrounds come from decor/window background.
        if (Build.VERSION.SDK_INT < 35) {
            @Suppress("DEPRECATION")
            window.statusBarColor = color
            @Suppress("DEPRECATION")
            window.navigationBarColor = color
        }
        // ANDROID-INSETS-02: Avoid OS-enforced translucent scrim over opaque theme-matched bar backgrounds.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isNavigationBarContrastEnforced = false
        }
    }

    /**
     * Pure padding calculation for ANDROID-INSETS-01 (base + system/cutout bars, ime taking max on bottom).
     * Never accumulates across repeated dispatches because callers pass the captured initial base padding.
     */
    @JvmStatic
    fun computeInsetsPadding(
        baseLeft: Int,
        baseTop: Int,
        baseRight: Int,
        baseBottom: Int,
        barLeft: Int,
        barTop: Int,
        barRight: Int,
        barBottom: Int,
        imeBottom: Int,
    ): IntArray {
        val left = baseLeft + maxOf(0, barLeft)
        val top = baseTop + maxOf(0, barTop)
        val right = baseRight + maxOf(0, barRight)
        val bottom = baseBottom + maxOf(0, maxOf(barBottom, imeBottom))
        return intArrayOf(left, top, right, bottom)
    }

    @Volatile private var pendingSpeed: Float = 1.0f
    @Volatile private var pendingPitch: Float = 1.0f
    @Volatile private var pendingVolume: Float = 1.0f

    @JvmStatic
    fun setPlaybackParams(context: Context, speed: Float, pitch: Float) {
        val s = if (speed.isFinite()) speed.coerceIn(0.5f, 2.0f) else 1.0f
        val p = if (pitch.isFinite()) pitch.coerceIn(0.5f, 2.0f) else 1.0f
        pendingSpeed = s
        pendingPitch = p
        mainHandler.post {
            try {
                controller?.playbackParameters = androidx.media3.common.PlaybackParameters(s, p)
            } catch (t: Throwable) {
                android.util.Log.w("WhytifyBridge", "audio_param_err kind=params type=${t.javaClass.simpleName}")
            }
        }
    }

    @JvmStatic
    fun setVolume(context: Context, gain: Float) {
        val g = if (gain.isFinite()) gain.coerceIn(0.0f, 1.0f) else 1.0f
        pendingVolume = g
        mainHandler.post {
            try {
                controller?.volume = g
            } catch (t: Throwable) {
                android.util.Log.w("WhytifyBridge", "audio_param_err kind=volume type=${t.javaClass.simpleName}")
            }
        }
    }

    @Volatile private var pendingEqGains: IntArray = IntArray(10)
    @Volatile private var pendingBassStrength: Int = 0
    private var serviceRef: WeakReference<WhytifyMediaService> = WeakReference(null)

    fun registerService(service: WhytifyMediaService?) {
        serviceRef = WeakReference(service)
        if (service != null) {
            service.applyEqualizer(pendingEqGains)
            service.applyBassBoost(pendingBassStrength)
        }
    }

    @JvmStatic
    fun setEqualizer(gainsDb: IntArray) {
        val copy = if (gainsDb.size == 10) gainsDb.copyOf() else IntArray(10)
        for (i in copy.indices) copy[i] = copy[i].coerceIn(-12, 12)
        pendingEqGains = copy
        mainHandler.post { serviceRef.get()?.applyEqualizer(copy) }
    }

    private fun pruneCompletedItems(c: MediaController): Int {
        val count = c.mediaItemCount
        if (count <= 1) return 0
        val activeIdx = c.currentMediaItemIndex
        if (activeIdx <= 0 || activeIdx >= count) return 0
        c.removeMediaItems(0, activeIdx)
        // R7DIAG_COMPLETED_PRUNED
        return activeIdx
    }

    private fun removeFutureItems(c: MediaController) {
        val count = c.mediaItemCount
        if (count <= 0) return
        val activeIdx = c.currentMediaItemIndex
        if (activeIdx < 0 || activeIdx >= count) return
        val firstFuture = activeIdx + 1
        if (firstFuture < count) {
            c.removeMediaItems(firstFuture, count)
        }
    }

    @JvmStatic
    fun setNextItem(
        context: Context,
        expectedCurrentGen: Long,
        gen: Long,
        uri: String,
        title: String,
        artist: String,
        album: String,
        artworkUri: String
    ) {
        mainHandler.post {
            if (expectedCurrentGen != currentGen || gen <= currentGen) return@post
            if (Uri.parse(uri).scheme !in listOf("content", "android.resource", "http", "https")) return@post
            val c = controller ?: return@post
            val count = c.mediaItemCount
            val activeIdx = c.currentMediaItemIndex
            if (count <= 0 || activeIdx < 0 || activeIdx >= count) return@post
            if (c.currentMediaItem?.mediaId != "whytify:$currentGen") return@post
            // Always preserve the currently playing item: prune only completed items before it
            // and stale future items after it.
            removeFutureItems(c)
            pruneCompletedItems(c)
            val metaBuilder = MediaMetadata.Builder()
                .setTitle(title)
                .setArtist(artist)
            if (album.isNotEmpty()) metaBuilder.setAlbumTitle(album)
            resolveArtworkUri(context.applicationContext, artworkUri)?.let { metaBuilder.setArtworkUri(it) }
            val item = MediaItem.Builder()
                .setMediaId("whytify:$gen")
                .setUri(Uri.parse(uri))
                .setMediaMetadata(metaBuilder.build())
                .build()
            c.addMediaItem(item)
            nextGen = gen
            nextRecoveryLoad = PendingLoad(
                gen = gen,
                uri = uri,
                playWhenReady = true,
                startMs = 0L,
                title = title,
                artist = artist,
                album = album,
                artworkUri = artworkUri,
            )
            // R7DIAG_NEXT_STAGED
        }
    }

    @JvmStatic
    fun clearNextItem() {
        mainHandler.post {
            nextGen = 0L
            nextRecoveryLoad = null
            val c = controller ?: return@post
            // Never remove the active item; clear only queued future items.
            removeFutureItems(c)
            pruneCompletedItems(c)
            // R7DIAG_NEXT_CLEARED
        }
    }

    @JvmStatic
    fun setBassBoost(strength: Int) {
        val clamped = strength.coerceIn(0, 1000)
        pendingBassStrength = clamped
        mainHandler.post { serviceRef.get()?.applyBassBoost(clamped) }
    }

    @JvmStatic
    fun shareText(context: Context, title: String, text: String) {
        mainHandler.post {
            if (text.isBlank()) return@post
            val send = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_SUBJECT, title)
                putExtra(Intent.EXTRA_TEXT, text)
            }
            val chooser = Intent.createChooser(send, title)
            val host = activityRef.get()
            if (host != null && !host.isFinishing && !host.isDestroyed) {
                host.startActivity(chooser)
            } else {
                chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(chooser)
            }
        }
    }

    @JvmStatic
    fun isIgnoringBatteryOptimizations(context: Context): Boolean {
        val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return false
        return try {
            pm.isIgnoringBatteryOptimizations(context.packageName)
        } catch (_: Exception) {
            false
        }
    }

    private fun resolveBatterySettingsIntent(context: Context): Intent? {
        val pm = context.packageManager
        val candidates = listOf(
            Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS),
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            ),
        )
        return candidates.firstOrNull { it.resolveActivity(pm) != null }
    }

    @JvmStatic
    fun canOpenBatterySettings(context: Context): Boolean {
        return resolveBatterySettingsIntent(context) != null
    }

    @JvmStatic
    fun openBatterySettings(context: Context): Boolean {
        val intent = resolveBatterySettingsIntent(context) ?: return false
        val host = activityRef.get()
        return try {
            if (host != null && !host.isFinishing && !host.isDestroyed) {
                host.startActivity(intent)
            } else {
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(intent)
            }
            true
        } catch (_: Exception) {
            false
        }
    }

    fun onSafPicked(uri: String, displayName: String) {
        nativeOnSafPicked(uri, displayName)
    }

    fun onBackupResult(requestId: Long, action: String, path: String, error: String) {
        nativeOnBackupResult(requestId, action, path, error)
    }

    @JvmStatic
    fun launchBackupPicker(
        context: Context,
        requestId: Long,
        action: String,
        stagedPath: String,
        filename: String,
    ) {
        mainHandler.post {
            val activity = activityRef.get()
            if (activity == null || activity.isFinishing || activity.isDestroyed) {
                nativeOnBackupResult(requestId, action, "", "picker_unavailable")
                return@post
            }
            val intent = Intent(activity, SafPickerActivity::class.java).apply {
                putExtra(SafPickerActivity.EXTRA_ACTION, action)
                putExtra(SafPickerActivity.EXTRA_REQUEST_ID, requestId)
                putExtra(SafPickerActivity.EXTRA_BACKUP_PATH, stagedPath)
                putExtra(SafPickerActivity.EXTRA_BACKUP_FILENAME, filename)
            }
            try {
                activity.startActivity(intent)
            } catch (_: Exception) {
                nativeOnBackupResult(requestId, action, "", "picker_unavailable")
            }
        }
    }
}
