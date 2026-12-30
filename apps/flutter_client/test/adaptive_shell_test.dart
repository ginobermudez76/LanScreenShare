import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/bridge/core_bridge.dart';
import 'package:lan_screen_share_client/main.dart';
import 'package:lan_screen_share_client/state/app_controller.dart';

void main() {
  testWidgets('AdaptiveShell uses NavigationRail on expanded desktop width', (WidgetTester tester) async {
    final AppController controller = AppController(InMemoryCoreBridge());
    addTearDown(controller.dispose);

    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    await tester.pumpWidget(LanScreenShareApp(controller: controller));

    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.byType(NavigationBar), findsNothing);
  });

  testWidgets('AdaptiveShell switches to NavigationBar on compact mobile width', (WidgetTester tester) async {
    final AppController controller = AppController(InMemoryCoreBridge());
    addTearDown(controller.dispose);

    tester.view.physicalSize = const Size(420, 840);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    await tester.pumpWidget(LanScreenShareApp(controller: controller));

    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.byType(NavigationRail), findsNothing);
  });
}
