import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/bridge/core_bridge.dart';
import 'package:lan_screen_share_client/main.dart';
import 'package:lan_screen_share_client/models/core_models.dart';
import 'package:lan_screen_share_client/state/app_controller.dart';

void main() {
  testWidgets('Manual IP connection opens SAS modal and transitions to Viewer', (WidgetTester tester) async {
    final InMemoryCoreBridge bridge = InMemoryCoreBridge();
    final AppController controller = AppController(bridge);
    addTearDown(controller.dispose);

    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    await tester.pumpWidget(LanScreenShareApp(controller: controller));

    await tester.enterText(find.byKey(const Key('manual_ip_field')), '192.168.1.99');
    await tester.tap(find.byKey(const Key('add_ip_button')));
    await tester.pumpAndSettle();

    expect(find.text('Manual (192.168.1.99)'), findsOneWidget);

    await tester.tap(find.text('Conectar').last);
    await tester.pumpAndSettle();
    expect(find.text('482-915'), findsOneWidget);

    await tester.tap(find.text('Confirmar'));
    await tester.pumpAndSettle();
    expect(find.textContaining('TextureId #1'), findsOneWidget);

    await tester.enterText(find.byKey(const Key('clipboard_field')), 'hola mundo');
    await tester.tap(find.byKey(const Key('send_clipboard_button')));
    await tester.pump();
    expect(bridge.lastClipboardSent, 'hola mundo');
  });

  testWidgets('Settings view switches preset and displays AGPL-3.0-only notice', (WidgetTester tester) async {
    final AppController controller = AppController(InMemoryCoreBridge());
    addTearDown(controller.dispose);

    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    await tester.pumpWidget(LanScreenShareApp(controller: controller));

    await tester.tap(find.text('Ajustes'));
    await tester.pumpAndSettle();

    expect(find.textContaining('AGPL-3.0-only'), findsOneWidget);
    expect(find.text('No disponible'), findsOneWidget);
    await tester.tap(find.text('Velocidad'));
    await tester.pumpAndSettle();
    expect(controller.settings.preset, TransmissionPreset.speed);
  });

  testWidgets('Trusted devices view revokes device and Wireless Display toggles mode', (WidgetTester tester) async {
    final AppController controller = AppController(InMemoryCoreBridge());
    addTearDown(controller.dispose);

    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    await tester.pumpWidget(LanScreenShareApp(controller: controller));

    await tester.tap(find.text('Confianza'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Revocar'));
    await tester.pumpAndSettle();
    expect(find.text('Revocado'), findsOneWidget);

    await tester.tap(find.text('Monitor'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('2560x1440 @ 120Hz'));
    await tester.pumpAndSettle();
    expect(find.text('Activa: 2560x1440 @ 120Hz'), findsOneWidget);

    await tester.tap(find.byKey(const Key('stop_wireless_display_button')));
    await tester.pumpAndSettle();
    expect(find.text('Inactiva'), findsOneWidget);
  });
}
