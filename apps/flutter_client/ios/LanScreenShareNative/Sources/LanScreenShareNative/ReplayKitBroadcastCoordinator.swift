import Foundation

/// Sample category delivered by iOS `ReplayKit` (`RPBroadcastSampleHandler`).
public enum ReplayKitSampleKind: Equatable, Sendable {
    case video
    case audioApp
    case audioMic
}

/// Thin Swift coordinator bridging `RPBroadcastSampleHandler` callbacks to the
/// slim Rust `crates/ios_broadcast_ext` staticlib (`< 50 MiB` RAM ceiling, ADR-007).
public final class ReplayKitBroadcastCoordinator {
    public static let memoryLimitMiB = 50
    public static let targetMemoryMiB = 35

    public let appGroupId: String
    public var captureAppAudio: Bool
    public var captureMicrophone: Bool
    public private(set) var isBroadcasting = false
    public private(set) var videoFramesForwarded: UInt64 = 0
    public private(set) var audioBuffersForwarded: UInt64 = 0

    /// iOS forbids external touch/key injection; always `false` (ADR-007 § 3.1).
    public var isRemoteControlAllowed: Bool { false }

    public init(
        appGroupId: String = IosAppGroupKeychain.defaultAppGroupId,
        captureAppAudio: Bool = true,
        captureMicrophone: Bool = false
    ) {
        self.appGroupId = appGroupId
        self.captureAppAudio = captureAppAudio
        self.captureMicrophone = captureMicrophone
    }

    public func broadcastStarted() {
        isBroadcasting = true
    }

    public func broadcastFinished() {
        isBroadcasting = false
    }

    public func shouldForwardSample(_ kind: ReplayKitSampleKind) -> Bool {
        guard isBroadcasting else {
            return false
        }
        switch kind {
        case .video:
            return true
        case .audioApp:
            return captureAppAudio
        case .audioMic:
            return captureMicrophone
        }
    }

    @discardableResult
    public func recordSample(_ kind: ReplayKitSampleKind) -> Bool {
        guard shouldForwardSample(kind) else {
            return false
        }
        if kind == .video {
            videoFramesForwarded += 1
        } else {
            audioBuffersForwarded += 1
        }
        return true
    }
}
