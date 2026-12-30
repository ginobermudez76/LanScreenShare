import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/bridge/core_bridge.dart';
import 'package:lan_screen_share_client/main.dart';
import 'package:lan_screen_share_client/state/app_controller.dart';
import 'package:lan_screen_share_client/views/mobile_host_view.dart';
import 'package:lan_screen_share_client/views/touch_viewer_view.dart';

void main() {
  testWidgets('Compact shell renders TouchViewerView with pinch-zoom and modifier bar',
      (WidgetTester tester) async {
    final AppController controller = AppController(InMemoryCoreBridge());
    addTearDown(controller.dispose);

    tester.view.physicalSize = const Size(420, 840);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    await tester.pumpWidget(LanScreenShareApp(controller: controller));

    await tester.tap(find.text('Visor'));
    await tester.pumpAndSettle();

    expect(find.byType(TouchViewerView), findsOneWidget);
    expect(find.byKey(const Key('touch_interactive_viewer')), findsOneWidget);

    await tester.tap(find.text('Trackpad'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Trackpad ·'), findsOneWidget);

    await tester.tap(find.text('Ctrl'));
    await tester.pumpAndSettle();
    expect(find.text('Ctrl'), findsOneWidget);
  });

  testWidgets('MobileHostView toggles broadcast and shows explicit iOS remote control policy',
      (WidgetTester tester) async {
    final AppController controller = AppController(InMemoryCoreBridge());
    addTearDown(controller.dispose);

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MobileHostView(
            controller: controller,
            platformOverride: TargetPlatform.iOS,
          ),
        ),
      ),
    );

    expect(find.textContaining('Deshabilitado por política de iOS'), findsOneWidget);

    await tester.tap(find.byKey(const Key('mobile_broadcast_button')));
    await tester.pumpAndSettle();
    expect(controller.isHosting, isTrue);

    await tester.tap(find.byKey(const Key('mobile_microphone_switch')));
    await tester.pumpAndSettle();
    expect(find.text('ReplayKit .audioMic'), findsOneWidget);
  });
}
