package com.lanscreenshare.lan_screen_share_client

import com.lanscreenshare.lan_screen_share_client.audio.LowLatencyAudioBridge
import com.lanscreenshare.lan_screen_share_client.capture.ScreenCaptureForegroundService
import com.lanscreenshare.lan_screen_share_client.input.RemoteControlAccessibilityService
import com.lanscreenshare.lan_screen_share_client.security.AndroidIdentityKeyStore
import com.lanscreenshare.lan_screen_share_client.video.HardwareTextureDecoder
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * Main FlutterActivity exposing Android native adapters over a single typed MethodChannel.
 */
class MainActivity : FlutterActivity() {
    companion object {
        private const val CHANNEL_NAME = "com.lanscreenshare/android_native"
    }

    private var textureDecoder: HardwareTextureDecoder? = null
    private var audioBridge: LowLatencyAudioBridge? = null
    private var keyStore: AndroidIdentityKeyStore? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        textureDecoder = HardwareTextureDecoder(flutterEngine.renderer)
        audioBridge = LowLatencyAudioBridge(applicationContext)
        keyStore = AndroidIdentityKeyStore(applicationContext)

        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL_NAME)
            .setMethodCallHandler(::handleMethodCall)
    }

    private fun handleMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "registerGpuTexture" -> {
                val width = call.argument<Int>("width") ?: 1920
                val height = call.argument<Int>("height") ?: 1080
                val textureId = textureDecoder?.registerSurface(width, height) ?: -1L
                result.success(textureId)
            }
            "releaseGpuTexture" -> {
                textureDecoder?.release()
                result.success(null)
            }
            "getInstallationId" -> result.success(keyStore?.getOrCreateInstallationId())
            "isAccessibilityEnabled" -> result.success(RemoteControlAccessibilityService.isEnabled())
            "acquireMulticastLock" -> result.success(audioBridge?.acquireMulticastLock() ?: false)
            "releaseMulticastLock" -> {
                audioBridge?.releaseMulticastLock()
                result.success(null)
            }
            "resolveForegroundServiceTypes" -> {
                val includeMic = call.argument<Boolean>("includeMicrophone") ?: false
                val types = ScreenCaptureForegroundService.resolveForegroundServiceTypes(
                    applicationContext,
                    includeMic
                )
                result.success(types)
            }
            else -> result.notImplemented()
        }
    }

    override fun onDestroy() {
        textureDecoder?.release()
        audioBridge?.release()
        super.onDestroy()
    }
}
