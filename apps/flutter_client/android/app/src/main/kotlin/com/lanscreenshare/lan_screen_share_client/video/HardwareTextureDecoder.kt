package com.lanscreenshare.lan_screen_share_client.video

import android.media.MediaCodec
import android.media.MediaFormat
import android.view.Surface
import io.flutter.view.TextureRegistry

/**
 * Zero-copy H.264 hardware decoder backed by Flutter's [TextureRegistry.SurfaceTextureEntry].
 *
 * Decoded frames render directly onto the GPU [Surface]; Dart only composes
 * `Texture(textureId: id)` without copying raw pixels across the platform bridge.
 */
class HardwareTextureDecoder(private val textureRegistry: TextureRegistry) {
    private var textureEntry: TextureRegistry.SurfaceTextureEntry? = null
    private var surface: Surface? = null
    private var codec: MediaCodec? = null

    fun registerSurface(width: Int, height: Int): Long {
        release()
        val safeWidth = width.coerceAtLeast(16)
        val safeHeight = height.coerceAtLeast(16)
        val entry = textureRegistry.createSurfaceTexture()
        entry.surfaceTexture().setDefaultBufferSize(safeWidth, safeHeight)
        val targetSurface = Surface(entry.surfaceTexture())

        textureEntry = entry
        surface = targetSurface
        return entry.id()
    }

    fun configureH264Decoder(width: Int, height: Int) {
        val targetSurface = surface ?: return
        stopCodecOnly()

        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height)
        val decoder = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        decoder.configure(format, targetSurface, null, 0)
        decoder.start()
        codec = decoder
    }

    fun queueAnnexBFrame(nalu: ByteArray, presentationTimeUs: Long) {
        val decoder = codec ?: return
        val inputIndex = decoder.dequeueInputBuffer(5_000L)
        if (inputIndex >= 0) {
            val inputBuffer = decoder.getInputBuffer(inputIndex) ?: return
            inputBuffer.clear()
            inputBuffer.put(nalu)
            decoder.queueInputBuffer(inputIndex, 0, nalu.size, presentationTimeUs, 0)
        }
        drainOutputs(decoder)
    }

    private fun drainOutputs(decoder: MediaCodec) {
        val info = MediaCodec.BufferInfo()
        while (true) {
            val outIndex = decoder.dequeueOutputBuffer(info, 0L)
            if (outIndex < 0) {
                break
            }
            decoder.releaseOutputBuffer(outIndex, true)
        }
    }

    private fun stopCodecOnly() {
        codec?.runCatching {
            stop()
            release()
        }
        codec = null
    }

    fun release() {
        stopCodecOnly()
        surface?.release()
        surface = null
        textureEntry?.release()
        textureEntry = null
    }
}
