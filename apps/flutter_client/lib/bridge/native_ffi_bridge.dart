import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import '../models/core_models.dart';
import 'core_bridge.dart';

typedef _AllocNative = Pointer<Uint8> Function(IntPtr len);
typedef _AllocDart = Pointer<Uint8> Function(int len);
typedef _DeallocNative = Void Function(Pointer<Uint8> ptr, IntPtr len);
typedef _DeallocDart = void Function(Pointer<Uint8> ptr, int len);
typedef _CallJsonNative = Pointer<Uint8> Function(Pointer<Uint8> req);
typedef _CallJsonDart = Pointer<Uint8> Function(Pointer<Uint8> req);
typedef _FreeStrNative = Void Function(Pointer<Uint8> ptr);
typedef _FreeStrDart = void Function(Pointer<Uint8> ptr);

/// Low-level JSON transport between Dart and `crates/ffi_bridge`.
abstract class FfiJsonTransport {
  String callJson(String requestJson);

  /// Runs [callJson] off the UI isolate, for calls that may wait on the user.
  Future<String> callJsonInBackground(String requestJson);
}

/// Live `dart:ffi` transport bound to `libffi_bridge.so` / `ffi_bridge.dll`.
class DynamicLibraryFfiTransport implements FfiJsonTransport {
  DynamicLibraryFfiTransport._(DynamicLibrary lib)
      : _alloc = lib.lookupFunction<_AllocNative, _AllocDart>('lss_ffi_alloc'),
        _dealloc = lib.lookupFunction<_DeallocNative, _DeallocDart>('lss_ffi_dealloc'),
        _callJson = lib.lookupFunction<_CallJsonNative, _CallJsonDart>('lss_ffi_call_json'),
        _freeStr = lib.lookupFunction<_FreeStrNative, _FreeStrDart>('lss_ffi_free_string');

  final _AllocDart _alloc;
  final _DeallocDart _dealloc;
  final _CallJsonDart _callJson;
  final _FreeStrDart _freeStr;

  /// Attempts to open the platform `ffi_bridge` native library.
  static DynamicLibraryFfiTransport? tryLoad() {
    final DynamicLibrary? lib = _openPlatformLibrary();
    if (lib == null) {
      return null;
    }
    try {
      return DynamicLibraryFfiTransport._(lib);
    } on ArgumentError {
      return null;
    }
  }

  static DynamicLibrary? _openPlatformLibrary() {
    try {
      if (Platform.isAndroid || Platform.isLinux) {
        return DynamicLibrary.open('libffi_bridge.so');
      }
      if (Platform.isWindows) {
        return DynamicLibrary.open('ffi_bridge.dll');
      }
      if (Platform.isIOS || Platform.isMacOS) {
        return DynamicLibrary.process();
      }
    } on ArgumentError {
      return null;
    }
    return null;
  }

  @override
  String callJson(String requestJson) {
    final Uint8List utf8Bytes = utf8.encode(requestJson);
    final int allocLen = utf8Bytes.length + 1;
    final Pointer<Uint8> reqPtr = _alloc(allocLen);
    if (reqPtr == nullptr) {
      throw const FormatException('FFI allocation failed');
    }

    try {
      final Uint8List nativeBuf = reqPtr.asTypedList(allocLen);
      nativeBuf.setRange(0, utf8Bytes.length, utf8Bytes);
      nativeBuf[utf8Bytes.length] = 0;

      final Pointer<Uint8> respPtr = _callJson(reqPtr);
      if (respPtr == nullptr) {
        throw const FormatException('FFI returned null response');
      }
      try {
        return _readCString(respPtr);
      } finally {
        _freeStr(respPtr);
      }
    } finally {
      _dealloc(reqPtr, allocLen);
    }
  }

  @override
  Future<String> callJsonInBackground(String requestJson) => _callInIsolate(requestJson);

  static Future<String> _callInIsolate(String requestJson) {
    return Isolate.run(() {
      final DynamicLibraryFfiTransport? transport = tryLoad();
      if (transport == null) {
        throw const FormatException('FFI library unavailable');
      }
      return transport.callJson(requestJson);
    });
  }

