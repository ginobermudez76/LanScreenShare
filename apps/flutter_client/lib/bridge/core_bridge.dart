import 'dart:async';

import '../models/core_models.dart';

/// Thrown when a device could not be paired; [message] is meant for the user.
class PairingException implements Exception {
  const PairingException(this.message);

  final String message;

  @override
  String toString() => message;
}

/// Form-factor-agnostic contract between Flutter UI and `crates/ffi_bridge`.
abstract class CoreBridge {
  /// Emits whenever [listDiscoveredDevices] changes on its own.
  Stream<void> get discoveryChanges;

  /// Starts looking for LAN devices. Throws [FormatException] when it cannot.
  void startDiscovery();
  List<DiscoveredDevice> listDiscoveredDevices();
  DiscoveredDevice addManualEndpoint(ManualEndpoint endpoint);

  /// Connects to [device] and returns the code to compare on both screens, or
  /// `null` when both devices already trust each other.
  ///
  /// Throws [PairingException] instead of returning an unverified code.
  Future<SasChallenge?> beginPairing(DiscoveredDevice device);

  /// Confirms the code and waits until the user of the other device accepts.
  ///
  /// Throws [PairingException] when the other device declines or goes away.
  Future<void> confirmPairing();

  /// Rejects the code of the pairing in progress.
  Future<void> cancelPairing();

  /// Whether a paired host can already be watched.
  bool get supportsLiveViewing;
  List<TrustedDevice> listTrustedDevices();
  void updateDevicePermissions(DeviceFingerprint fingerprint, DevicePermissions permissions);
  void revokeDevice(DeviceFingerprint fingerprint);
  List<CaptureSource> listCaptureSources();
  StreamTelemetry currentTelemetry();
  List<FileTransferItem> listFileTransfers();
  WirelessDisplayStatus wirelessDisplayStatus();
  WirelessDisplayStatus startWirelessDisplay(DisplayModeOption mode);
  WirelessDisplayStatus stopWirelessDisplay();
  AppSettingsModel loadSettings();
  AppSettingsModel applyPreset(TransmissionPreset preset);
  void saveSettings(AppSettingsModel settings);
  CorrespondingSourceInfo correspondingSource();

  /// SHA-256 fingerprint of this device's certificate, or `null` when unavailable.
  Future<String?> localFingerprint();
  int registerVideoTexture(int width, int height);
  void sendClipboardText(String text);
  void dispose();
}

/// Deterministic in-memory implementation used for widget tests and local UI preview
/// until the native `flutter_rust_bridge` dynamic library is bound at runtime.
class InMemoryCoreBridge implements CoreBridge {
  final List<DiscoveredDevice> _discovered = <DiscoveredDevice>[
    const DiscoveredDevice(
      name: 'Workstation-Host',
      ipAddress: '192.168.1.10',
      isWirelessDisplayReceiver: true,
    ),
  ];

  final List<TrustedDevice> _trusted = <TrustedDevice>[
    const TrustedDevice(
      fingerprint: 'SHA256:AABBCCDDEEFF00112233445566778899',
      name: 'Office-Laptop',
      isRevoked: false,
      permissions: DevicePermissions(
        allowRemoteControl: true,
        allowSourceSwitch: false,
        allowFileTransfer: true,
        allowClipboardSync: true,
      ),
    ),
  ];

  final List<CaptureSource> _sources = const <CaptureSource>[
    CaptureSource(
      id: 'monitor-1',
      label: 'Monitor 1 (1920x1080)',
      width: 1920,
      height: 1080,
      isPrimary: true,
    ),
    CaptureSource(
      id: 'monitor-2',
      label: 'Monitor 2 (2560x1440)',
      width: 2560,
      height: 1440,
    ),
  ];

  final List<FileTransferItem> _transfers = <FileTransferItem>[
    const FileTransferItem(
      transferId: 'tr-1',
      fileName: 'capture_report.pdf',
      bytesTransferred: 512000,
      totalBytes: 1024000,
      isUpload: true,
      status: 'in_progress',
    ),
  ];

  final List<DisplayModeOption> _modes = const <DisplayModeOption>[
    DisplayModeOption(width: 1920, height: 1080, refreshRateHz: 60),
    DisplayModeOption(width: 2560, height: 1440, refreshRateHz: 60),
    DisplayModeOption(width: 2560, height: 1440, refreshRateHz: 120),
  ];

