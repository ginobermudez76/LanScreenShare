import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:lan_screen_share_client/bridge/bridge_factory.dart';
import 'package:lan_screen_share_client/bridge/core_bridge.dart';
import 'package:lan_screen_share_client/bridge/native_ffi_bridge.dart';
import 'package:lan_screen_share_client/models/core_models.dart';

class _FakeFfiTransport implements FfiJsonTransport {
  final List<String> calls = <String>[];

  @override
  String callJson(String requestJson) {
    calls.add(requestJson);
    final Map<String, Object?> req = jsonDecode(requestJson) as Map<String, Object?>;
    final String op = req['op'] as String;
    if (op == 'get_corresponding_source') {
      return jsonEncode(<String, Object?>{
        'ok': true,
        'data': <String, Object?>{
          'spdx_license': 'AGPL-3.0-only',
          'version': '0.1.0',
          'repository_url': 'https://github.com/ginobermudez76/LanScreenShare',
        },
      });
    }
    if (op == 'add_manual_ip') {
      return jsonEncode(<String, Object?>{
        'ok': true,
        'data': <String, Object?>{
          'name': 'Manual (192.168.1.55)',
          'ip_address': '192.168.1.55',
          'stream_port': 5001,
          'is_hosting': false,
          'is_wireless_display_receiver': false,
        },
      });
    }
    if (op == 'register_video_texture') {
      return jsonEncode(<String, Object?>{
        'ok': true,
        'data': <String, Object?>{'texture_id': 77},
      });
    }
    return jsonEncode(<String, Object?>{'ok': false, 'error': 'unsupported_op'});
  }
}

void main() {
  test('NativeFfiCoreBridge decodes corresponding source, manual IP, and texture ID', () {
    final _FakeFfiTransport transport = _FakeFfiTransport();
    final NativeFfiCoreBridge bridge = NativeFfiCoreBridge(transport);

    final CorrespondingSourceInfo source = bridge.correspondingSource();
    expect(source.spdxLicense, 'AGPL-3.0-only');

    final DiscoveredDevice device = bridge.addManualEndpoint(
      const ManualEndpoint(ipAddress: '192.168.1.55'),
    );
    expect(device.ipAddress, '192.168.1.55');
    expect(bridge.registerVideoTexture(1920, 1080), 77);
    expect(transport.calls.length, 3);
  });

  test('CoreBridgeFactory falls back to InMemoryCoreBridge in headless tests', () {
    final CoreBridge bridge = CoreBridgeFactory.create();
    expect(bridge.correspondingSource().spdxLicense, 'AGPL-3.0-only');
    bridge.dispose();
  });
}