  static String _readCString(Pointer<Uint8> ptr) {
    int len = 0;
    while (ptr[len] != 0) {
      len++;
    }
    return utf8.decode(ptr.asTypedList(len));
  }
}

/// [`CoreBridge`] backed by the real Rust `crates/ffi_bridge` native library.
class NativeFfiCoreBridge implements CoreBridge {
  NativeFfiCoreBridge(this._transport) : _fallback = InMemoryCoreBridge();

  final FfiJsonTransport _transport;
  final InMemoryCoreBridge _fallback;
  final StreamController<void> _discoveryChanges = StreamController<void>.broadcast();
  List<DiscoveredDevice> _discovered = const <DiscoveredDevice>[];
  String _lastDiscoveryResponse = '';
  Timer? _discoveryPoll;
  DisplayModeOption? _activeMode;

  static const Duration _discoveryPollInterval = Duration(seconds: 1);

  @override
  Stream<void> get discoveryChanges => _discoveryChanges.stream;

  @override
  void startDiscovery() {
    _invokeRaw(<String, Object?>{'op': 'start_discovery'});
    _discoveryPoll ??= Timer.periodic(_discoveryPollInterval, (Timer _) => _refreshDiscovered());
  }

  @override
  List<DiscoveredDevice> listDiscoveredDevices() => _discovered;

  void _refreshDiscovered() {
    final String raw = _transport.callJson('{"op":"list_discovered_devices"}');
    if (raw == _lastDiscoveryResponse) {
      return;
    }
    final Object? data = _unwrap(raw);
    _lastDiscoveryResponse = raw;
    _discovered = List<DiscoveredDevice>.unmodifiable(
      (data is List<Object?> ? data : const <Object?>[])
          .whereType<Map<String, Object?>>()
          .map(_parseDiscoveredDevice),
    );
    _discoveryChanges.add(null);
  }

  @override
  DiscoveredDevice addManualEndpoint(ManualEndpoint endpoint) {
    final Map<String, Object?> data = _invokeMap(<String, Object?>{
      'op': 'add_manual_ip',
      'ip': endpoint.ipAddress,
      'stream_port': endpoint.port,
    });
    _refreshDiscovered();
    return _parseDiscoveredDevice(data);
  }

  @override
  bool get supportsLiveViewing => false;

  @override
  Future<SasChallenge?> beginPairing(DiscoveredDevice device) async {
    final Object? step = await _invokePairing(<String, Object?>{
      'op': 'begin_pairing',
      'ip': device.ipAddress,
      'stream_port': device.streamPort,
      'name': device.name,
    });
    if (step is! Map<String, Object?>) {
      throw const PairingException(_unknownPairingError);
    }
    final Object? challenge = step['challenge'];
    if (challenge is! Map<String, Object?>) {
      return null;
    }
    return SasChallenge(
      peerName: (challenge['peer_name'] as String?) ?? device.name,
      peerFingerprint: (challenge['peer_fingerprint'] as String?) ?? '',
      sasCode: (challenge['sas_code'] as String?) ?? '',
    );
  }

  @override
  Future<void> confirmPairing() => _invokePairing(<String, Object?>{'op': 'confirm_pairing'});

  @override
  Future<void> cancelPairing() => _invokePairing(<String, Object?>{'op': 'cancel_pairing'});

  /// Pairing waits for the network and for people, so it never runs on the UI isolate.
  Future<Object?> _invokePairing(Map<String, Object?> payload) async {
    try {
      return _unwrap(await _transport.callJsonInBackground(jsonEncode(payload)));
    } on FormatException catch (err) {
      throw PairingException(_pairingMessages[err.message] ?? err.message);
    }
  }

  static const String _unknownPairingError = 'El emparejamiento falló por un motivo desconocido.';

