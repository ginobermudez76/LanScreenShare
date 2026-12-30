import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/platform/ios_native_channel.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const MethodChannel channel = MethodChannel(IosNativeChannel.channelName);

  setUp(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (MethodCall call) async {
      switch (call.method) {
        case 'getInstallationId':
          return 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee';
        case 'getAppGroupId':
          return 'group.com.lanscreenshare';
        case 'isRemoteControlAllowed':
          return false;
        default:
          return null;
      }
    });
  });

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  test('IosNativeChannel returns installation id, App Group and false remote control policy',
      () async {
    const IosNativeChannel native = IosNativeChannel();

    expect(await native.getInstallationId(), 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee');
    expect(await native.getAppGroupId(), 'group.com.lanscreenshare');
    expect(await native.isRemoteControlAllowed(), isFalse);
  });
}
