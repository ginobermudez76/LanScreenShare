package com.lanscreenshare.lan_screen_share_client.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioTrack
import android.media.projection.MediaProjection
import android.net.wifi.WifiManager

/**
 * Low-latency PCM16 playback (LSA1), AudioPlaybackCapture configuration (API 29+),
 * and WifiManager.MulticastLock lifecycle for UDP 5000 LAN discovery.
 */
class LowLatencyAudioBridge(private val context: Context) {
    private var audioTrack: AudioTrack? = null
    private var multicastLock: WifiManager.MulticastLock? = null

    fun startPlayback(sampleRateHz: Int = 48_000, channels: Int = 2) {
        stopPlayback()
        val channelMask = if (channels <= 1) {
            AudioFormat.CHANNEL_OUT_MONO
        } else {
            AudioFormat.CHANNEL_OUT_STEREO
        }
        val minBuffer = AudioTrack.getMinBufferSize(
            sampleRateHz,
            channelMask,
            AudioFormat.ENCODING_PCM_16BIT
        ).coerceAtLeast(2048)

        val track = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                    .build()
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(sampleRateHz)
                    .setChannelMask(channelMask)
                    .build()
            )
            .setBufferSizeInBytes(minBuffer)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
            .build()

        track.play()
        audioTrack = track
    }

    fun writePcm16(pcmBytes: ByteArray): Int {
        val track = audioTrack ?: return 0
        return track.write(pcmBytes, 0, pcmBytes.size, AudioTrack.WRITE_NON_BLOCKING)
    }

    fun stopPlayback() {
        audioTrack?.runCatching {
            stop()
            release()
        }
        audioTrack = null
    }

    fun buildPlaybackCaptureConfig(projection: MediaProjection): AudioPlaybackCaptureConfiguration {
        return AudioPlaybackCaptureConfiguration.Builder(projection)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            .addMatchingUsage(AudioAttributes.USAGE_GAME)
            .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            .build()
    }

    fun acquireMulticastLock(): Boolean {
        if (multicastLock?.isHeld == true) {
            return true
        }
        val wifi = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            ?: return false
        val lock = wifi.createMulticastLock("lanscreenshare_udp_5000").apply {
            setReferenceCounted(false)
            acquire()
        }
        multicastLock = lock
        return lock.isHeld
    }

    fun releaseMulticastLock() {
        multicastLock?.runCatching {
            if (isHeld) {
                release()
            }
        }
        multicastLock = null
    }

    fun release() {
        stopPlayback()
        releaseMulticastLock()
    }
}
