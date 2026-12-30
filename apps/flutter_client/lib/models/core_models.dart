/// Dart models mirroring `crates/ffi_bridge/src/dto.rs` 1:1.
library;

/// Strongly-typed transmission preset mirroring `shared_kernel::settings::TransmissionPreset`.
enum TransmissionPreset {
  quality('quality', 'Calidad'),
  balanced('balanced', 'Equilibrado'),
  speed('speed', 'Velocidad');

  const TransmissionPreset(this.wireValue, this.label);

  final String wireValue;
  final String label;
}

/// Strongly-typed SHA-256 certificate fingerprint.
class DeviceFingerprint {
  const DeviceFingerprint(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is DeviceFingerprint && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => value;
}

/// Strongly-typed manual LAN endpoint.
class ManualEndpoint {
  const ManualEndpoint({required this.ipAddress, this.port = 5001});

  final String ipAddress;
  final int port;
}

class DiscoveredDevice {
  const DiscoveredDevice({
    required this.name,
    required this.ipAddress,
    this.streamPort = 5001,
    this.isHosting = true,
    this.isWirelessDisplayReceiver = false,
  });

  final String name;
  final String ipAddress;
  final int streamPort;
  final bool isHosting;
  final bool isWirelessDisplayReceiver;
}

class DevicePermissions {
  const DevicePermissions({
    required this.allowRemoteControl,
    required this.allowSourceSwitch,
    required this.allowFileTransfer,
    required this.allowClipboardSync,
  });

  final bool allowRemoteControl;
  final bool allowSourceSwitch;
  final bool allowFileTransfer;
  final bool allowClipboardSync;

  DevicePermissions copyWith({
    bool? allowRemoteControl,
    bool? allowSourceSwitch,
    bool? allowFileTransfer,
    bool? allowClipboardSync,
  }) {
    return DevicePermissions(
      allowRemoteControl: allowRemoteControl ?? this.allowRemoteControl,
      allowSourceSwitch: allowSourceSwitch ?? this.allowSourceSwitch,
      allowFileTransfer: allowFileTransfer ?? this.allowFileTransfer,
      allowClipboardSync: allowClipboardSync ?? this.allowClipboardSync,
    );
  }
}

class TrustedDevice {
  const TrustedDevice({
    required this.fingerprint,
    required this.name,
    required this.isRevoked,
    required this.permissions,
  });

  final String fingerprint;
  final String name;
  final bool isRevoked;
  final DevicePermissions permissions;

  TrustedDevice copyWith({bool? isRevoked, DevicePermissions? permissions}) {
    return TrustedDevice(
      fingerprint: fingerprint,
      name: name,
      isRevoked: isRevoked ?? this.isRevoked,
      permissions: permissions ?? this.permissions,
    );
  }
}

class SasChallenge {
  const SasChallenge({
    required this.peerName,
    required this.peerFingerprint,
    required this.sasCode,
  });

  final String peerName;
  final String peerFingerprint;
  final String sasCode;
}

class CaptureSource {
  const CaptureSource({
    required this.id,
    required this.label,
    required this.width,
    required this.height,
    this.isPrimary = false,
  });

  final String id;
  final String label;
  final int width;
  final int height;
  final bool isPrimary;
}

class StreamTelemetry {
  const StreamTelemetry({
    this.fps = 0,
    this.rttMs = 0,
    this.avDriftMs = 0,
    this.droppedFrames = 0,
    this.connectedViewers = 0,
  });

  final int fps;
  final int rttMs;
  final int avDriftMs;
  final int droppedFrames;
  final int connectedViewers;
}

class FileTransferItem {
  const FileTransferItem({
    required this.transferId,
    required this.fileName,
    required this.bytesTransferred,
    required this.totalBytes,
    required this.isUpload,
    required this.status,
  });

  final String transferId;
  final String fileName;
  final int bytesTransferred;
  final int totalBytes;
  final bool isUpload;
  final String status;

  double get progress => totalBytes <= 0 ? 0.0 : (bytesTransferred / totalBytes).clamp(0.0, 1.0);
}

class DisplayModeOption {
  const DisplayModeOption({
    required this.width,
    required this.height,
    required this.refreshRateHz,
  });

  final int width;
  final int height;
  final int refreshRateHz;

  String get label => '${width}x$height @ ${refreshRateHz}Hz';
}

class WirelessDisplayStatus {
  const WirelessDisplayStatus({
    required this.active,
    required this.supportedModes,
    this.activeMode,
  });

  final bool active;
  final DisplayModeOption? activeMode;
  final List<DisplayModeOption> supportedModes;
}

class AppSettingsModel {
  const AppSettingsModel({
    this.preset = TransmissionPreset.balanced,
    this.targetFps = 60,
    this.audioEnabled = true,
    this.hardwareEncoding = true,
    this.allowRemoteControlByDefault = false,
  });

  final TransmissionPreset preset;
  final int targetFps;
  final bool audioEnabled;
  final bool hardwareEncoding;
  final bool allowRemoteControlByDefault;

  AppSettingsModel copyWith({
    TransmissionPreset? preset,
    int? targetFps,
    bool? audioEnabled,
    bool? hardwareEncoding,
    bool? allowRemoteControlByDefault,
  }) {
    return AppSettingsModel(
      preset: preset ?? this.preset,
      targetFps: targetFps ?? this.targetFps,
      audioEnabled: audioEnabled ?? this.audioEnabled,
      hardwareEncoding: hardwareEncoding ?? this.hardwareEncoding,
      allowRemoteControlByDefault:
          allowRemoteControlByDefault ?? this.allowRemoteControlByDefault,
    );
  }
}

class CorrespondingSourceInfo {
  const CorrespondingSourceInfo({
    required this.spdxLicense,
    required this.version,
    required this.repositoryUrl,
  });

  final String spdxLicense;
  final String version;
  final String repositoryUrl;
}
