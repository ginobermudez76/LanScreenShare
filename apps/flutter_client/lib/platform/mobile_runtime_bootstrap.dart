import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'android_native_channel.dart';

/// Initializes platform-specific mobile services (Android MulticastLock and
/// SurfaceTexture GPU registration) without breaking desktop or widget tests.
class MobileRuntimeBootstrap {
  const MobileRuntimeBootstrap._();

  static Future<void> initializeIfMobile({AndroidNativeChannel? androidChannel}) async {
    if (defaultTargetPlatform != TargetPlatform.android) {
      return;
    }
    final AndroidNativeChannel channel = androidChannel ?? const AndroidNativeChannel();
    try {
      await channel.acquireMulticastLock();
      await channel.registerGpuTexture(width: 1920, height: 1080);
    } on MissingPluginException {
      // Running inside headless widget tests without a native Android host.
    }
  }
}
