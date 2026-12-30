package com.suyashyadav21.whytify.poc

import android.app.PendingIntent
import android.content.Intent
import android.media.audiofx.BassBoost
import android.media.audiofx.Equalizer
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommands
import kotlin.math.ln
import kotlin.math.roundToInt

class WhytifyMediaService : MediaSessionService() {
    private var mediaSession: MediaSession? = null
    private var exoPlayer: ExoPlayer? = null
    private var equalizer: Equalizer? = null
    private var bassBoost: BassBoost? = null
    private var attachedSessionId: Int = C.AUDIO_SESSION_ID_UNSET
    private var eqGainsDb: IntArray = IntArray(10)
    private var bassStrength: Int = 0
    private var warnedEqUnsupported: Boolean = false
    private var warnedBassUnsupported: Boolean = false

    private val eqCenterHz = intArrayOf(32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000)

    private fun releaseEffects() {
        try { equalizer?.release() } catch (_: Exception) {}
        equalizer = null
        try { bassBoost?.release() } catch (_: Exception) {}
        bassBoost = null
        attachedSessionId = C.AUDIO_SESSION_ID_UNSET
    }

    fun applyEqualizer(gainsDb: IntArray) {
        eqGainsDb = gainsDb.copyOf()
        val allZero = eqGainsDb.all { it == 0 }
        if (allZero) {
            try { equalizer?.release() } catch (_: Exception) {}
            equalizer = null
            if (bassBoost == null) attachedSessionId = C.AUDIO_SESSION_ID_UNSET
            return
        }
        val player = exoPlayer ?: return
        val sessionId = player.audioSessionId
        if (sessionId == C.AUDIO_SESSION_ID_UNSET || sessionId == 0) {
            if (attachedSessionId != C.AUDIO_SESSION_ID_UNSET) releaseEffects()
            return
        }
        if (attachedSessionId != sessionId) {
            releaseEffects()
            attachedSessionId = sessionId
        }
        try {
            val eq = equalizer ?: Equalizer(0, sessionId).also { equalizer = it }
            val range = eq.bandLevelRange
            val minMb = range[0].toInt()
            val maxMb = range[1].toInt()
            val bands = eq.numberOfBands.toInt()
            val logRef = DoubleArray(eqCenterHz.size) { ln(eqCenterHz[it].toDouble()) }
            for (b in 0 until bands) {
                val hz = eq.getCenterFreq(b.toShort()) / 1000
                val db = when {
                    hz <= eqCenterHz.first() -> eqGainsDb.first().toDouble()
                    hz >= eqCenterHz.last() -> eqGainsDb.last().toDouble()
                    else -> {
                        val target = ln(hz.toDouble())
                        var v = eqGainsDb.last().toDouble()
                        for (i in 0 until eqCenterHz.size - 1) {
                            if (target >= logRef[i] && target <= logRef[i + 1]) {
                                val t = (target - logRef[i]) / (logRef[i + 1] - logRef[i])
                                v = eqGainsDb[i] * (1.0 - t) + eqGainsDb[i + 1] * t
                                break
                            }
                        }
                        v
                    }
                }
                val mb = (db * 100.0).roundToInt().coerceIn(minMb, maxMb).toShort()
                eq.setBandLevel(b.toShort(), mb)
            }
            eq.enabled = true
        } catch (e: Exception) {
            try { equalizer?.release() } catch (_: Exception) {}
            equalizer = null
            if (!warnedEqUnsupported) {
                warnedEqUnsupported = true
                Log.w("WhytifyService", "Equalizer unavailable: ${e.javaClass.simpleName}")
            }
        }
    }

