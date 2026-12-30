import 'package:flutter/foundation.dart';

import '../bridge/core_bridge.dart';
import '../models/core_models.dart';

/// Shared application state consumed by both desktop and touch views.
class AppController extends ChangeNotifier {
  AppController(this._bridge) {
    _settings = _bridge.loadSettings();
    final List<CaptureSource> sources = _bridge.listCaptureSources();
    if (sources.isNotEmpty) {
      _selectedSourceId = sources.first.id;
    }
    _textureId = _bridge.registerVideoTexture(1920, 1080);
  }

  final CoreBridge _bridge;
  late AppSettingsModel _settings;
  String? _selectedSourceId;
  bool _isHosting = false;
  bool _isViewing = false;
  bool _remoteControlEnabled = false;
  String? _connectedPeerIp;
  int _textureId = 0;
  String? _lastError;

  /// Loaded once, the first time a view asks for it.
  late final Future<String?> localFingerprint = _bridge.localFingerprint();

  List<DiscoveredDevice> get discoveredDevices => _bridge.listDiscoveredDevices();
  List<TrustedDevice> get trustedDevices => _bridge.listTrustedDevices();
  List<CaptureSource> get captureSources => _bridge.listCaptureSources();
  StreamTelemetry get telemetry => _bridge.currentTelemetry();
  List<FileTransferItem> get fileTransfers => _bridge.listFileTransfers();
  WirelessDisplayStatus get wirelessDisplay => _bridge.wirelessDisplayStatus();
  CorrespondingSourceInfo get correspondingSource => _bridge.correspondingSource();
  AppSettingsModel get settings => _settings;
  String? get selectedSourceId => _selectedSourceId;
  bool get isHosting => _isHosting;
  bool get isViewing => _isViewing;
  bool get remoteControlEnabled => _remoteControlEnabled;
  String? get connectedPeerIp => _connectedPeerIp;
  int get textureId => _textureId;
  String? get lastError => _lastError;

  bool addManualEndpoint(ManualEndpoint endpoint) {
    try {
      _bridge.addManualEndpoint(endpoint);
      _lastError = null;
      notifyListeners();
      return true;
    } on FormatException catch (err) {
      _lastError = err.message;
      notifyListeners();
      return false;
    }
  }

  SasChallenge startPairingSas(DiscoveredDevice device) => _bridge.computeSasChallenge(device);

  void connectViewer(DiscoveredDevice device) {
    _connectedPeerIp = device.ipAddress;
    _isViewing = true;
    notifyListeners();
  }

  void disconnectViewer() {
    _connectedPeerIp = null;
    _isViewing = false;
    _remoteControlEnabled = false;
    notifyListeners();
  }

  void toggleRemoteControl(bool enabled) {
    _remoteControlEnabled = enabled;
    notifyListeners();
  }

  void sendClipboard(String text) {
    if (text.trim().isEmpty) {
      return;
    }
    _bridge.sendClipboardText(text);
    notifyListeners();
  }

  void selectCaptureSource(CaptureSource source) {
    _selectedSourceId = source.id;
    notifyListeners();
  }

  void toggleHosting() {
    _isHosting = !_isHosting;
    notifyListeners();
  }

  void updatePermissions(DeviceFingerprint fingerprint, DevicePermissions permissions) {
    _bridge.updateDevicePermissions(fingerprint, permissions);
    notifyListeners();
  }

  void revokeDevice(DeviceFingerprint fingerprint) {
    _bridge.revokeDevice(fingerprint);
    notifyListeners();
  }

  void startWirelessDisplay(DisplayModeOption mode) {
    _bridge.startWirelessDisplay(mode);
    notifyListeners();
  }

  void stopWirelessDisplay() {
    _bridge.stopWirelessDisplay();
    notifyListeners();
  }

  void applyPreset(TransmissionPreset preset) {
    _settings = _bridge.applyPreset(preset);
    notifyListeners();
  }

  void updateSettings(AppSettingsModel updated) {
    _settings = updated;
    _bridge.saveSettings(updated);
    notifyListeners();
  }

  @override
  void dispose() {
    _bridge.dispose();
    super.dispose();
  }
}