  /// Texts for the codes of `PairingFailure` in `crates/ffi_bridge`.
  static const Map<String, String> _pairingMessages = <String, String>{
    'pairing_unavailable':
        'El emparejamiento seguro todavía no está disponible en esta plataforma.',
    'pairing_invalid_address': 'La dirección IP del equipo no es válida.',
    'pairing_host_unreachable':
        'No se pudo conectar con el equipo. Comprueba que esté compartiendo pantalla y en la misma red.',
    'pairing_host_revoked': 'Revocaste la confianza en este equipo.',
    'pairing_unverified_host':
        'El equipo aceptó la conexión sin mostrar un código. Actualiza LanScreenShare en él, '
            'quita este dispositivo de su lista de confianza y vuelve a intentarlo.',
    'pairing_incompatible_host':
        'El equipo usa una versión de LanScreenShare que no es compatible.',
    'pairing_tampered':
        'La conexión no es segura: alguien podría estar interceptándola. No se emparejó el equipo.',
    'pairing_interrupted': 'El otro equipo rechazó o cerró la conexión.',
    'pairing_timed_out': 'El otro equipo no respondió a tiempo.',
    'pairing_not_started': 'El emparejamiento ya no está activo. Vuelve a intentarlo.',
  };

  @override
  List<TrustedDevice> listTrustedDevices() {
    final List<Object?> items = _invokeList(<String, Object?>{'op': 'list_trusted_devices'});
    return items.whereType<Map<String, Object?>>().map(_parseTrustedDevice).toList();
  }

  @override
  void updateDevicePermissions(DeviceFingerprint fingerprint, DevicePermissions permissions) {
    _invokeRaw(<String, Object?>{
      'op': 'update_device_permissions',
      'fingerprint': fingerprint.value,
      'permissions': <String, bool>{
        'allow_remote_control': permissions.allowRemoteControl,
        'allow_source_switch': permissions.allowSourceSwitch,
        'allow_file_transfer': permissions.allowFileTransfer,
        'allow_clipboard_sync': permissions.allowClipboardSync,
      },
    });
  }

  @override
  void revokeDevice(DeviceFingerprint fingerprint) {
    _invokeRaw(<String, Object?>{
      'op': 'revoke_device',
      'fingerprint': fingerprint.value,
    });
  }

  @override
  List<CaptureSource> listCaptureSources() => const <CaptureSource>[];

  @override
  StreamTelemetry currentTelemetry() => const StreamTelemetry();

  @override
  List<FileTransferItem> listFileTransfers() => const <FileTransferItem>[];

  @override
  WirelessDisplayStatus wirelessDisplayStatus() {
    return WirelessDisplayStatus(
      active: _activeMode != null,
      activeMode: _activeMode,
      supportedModes: _fallback.wirelessDisplayStatus().supportedModes,
    );
  }

  @override
  WirelessDisplayStatus startWirelessDisplay(DisplayModeOption mode) {
    final Map<String, Object?> data = _invokeMap(<String, Object?>{
      'op': 'start_wireless_display',
      'mode': <String, int>{
        'width': mode.width,
        'height': mode.height,
        'refresh_rate_hz': mode.refreshRateHz,
      },
    });
    _activeMode = (data['active'] as bool? ?? false) ? mode : null;
    return wirelessDisplayStatus();
  }

  @override
  WirelessDisplayStatus stopWirelessDisplay() {
    _invokeRaw(<String, Object?>{'op': 'stop_wireless_display'});
    _activeMode = null;
    return wirelessDisplayStatus();
  }

  @override
  AppSettingsModel loadSettings() {
    final Map<String, Object?> data = _invokeMap(<String, Object?>{'op': 'get_settings'});
    return AppSettingsModel(
      targetFps: (data['target_fps'] as int?) ?? 60,
      audioEnabled: (data['enable_audio'] as bool?) ?? true,
      hardwareEncoding: (data['enable_hardware_acceleration'] as bool?) ?? true,
      allowRemoteControlByDefault: (data['allow_remote_control_by_default'] as bool?) ?? false,
    );
  }

  @override
  AppSettingsModel applyPreset(TransmissionPreset preset) {
    final String wirePreset = _presetToWire(preset);
    final Map<String, Object?> data = _invokeMap(<String, Object?>{
      'op': 'apply_preset',
      'preset': wirePreset,
    });
    return loadSettings().copyWith(
      preset: preset,
      targetFps: (data['target_fps'] as int?) ?? 60,
    );
  }

