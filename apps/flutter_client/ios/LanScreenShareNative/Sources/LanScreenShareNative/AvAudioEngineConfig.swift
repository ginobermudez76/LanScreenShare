import AVFoundation
import Foundation

/// Low-latency `AVAudioEngine` PCM16 configuration for `LSA1` playback and
/// optional viewer microphone capture (ADR-007 § 3.1).
public struct AvAudioEngineConfig: Equatable, Sendable {
    public let sampleRateHz: Double
    public let channels: AVAudioChannelCount
    public let voiceProcessingEnabled: Bool

    public init(
        sampleRateHz: Double = 48_000.0,
        channels: AVAudioChannelCount = 2,
        voiceProcessingEnabled: Bool = true
    ) {
        self.sampleRateHz = sampleRateHz
        self.channels = max(channels, 1)
        self.voiceProcessingEnabled = voiceProcessingEnabled
    }

    public func makePcm16Format() -> AVAudioFormat? {
        return AVAudioFormat(
            commonFormat: .pcmFormatInt16,
            sampleRate: sampleRateHz,
            channels: channels,
            interleaved: true
        )
    }
}
