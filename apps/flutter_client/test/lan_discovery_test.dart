import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/bridge/core_bridge.dart';
import 'package:lan_screen_share_client/bridge/native_ffi_bridge.dart';
import 'package:lan_screen_share_client/main.dart';
import 'package:lan_screen_share_client/models/core_models.dart';
import 'package:lan_screen_share_client/state/app_controller.dart';

const Map<String, Object?> _host = <String, Object?>{
  'name': 'PC-SALA',
  'ip_address': '192.168.1.50',
  'stream_port': 5001,
  'is_hosting': true,
  'is_wireless_display_receiver': false,
};

const Map<String, Object?> _receiver = <String, Object?>{
  'name': 'TV-SALA',
  'ip_address': '192.168.1.60',
  'stream_port': 5001,
  'is_hosting': false,
  'is_wireless_display_receiver': true,
};

/// Plays the Rust core: the test decides which devices it has found.
class _FakeCore implements FfiJsonTransport {
  List<Map<String, Object?>> devices = <Map<String, Object?>>[];
  bool portBusy = false;
  final List<String> ops = <String>[];

  @override
  String callJson(String requestJson) {
    final String op = (jsonDecode(requestJson) as Map<String, Object?>)['op']! as String;
    ops.add(op);
    if (op == 'start_discovery' && portBusy) {
      return jsonEncode(<String, Object?>{'ok': false, 'error': 'puerto 5000 ocupado'});
    }
    final Object? data = switch (op) {
      'list_discovered_devices' => devices,
      'list_trusted_devices' => <Object?>[],
      'register_video_texture' => <String, Object?>{'texture_id': 1},
      _ => null,
    };
    return jsonEncode(<String, Object?>{'ok': true, 'data': data});
  }

  @override
  Future<String> callJsonInBackground(String requestJson) async => callJson(requestJson);
}

Future<AppController> _pumpApp(WidgetTester tester, _FakeCore core) async {
  tester.view.physicalSize = const Size(1280, 800);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.resetPhysicalSize);
  final AppController controller = AppController(NativeFfiCoreBridge(core));
  await tester.pumpWidget(LanScreenShareApp(controller: controller));
  controller.startDiscovery();
  await tester.pump();
  return controller;
}

void main() {
  testWidgets('Discovered hosts appear and disappear without user action',
      (WidgetTester tester) async {
    final _FakeCore core = _FakeCore();
    final AppController controller = await _pumpApp(tester, core);
    expect(find.textContaining('Todavía no se ha encontrado'), findsOneWidget);

    core.devices = <Map<String, Object?>>[_host, _receiver];
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(find.text('PC-SALA'), findsOneWidget);
    expect(find.text('TV-SALA'), findsOneWidget);
    expect(find.text('Conectar'), findsOneWidget);

    core.devices = <Map<String, Object?>>[];
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(find.text('PC-SALA'), findsNothing);

    controller.dispose();
    expect(core.ops.last, 'stop_discovery');
  });

  testWidgets('Connecting never shows an unverified SAS code', (WidgetTester tester) async {
    final _FakeCore core = _FakeCore()..devices = <Map<String, Object?>>[_host];
    final AppController controller = await _pumpApp(tester, core);
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();

    await tester.tap(find.text('Conectar'));
    await tester.pump();

    expect(find.textContaining('todavía no está disponible'), findsOneWidget);
    expect(find.byType(AlertDialog), findsNothing);
    expect(controller.isViewing, isFalse);
    controller.dispose();
  });

  testWidgets('A busy discovery port is reported and can be retried', (WidgetTester tester) async {
    final _FakeCore core = _FakeCore()..portBusy = true;
    final AppController controller = await _pumpApp(tester, core);
    expect(find.text('puerto 5000 ocupado'), findsOneWidget);

    core.portBusy = false;
    await tester.tap(find.text('Reintentar'));
    await tester.pump();
    expect(find.text('puerto 5000 ocupado'), findsNothing);
    controller.dispose();
  });

  test('The native bridge exposes no synthetic data', () {
    final NativeFfiCoreBridge bridge = NativeFfiCoreBridge(_FakeCore());

    expect(bridge.listDiscoveredDevices(), isEmpty);
    expect(bridge.listTrustedDevices(), isEmpty);
    expect(bridge.listCaptureSources(), isEmpty);
    expect(bridge.listFileTransfers(), isEmpty);
    expect(bridge.currentTelemetry().connectedViewers, 0);
    expect(
      () => bridge.computeSasChallenge(const DiscoveredDevice(name: 'X', ipAddress: '10.0.0.1')),
      throwsA(isA<PairingUnavailableException>()),
    );
    bridge.dispose();
  });
}