  @override
  void saveSettings(AppSettingsModel settings) {
    _fallback.saveSettings(settings);
  }

  @override
  CorrespondingSourceInfo correspondingSource() {
    final Map<String, Object?> data = _invokeMap(<String, Object?>{
      'op': 'get_corresponding_source',
    });
    return CorrespondingSourceInfo(
      spdxLicense: (data['spdx_license'] as String?) ?? 'AGPL-3.0-only',
      version: (data['version'] as String?) ?? '0.1.0',
      repositoryUrl: (data['repository_url'] as String?) ??
          'https://github.com/ginobermudez76/LanScreenShare',
    );
  }

  @override
  Future<String?> localFingerprint() async {
    try {
      final String raw = await _transport.callJsonInBackground(
        jsonEncode(<String, Object?>{'op': 'get_local_identity'}),
      );
      final Object? data = _unwrap(raw);
      return data is Map<String, Object?> ? data['fingerprint'] as String? : null;
    } on FormatException {
      return null;
    }
  }

  @override
  int registerVideoTexture(int width, int height) {
    final Map<String, Object?> data = _invokeMap(<String, Object?>{
      'op': 'register_video_texture',
      'width': width,
      'height': height,
    });
    return (data['texture_id'] as int?) ?? 0;
  }

  @override
  void sendClipboardText(String text) => _fallback.sendClipboardText(text);

  @override
  void dispose() {
    final Timer? poll = _discoveryPoll;
    if (poll != null) {
      poll.cancel();
      _invokeRaw(<String, Object?>{'op': 'stop_discovery'});
    }
    unawaited(_discoveryChanges.close());
    _fallback.dispose();
  }

  Object? _invokeRaw(Map<String, Object?> payload) {
    return _unwrap(_transport.callJson(jsonEncode(payload)));
  }

  static Object? _unwrap(String raw) {
    final Object? decoded = jsonDecode(raw);
    if (decoded is! Map<String, Object?>) {
      throw const FormatException('Invalid FFI response envelope');
    }
    if (decoded['ok'] != true) {
      throw FormatException((decoded['error'] as String?) ?? 'Unknown FFI error');
    }
    return decoded['data'];
  }

  Map<String, Object?> _invokeMap(Map<String, Object?> payload) {
    final Object? data = _invokeRaw(payload);
    return data is Map<String, Object?> ? data : <String, Object?>{};
  }

  List<Object?> _invokeList(Map<String, Object?> payload) {
    final Object? data = _invokeRaw(payload);
    return data is List<Object?> ? data : <Object?>[];
  }

  static DiscoveredDevice _parseDiscoveredDevice(Map<String, Object?> map) {
    return DiscoveredDevice(
      name: (map['name'] as String?) ?? '',
      ipAddress: (map['ip_address'] as String?) ?? '',
      streamPort: (map['stream_port'] as int?) ?? 5001,
      isHosting: (map['is_hosting'] as bool?) ?? false,
      isWirelessDisplayReceiver: (map['is_wireless_display_receiver'] as bool?) ?? false,
    );
  }

  static TrustedDevice _parseTrustedDevice(Map<String, Object?> map) {
    final Map<String, Object?> perms =
        (map['permissions'] as Map<String, Object?>?) ?? <String, Object?>{};
    return TrustedDevice(
      fingerprint: (map['fingerprint'] as String?) ?? '',
      name: (map['name'] as String?) ?? '',
      isRevoked: (map['is_revoked'] as bool?) ?? false,
      permissions: DevicePermissions(
        allowRemoteControl: (perms['allow_remote_control'] as bool?) ?? false,
        allowSourceSwitch: (perms['allow_source_switch'] as bool?) ?? false,
        allowFileTransfer: (perms['allow_file_transfer'] as bool?) ?? false,
        allowClipboardSync: (perms['allow_clipboard_sync'] as bool?) ?? false,
      ),
    );
  }

  static String _presetToWire(TransmissionPreset preset) {
    switch (preset) {
      case TransmissionPreset.quality:
        return 'Quality';
      case TransmissionPreset.balanced:
        return 'Balanced';
      case TransmissionPreset.speed:
        return 'Speed';
    }
  }
}
