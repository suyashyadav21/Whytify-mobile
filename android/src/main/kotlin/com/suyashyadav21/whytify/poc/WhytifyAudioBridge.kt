package com.suyashyadav21.whytify.poc

import android.Manifest
import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.MoreExecutors

object WhytifyAudioBridge {
    private const val STATE_IDLE = 0
    private const val STATE_LOADING = 1
    private const val STATE_PLAYING = 2
    private const val STATE_PAUSED = 3
    private const val STATE_ENDED = 4

    private val mainHandler = Handler(Looper.getMainLooper())
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var controller: MediaController? = null
    private var currentGen: Long = 0L
    private var pendingLoad: PendingLoad? = null
    private var polling = false

    private data class PendingLoad(
        val gen: Long,
        val uri: String,
        val playWhenReady: Boolean,
        val startMs: Long,
        val title: String,
        val artist: String
    )

    @JvmStatic
    external fun nativeOnState(gen: Long, state: Int, durationMs: Long)

    @JvmStatic
    external fun nativeOnPosition(gen: Long, posMs: Long)

    @JvmStatic
    external fun nativeOnError(gen: Long, message: String)

    @JvmStatic
    external fun nativeOnSafPicked(uri: String, displayName: String)

    private val positionTicker = object : Runnable {
        override fun run() {
            val c = controller ?: return
            if (c.isPlaying || (c.playWhenReady && c.playbackState == Player.STATE_READY)) {
                nativeOnPosition(currentGen, c.currentPosition.coerceAtLeast(0L))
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
        override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_READY && controller?.playWhenReady == true) {
                startTicker()
            } else if (playbackState == Player.STATE_ENDED || playbackState == Player.STATE_IDLE) {
                stopTicker()
            }
            emitState()
        }

        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            android.util.Log.d("WhytifyBridge", "onPlayWhenReadyChanged gen=$currentGen pwr=$playWhenReady reason=$reason")
            if (playWhenReady) startTicker() else stopTicker()
            emitState()
        }

        override fun onIsPlayingChanged(isPlaying: Boolean) {
            if (isPlaying) startTicker() else stopTicker()
            emitState()
        }

        override fun onPlayerError(error: PlaybackException) {
            stopTicker()
            nativeOnError(currentGen, error.errorCodeName + ": " + (error.message ?: "Playback error"))
        }
    }

    private fun emitState() {
        val c = controller ?: return
        val dur = c.duration.let { if (it > 0) it else 0L }
        val state = when (c.playbackState) {
            Player.STATE_IDLE -> STATE_IDLE
            Player.STATE_BUFFERING -> STATE_LOADING
            Player.STATE_ENDED -> STATE_ENDED
            Player.STATE_READY -> if (c.playWhenReady) STATE_PLAYING else STATE_PAUSED
            else -> STATE_IDLE
        }
        android.util.Log.d("WhytifyBridge", "emitState gen=$currentGen pb=${c.playbackState} pwr=${c.playWhenReady} playing=${c.isPlaying} state=$state dur=$dur")
        nativeOnState(currentGen, state, dur)
        nativeOnPosition(currentGen, c.currentPosition.coerceAtLeast(0L))
    }

    private fun ensureController(context: Context) {
        if (controller != null || controllerFuture != null) return
        val appCtx = context.applicationContext
        val token = SessionToken(appCtx, ComponentName(appCtx, WhytifyMediaService::class.java))
        val future = MediaController.Builder(appCtx, token).buildAsync()
        controllerFuture = future
        future.addListener({
            try {
                val c = future.get()
                controller = c
                c.addListener(playerListener)
                pendingLoad?.let { load ->
                    pendingLoad = null
                    applyLoad(c, load)
                }
            } catch (e: Exception) {
                nativeOnError(currentGen, e.message ?: "MediaController connect failed")
                controllerFuture = null
            }
        }, ContextCompat.getMainExecutor(appCtx))
    }

    private fun applyLoad(c: MediaController, load: PendingLoad) {
        currentGen = load.gen
        val metadata = MediaMetadata.Builder()
            .setTitle(load.title)
            .setArtist(load.artist)
            .build()
        val item = MediaItem.Builder()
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
        artist: String
    ) {
        mainHandler.post {
            requestNotificationPermission(context)
            ensureController(context)
            val req = PendingLoad(gen, uri, playWhenReady, startMs, title, artist)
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
            ensureController(context)
            controller?.play()
        }
    }

    @JvmStatic
    fun pause() {
        mainHandler.post {
            controller?.pause()
        }
    }

    @JvmStatic
    fun seekTo(posMs: Long) {
        mainHandler.post {
            controller?.seekTo(posMs.coerceAtLeast(0L))
            controller?.let {
                nativeOnPosition(currentGen, it.currentPosition.coerceAtLeast(0L))
            }
        }
    }

    @JvmStatic
    fun stopAndRelease() {
        mainHandler.post {
            stopTicker()
            controller?.stop()
            controller?.clearMediaItems()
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

    @JvmStatic
    fun evalJs(context: Context, script: String) {
        mainHandler.post {
            val activity = context as? Activity ?: return@post
            val webView = findWebView(activity.window?.decorView) ?: return@post
            webView.evaluateJavascript(script, null)
        }
    }

    fun onSafPicked(uri: String, displayName: String) {
        nativeOnSafPicked(uri, displayName)
    }
}