    fun applyBassBoost(strength: Int) {
        bassStrength = strength.coerceIn(0, 1000)
        if (bassStrength == 0) {
            try { bassBoost?.release() } catch (_: Exception) {}
            bassBoost = null
            if (equalizer == null) attachedSessionId = C.AUDIO_SESSION_ID_UNSET
            return
        }
        val player = exoPlayer ?: return
        val sessionId = player.audioSessionId
        if (sessionId == C.AUDIO_SESSION_ID_UNSET || sessionId == 0) {
            if (attachedSessionId != C.AUDIO_SESSION_ID_UNSET) releaseEffects()
            return
        }
        if (attachedSessionId != sessionId) {
            releaseEffects()
            attachedSessionId = sessionId
        }
        try {
            val bb = bassBoost ?: BassBoost(0, sessionId).also { bassBoost = it }
            if (bb.strengthSupported) {
                bb.setStrength(bassStrength.toShort())
            }
            bb.enabled = true
        } catch (e: Exception) {
            try { bassBoost?.release() } catch (_: Exception) {}
            bassBoost = null
            if (!warnedBassUnsupported) {
                warnedBassUnsupported = true
                Log.w("WhytifyService", "BassBoost unavailable: ${e.javaClass.simpleName}")
            }
        }
    }
    @OptIn(UnstableApi::class)
    override fun onCreate() {
        super.onCreate()
        if (BuildConfig.DEBUG) android.util.Log.i("WhytifyService", "created instance=${System.identityHashCode(this)}")
        val audioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        val player = ExoPlayer.Builder(this)
            .setAudioAttributes(audioAttributes, /* handleAudioFocus = */ true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_LOCAL)
            .build()
        exoPlayer = player
        player.addListener(object : Player.Listener {
            override fun onAudioSessionIdChanged(audioSessionId: Int) {
                if (audioSessionId != attachedSessionId) {
                    releaseEffects()
                    if (eqGainsDb.any { it != 0 }) applyEqualizer(eqGainsDb)
                    if (bassStrength > 0) applyBassBoost(bassStrength)
                }
            }
        })
        WhytifyAudioBridge.registerService(this)

        val launchIntent = packageManager.getLaunchIntentForPackage(packageName)
            ?: Intent().setClassName(packageName, "dev.dioxus.main.MainActivity")
        launchIntent.action = WhytifyAudioBridge.ACTION_OPEN_NOW_PLAYING
        launchIntent.flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP

        val sessionActivityPendingIntent = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        val forwardingPlayer = object : ForwardingPlayer(player) {
            override fun getAvailableCommands(): Player.Commands {
                val builder = super.getAvailableCommands().buildUpon()
                if (WhytifyAudioBridge.canSeekNext) {
                    builder.add(Player.COMMAND_SEEK_TO_NEXT)
                    builder.add(Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM)
                }
                if (WhytifyAudioBridge.canSeekPrev) {
                    builder.add(Player.COMMAND_SEEK_TO_PREVIOUS)
                    builder.add(Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM)
                }
                return builder.build()
            }

            override fun isCommandAvailable(command: Int): Boolean {
                return when (command) {
                    Player.COMMAND_SEEK_TO_NEXT,
                    Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> WhytifyAudioBridge.canSeekNext
                    Player.COMMAND_SEEK_TO_PREVIOUS,
                    Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> WhytifyAudioBridge.canSeekPrev
                    else -> super.isCommandAvailable(command)
                }
            }

            override fun seekToNext() {
                WhytifyAudioBridge.onTransportNext()
            }

            override fun seekToNextMediaItem() {
                WhytifyAudioBridge.onTransportNext()
            }

            override fun seekToPrevious() {
                WhytifyAudioBridge.onTransportPrev()
            }

            override fun seekToPreviousMediaItem() {
                WhytifyAudioBridge.onTransportPrev()
            }

            override fun play() {
                if (wrappedPlayer.mediaItemCount == 0) {
                    WhytifyAudioBridge.onTransportPlay()
                } else {
                    super.play()
                }
            }
        }

        mediaSession = MediaSession.Builder(this, forwardingPlayer)
            .setSessionActivity(sessionActivityPendingIntent)
            .setCallback(object : MediaSession.Callback {
                override fun onConnect(
                    session: MediaSession,
                    controller: MediaSession.ControllerInfo,
                ): MediaSession.ConnectionResult {
                    return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                        .setAvailableSessionCommands(SessionCommands.EMPTY)
                        .build()
                }
            })
            .build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? {
        return mediaSession
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Controlled real session/service loss for local debug acceptance tests only.
        if (BuildConfig.DEBUG && intent?.action == "$packageName.TEST_DROP_SESSION") {
            releaseEffects()
            WhytifyAudioBridge.registerService(null)
            mediaSession?.run { player.release(); release() }
            exoPlayer = null
            mediaSession = null
            stopSelf()
            return START_NOT_STICKY
        }
        return super.onStartCommand(intent, flags, startId)
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        val player = mediaSession?.player
        if (WhytifyAudioBridge.shouldStopOnTaskRemoved(this)) {
            val capturedPosMs = try {
                player?.currentPosition?.coerceAtLeast(0L) ?: 0L
            } catch (_: Exception) {
                0L
            }
            // Capture position and notify Rust before stopping ExoPlayer so delayed STOPPED
            // callbacks cannot overwrite the saved position with zero.
            WhytifyAudioBridge.handleTaskRemovedFromService(capturedPosMs)
            currentWakeMode = C.WAKE_MODE_NONE
            try {
                exoPlayer?.setWakeMode(C.WAKE_MODE_NONE)
            } catch (_: Exception) {
            }
            releaseEffects()
            try {
                exoPlayer?.playWhenReady = false
                exoPlayer?.stop()
                exoPlayer?.clearMediaItems()
            } catch (_: Exception) {
            }
            try {
                stopForeground(STOP_FOREGROUND_REMOVE)
            } catch (_: Exception) {
            }
            stopSelf()
            return
        }
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0) {
            stopSelf()
        }
    }

    private var currentWakeMode: Int = C.WAKE_MODE_LOCAL

    @OptIn(UnstableApi::class)
    fun updateWakeMode(useNetwork: Boolean, keepAwake: Boolean = true) {
        val target = when {
            !keepAwake -> C.WAKE_MODE_NONE
            useNetwork -> C.WAKE_MODE_NETWORK
            else -> C.WAKE_MODE_LOCAL
        }
        if (currentWakeMode == target) return
        currentWakeMode = target
        try {
            exoPlayer?.setWakeMode(target)
        } catch (e: Exception) {
            Log.w("WhytifyService", "setWakeMode failed: ${e.javaClass.simpleName}")
        }
    }

    // R7DIAG_SERVICE_DUMP

    @OptIn(UnstableApi::class)
    override fun onDestroy() {
        if (BuildConfig.DEBUG) android.util.Log.i("WhytifyService", "destroyed instance=${System.identityHashCode(this)}")
        currentWakeMode = C.WAKE_MODE_NONE
        try { exoPlayer?.setWakeMode(C.WAKE_MODE_NONE) } catch (_: Exception) {}
        releaseEffects()
        WhytifyAudioBridge.registerService(null)
        mediaSession?.run {
            player.release()
            release()
            mediaSession = null
        }
        exoPlayer = null
        super.onDestroy()
    }
}
