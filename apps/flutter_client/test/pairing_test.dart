import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/bridge/native_ffi_bridge.dart';
import 'package:lan_screen_share_client/main.dart';
import 'package:lan_screen_share_client/state/app_controller.dart';

const Map<String, Object?> _host = <String, Object?>{
  'name': 'PC-SALA',
  'ip_address': '192.168.1.50',
  'stream_port': 5001,
  'is_hosting': true,
  'is_wireless_display_receiver': false,
};

const Map<String, Object?> _codeStep = <String, Object?>{
  'challenge': <String, Object?>{
    'peer_name': 'PC-SALA',
    'peer_fingerprint': 'SHA256:HOST',
    'sas_code': '123-456',
  },
};

String _ok(Object? data) => jsonEncode(<String, Object?>{'ok': true, 'data': data});
String _failed(String error) => jsonEncode(<String, Object?>{'ok': false, 'error': error});

/// Plays the Rust core with one host on the network.
class _FakeCore implements FfiJsonTransport {
  String beginResponse = _ok(_codeStep);

  /// Completed by the test when the user of the host decides.
  final Completer<String> hostDecision = Completer<String>();
  final List<Map<String, Object?>> pairingCalls = <Map<String, Object?>>[];

  List<Object?> get pairingOps =>
      pairingCalls.map((Map<String, Object?> call) => call['op']).toList();

  @override
  String callJson(String requestJson) {
    final Object? op = (jsonDecode(requestJson) as Map<String, Object?>)['op'];
    return _ok(switch (op) {
      'list_discovered_devices' => <Object?>[_host],
      'list_trusted_devices' => <Object?>[],
      'register_video_texture' => <String, Object?>{'texture_id': 1},
      _ => null,
    });
  }

  @override
  Future<String> callJsonInBackground(String requestJson) async {
    final Map<String, Object?> request = jsonDecode(requestJson) as Map<String, Object?>;
    if (!(request['op']! as String).endsWith('_pairing')) {
      return callJson(requestJson);
    }
    pairingCalls.add(request);
    return switch (request['op']) {
      'begin_pairing' => beginResponse,
      'confirm_pairing' => hostDecision.future,
      _ => _ok(null),
    };
  }
}

Future<AppController> _pressConnect(WidgetTester tester, _FakeCore core) async {
  tester.view.physicalSize = const Size(1280, 800);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.resetPhysicalSize);
  final AppController controller = AppController(NativeFfiCoreBridge(core));
  await tester.pumpWidget(LanScreenShareApp(controller: controller));
  controller.startDiscovery();
  await tester.pump(const Duration(seconds: 1));
  await tester.pump();
  await tester.tap(find.text('Conectar'));
  await _settle(tester);
  return controller;
}

/// `pumpAndSettle` would advance the clock until snack bars are gone.
Future<void> _settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
  await tester.pump(const Duration(milliseconds: 300));
}

void main() {
  testWidgets('The host is trusted only after both users accept the code',
      (WidgetTester tester) async {
    final _FakeCore core = _FakeCore();
    final AppController controller = await _pressConnect(tester, core);
    expect(core.pairingCalls.single['ip'], '192.168.1.50');
    expect(core.pairingCalls.single['stream_port'], 5001);
    expect(find.text('123-456'), findsOneWidget);

    await tester.tap(find.text('Confirmar'));
    await _settle(tester);
    expect(find.textContaining('Esperando a que acepten'), findsOneWidget);

    core.hostDecision.complete(_ok(null));
    await _settle(tester);
    expect(find.byType(AlertDialog), findsNothing);
    expect(find.textContaining('PC-SALA es de confianza'), findsOneWidget);
    // There is no video yet, so the app must not pretend to be watching.
    expect(controller.isViewing, isFalse);
    controller.dispose();
  });

  testWidgets('Rejecting the code cancels the pairing', (WidgetTester tester) async {
    final _FakeCore core = _FakeCore();
    final AppController controller = await _pressConnect(tester, core);

    await tester.tap(find.text('Rechazar'));
    await _settle(tester);

    expect(core.pairingOps, <String>['begin_pairing', 'cancel_pairing']);
    expect(find.byType(AlertDialog), findsNothing);
    controller.dispose();
  });

  testWidgets('The dialog explains why the host declined', (WidgetTester tester) async {
    final _FakeCore core = _FakeCore();
    final AppController controller = await _pressConnect(tester, core);
    await tester.tap(find.text('Confirmar'));
    core.hostDecision.complete(_failed('Emparejamiento rechazado por el anfitrión.'));
    await _settle(tester);

    expect(find.text('Emparejamiento rechazado por el anfitrión.'), findsOneWidget);
    await tester.tap(find.text('Cerrar'));
    await _settle(tester);
    expect(find.byType(AlertDialog), findsNothing);
    controller.dispose();
  });

  testWidgets('An already trusted host needs no code', (WidgetTester tester) async {
    final _FakeCore core = _FakeCore()
      ..beginResponse = _ok(const <String, Object?>{'challenge': null});
    final AppController controller = await _pressConnect(tester, core);

    expect(find.byType(AlertDialog), findsNothing);
    expect(find.textContaining('PC-SALA es de confianza'), findsOneWidget);
    controller.dispose();
  });

  testWidgets('Failures are explained and never show a code', (WidgetTester tester) async {
    final _FakeCore core = _FakeCore()..beginResponse = _failed('pairing_host_unreachable');
    final AppController controller = await _pressConnect(tester, core);

    expect(find.byType(AlertDialog), findsNothing);
    expect(find.textContaining('No se pudo conectar con el equipo'), findsOneWidget);
    expect(find.text('Conectar'), findsOneWidget);
    controller.dispose();
  });
}