  AppSettingsModel _settings = const AppSettingsModel();
  DisplayModeOption? _activeDisplayMode;
  int _nextTextureId = 1;
  String lastClipboardSent = '';
  final StreamController<void> _changes = StreamController<void>.broadcast();

  @override
  Stream<void> get discoveryChanges => _changes.stream;

  @override
  void startDiscovery() {}

  @override
  List<DiscoveredDevice> listDiscoveredDevices() => List<DiscoveredDevice>.unmodifiable(_discovered);

  @override
  DiscoveredDevice addManualEndpoint(ManualEndpoint endpoint) {
    final String trimmed = endpoint.ipAddress.trim();
    if (trimmed.isEmpty || !RegExp(r'^[0-9a-fA-F:.]+$').hasMatch(trimmed)) {
      throw FormatException('Dirección IP inválida: ${endpoint.ipAddress}');
    }
    final DiscoveredDevice device = DiscoveredDevice(
      name: 'Manual ($trimmed)',
      ipAddress: trimmed,
      streamPort: endpoint.port,
    );
    _discovered.removeWhere((DiscoveredDevice d) => d.ipAddress == trimmed);
    _discovered.add(device);
    return device;
  }

  @override
  bool get supportsLiveViewing => true;

  @override
  Future<void> confirmPairing() async {}

  @override
  Future<void> cancelPairing() async {}

  @override
  Future<SasChallenge?> beginPairing(DiscoveredDevice device) async {
    return SasChallenge(
      peerName: device.name,
      peerFingerprint: 'SHA256:${device.ipAddress}',
      sasCode: '482-915',
    );
  }

  @override
  List<TrustedDevice> listTrustedDevices() => List<TrustedDevice>.unmodifiable(_trusted);

  @override
  void updateDevicePermissions(DeviceFingerprint fingerprint, DevicePermissions permissions) {
    for (int i = 0; i < _trusted.length; i++) {
      if (_trusted[i].fingerprint == fingerprint.value) {
        _trusted[i] = _trusted[i].copyWith(permissions: permissions);
        return;
      }
    }
  }

  @override
  void revokeDevice(DeviceFingerprint fingerprint) {
    for (int i = 0; i < _trusted.length; i++) {
      if (_trusted[i].fingerprint == fingerprint.value) {
        _trusted[i] = _trusted[i].copyWith(isRevoked: true);
        return;
      }
    }
  }

  @override
  List<CaptureSource> listCaptureSources() => _sources;

  @override
  StreamTelemetry currentTelemetry() {
    return const StreamTelemetry(
      fps: 60,
      rttMs: 6,
      avDriftMs: -2,
      droppedFrames: 0,
      connectedViewers: 1,
    );
  }

  @override
  List<FileTransferItem> listFileTransfers() => List<FileTransferItem>.unmodifiable(_transfers);

  @override
  WirelessDisplayStatus wirelessDisplayStatus() {
    return WirelessDisplayStatus(
      active: _activeDisplayMode != null,
      activeMode: _activeDisplayMode,
      supportedModes: _modes,
    );
  }

  @override
  WirelessDisplayStatus startWirelessDisplay(DisplayModeOption mode) {
    _activeDisplayMode = mode;
    return wirelessDisplayStatus();
  }

  @override
  WirelessDisplayStatus stopWirelessDisplay() {
    _activeDisplayMode = null;
    return wirelessDisplayStatus();
  }

  @override
  AppSettingsModel loadSettings() => _settings;

  @override
  AppSettingsModel applyPreset(TransmissionPreset preset) {
    final int fps = preset == TransmissionPreset.quality ? 30 : 60;
    _settings = _settings.copyWith(preset: preset, targetFps: fps);
    return _settings;
  }

  @override
  void saveSettings(AppSettingsModel settings) {
    _settings = settings;
  }

  @override
  CorrespondingSourceInfo correspondingSource() {
    return const CorrespondingSourceInfo(
      spdxLicense: 'AGPL-3.0-only',
      version: '0.1.0',
      repositoryUrl: 'https://github.com/ginobermudez76/LanScreenShare',
    );
  }

  @override
  Future<String?> localFingerprint() async => null;

  @override
  int registerVideoTexture(int width, int height) => _nextTextureId++;

  @override
  void sendClipboardText(String text) {
    lastClipboardSent = text;
  }

  @override
  void dispose() {
    unawaited(_changes.close());
  }
}
