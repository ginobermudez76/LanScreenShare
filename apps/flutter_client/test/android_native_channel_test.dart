import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/platform/android_native_channel.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const MethodChannel channel = MethodChannel(AndroidNativeChannel.channelName);
  final List<MethodCall> recordedCalls = <MethodCall>[];

  setUp(() {
    recordedCalls.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (MethodCall call) async {
      recordedCalls.add(call);
      switch (call.method) {
        case 'registerGpuTexture':
          return 42;
        case 'getInstallationId':
          return '11111111-2222-4333-8444-555555555555';
        case 'isAccessibilityEnabled':
          return true;
        case 'acquireMulticastLock':
          return true;
        case 'resolveForegroundServiceTypes':
          final Map<Object?, Object?> args = call.arguments as Map<Object?, Object?>;
          return args['includeMicrophone'] == true ? 160 : 32;
        default:
          return null;
      }
    });
  });

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  test('AndroidNativeChannel marshals GPU texture, keystore, multicast and FGS calls', () async {
    const AndroidNativeChannel native = AndroidNativeChannel();

    expect(await native.registerGpuTexture(width: 1920, height: 1080), 42);
    expect(await native.getInstallationId(), '11111111-2222-4333-8444-555555555555');
    expect(await native.isAccessibilityEnabled(), isTrue);
    expect(await native.acquireMulticastLock(), isTrue);
    expect(await native.resolveForegroundServiceTypes(includeMicrophone: false), 32);
    expect(await native.resolveForegroundServiceTypes(includeMicrophone: true), 160);
    await native.releaseMulticastLock();
    await native.releaseGpuTexture();

    expect(recordedCalls.length, 8);
  });
}
