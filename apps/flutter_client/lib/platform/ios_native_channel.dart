import 'package:flutter/services.dart';

/// Strongly-typed Flutter wrapper around `com.lanscreenshare/ios_native`
/// implemented in `AppDelegate.swift` (App Group Keychain, ReplayKit policy).
class IosNativeChannel {
  const IosNativeChannel({MethodChannel? channel})
      : _channel = channel ?? const MethodChannel(channelName);

  static const String channelName = 'com.lanscreenshare/ios_native';

  final MethodChannel _channel;

  Future<String?> getInstallationId() {
    return _channel.invokeMethod<String>('getInstallationId');
  }

  Future<String> getAppGroupId() async {
    final String? group = await _channel.invokeMethod<String>('getAppGroupId');
    return group ?? 'group.com.lanscreenshare';
  }

  Future<bool> isRemoteControlAllowed() async {
    final bool? allowed = await _channel.invokeMethod<bool>('isRemoteControlAllowed');
    return allowed ?? false;
  }
}
