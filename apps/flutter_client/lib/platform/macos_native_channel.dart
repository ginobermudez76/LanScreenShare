import 'package:flutter/services.dart';

/// Strongly-typed Flutter wrapper around `com.lanscreenshare/macos_native`
/// implemented in `MacosNativeChannel.swift` (`CVPixelBuffer` textures).
class MacosNativeChannel {
  const MacosNativeChannel({MethodChannel? channel})
      : _channel = channel ?? const MethodChannel(channelName);

  static const String channelName = 'com.lanscreenshare/macos_native';

  final MethodChannel _channel;

  Future<int> registerVideoTexture() async {
    final int? textureId = await _channel.invokeMethod<int>('registerVideoTexture');
    return textureId ?? -1;
  }

  Future<bool> releaseVideoTexture(int textureId) async {
    final bool? released = await _channel.invokeMethod<bool>('releaseVideoTexture', textureId);
    return released ?? false;
  }
}
