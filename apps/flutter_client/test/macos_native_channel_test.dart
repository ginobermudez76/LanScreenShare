import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/platform/macos_native_channel.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const MethodChannel channel = MethodChannel(MacosNativeChannel.channelName);
  final List<MethodCall> calls = <MethodCall>[];

  setUp(() {
    calls.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (MethodCall call) async {
      calls.add(call);
      return call.method == 'registerVideoTexture' ? 7 : true;
    });
  });

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  test('MacosNativeChannel registers and releases CVPixelBuffer textures', () async {
    const MacosNativeChannel native = MacosNativeChannel();

    expect(await native.registerVideoTexture(), 7);
    expect(await native.releaseVideoTexture(7), isTrue);
    expect(calls.last.arguments, 7);
  });
}
