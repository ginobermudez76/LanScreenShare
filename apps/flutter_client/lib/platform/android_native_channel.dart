import 'package:flutter/services.dart';

/// Strongly-typed Flutter wrapper around `com.lanscreenshare/android_native`
/// implemented in `MainActivity.kt` (MediaCodec SurfaceTexture, AndroidKeyStore,
/// MulticastLock, ForegroundService, AccessibilityService).
class AndroidNativeChannel {
  const AndroidNativeChannel({MethodChannel? channel})
      : _channel = channel ?? const MethodChannel(channelName);

  static const String channelName = 'com.lanscreenshare/android_native';

  final MethodChannel _channel;

  Future<int> registerGpuTexture({required int width, required int height}) async {
    final int? textureId = await _channel.invokeMethod<int>(
      'registerGpuTexture',
      <String, int>{'width': width, 'height': height},
    );
    return textureId ?? -1;
  }

  Future<void> releaseGpuTexture() async {
    await _channel.invokeMethod<void>('releaseGpuTexture');
  }

  Future<String?> getInstallationId() {
    return _channel.invokeMethod<String>('getInstallationId');
  }

  Future<bool> isAccessibilityEnabled() async {
    final bool? enabled = await _channel.invokeMethod<bool>('isAccessibilityEnabled');
    return enabled ?? false;
  }

  Future<bool> acquireMulticastLock() async {
    final bool? acquired = await _channel.invokeMethod<bool>('acquireMulticastLock');
    return acquired ?? false;
  }

  Future<void> releaseMulticastLock() async {
    await _channel.invokeMethod<void>('releaseMulticastLock');
  }

  Future<int> resolveForegroundServiceTypes({required bool includeMicrophone}) async {
    final int? mask = await _channel.invokeMethod<int>(
      'resolveForegroundServiceTypes',
      <String, bool>{'includeMicrophone': includeMicrophone},
    );
    return mask ?? 0;
  }
}
