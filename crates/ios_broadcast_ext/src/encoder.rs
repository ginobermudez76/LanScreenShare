//! Wire packetization for `VideoToolbox` H.264 Annex-B frames (`LSS2`) and
//! `ReplayKit` PCM audio samples (`LSA1`).

use audio_domain::protocol::{AudioSourceType, CapturedAudioChunk, serialize_packet};
use screen_sharing_domain::protocol::{HEADER_SIZE, MAGIC_H264, MAX_PAYLOAD_SIZE, VideoHeader};

/// Why an encoded `ReplayKit` sample could not be packetized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketizeError {
    /// Empty payload.
    EmptyPayload,
    /// Payload exceeds protocol maximum.
    PayloadTooLarge,
    /// H.264 payload does not start with an Annex-B start code (`00 00 01` or `00 00 00 01`).
    MissingAnnexBStartCode,
}

impl std::fmt::Display for PacketizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyPayload => f.write_str("encoded ReplayKit payload is empty"),
            Self::PayloadTooLarge => f.write_str("encoded payload exceeds LSS2/LSA1 limit"),
            Self::MissingAnnexBStartCode => f.write_str("H.264 frame must use Annex-B start codes"),
        }
    }
}

impl std::error::Error for PacketizeError {}

/// Metadata for one H.264 Annex-B frame produced by `VTCompressionSession`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodedVideoFrameMeta {
    /// Frame width in pixels.
    pub width: i32,
    /// Frame height in pixels.
    pub height: i32,
    /// Capture timestamp in milliseconds.
    pub timestamp_ms: i64,
    /// Current host FPS.
    pub host_fps: i32,
    /// Frame encoding duration in milliseconds.
    pub frame_time_ms: i32,
}

/// Returns `true` when `bytes` starts with an Annex-B 3-byte or 4-byte NAL start code.
#[must_use]
pub fn has_annex_b_start_code(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0, 0, 0, 1]) || bytes.starts_with(&[0, 0, 1])
}

/// Encodes one `VideoToolbox` H.264 Annex-B frame into an `LSS2` wire packet
/// (`32-byte little-endian VideoHeader || annex_b_payload`).
///
/// # Errors
///
/// Returns [`PacketizeError`] for empty, oversized, or non-Annex-B payloads.
pub fn packetize_h264_frame(
    meta: EncodedVideoFrameMeta,
    annex_b_payload: &[u8],
) -> Result<Vec<u8>, PacketizeError> {
    if annex_b_payload.is_empty() {
        return Err(PacketizeError::EmptyPayload);
    }
    if annex_b_payload.len() > MAX_PAYLOAD_SIZE {
        return Err(PacketizeError::PayloadTooLarge);
    }
    if !has_annex_b_start_code(annex_b_payload) {
        return Err(PacketizeError::MissingAnnexBStartCode);
    }
    let Ok(data_length) = i32::try_from(annex_b_payload.len()) else {
        return Err(PacketizeError::PayloadTooLarge);
    };

    let header = VideoHeader {
        magic: MAGIC_H264,
        data_length,
        width: meta.width,
        height: meta.height,
        timestamp: meta.timestamp_ms,
        host_fps: meta.host_fps,
        host_frame_time_ms: meta.frame_time_ms,
    };
    let mut packet = Vec::with_capacity(HEADER_SIZE + annex_b_payload.len());
    packet.extend_from_slice(&header.serialize());
    packet.extend_from_slice(annex_b_payload);
    Ok(packet)
}

/// Metadata for one `ReplayKit` PCM16 audio buffer (`.audioApp` or `.audioMic`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSampleMeta {
    /// Origin of the audio samples (`DESKTOP` or `MICROPHONE`).
    pub source: AudioSourceType,
    /// Sample rate in Hz (e.g. `48_000`).
    pub sample_rate: i32,
    /// Channel count (`1` mono, `2` stereo).
    pub channels: i32,
    /// Capture timestamp in milliseconds.
    pub timestamp_ms: i64,
}

/// Encodes one `ReplayKit` PCM16 audio buffer (`.audioApp` or `.audioMic`) into
/// an `LSA1` wire packet.
///
/// # Errors
///
/// Returns [`PacketizeError::EmptyPayload`] if `pcm_bytes` is empty.
pub fn packetize_audio_samples(
    meta: AudioSampleMeta,
    pcm_bytes: &[u8],
) -> Result<Vec<u8>, PacketizeError> {
    if pcm_bytes.is_empty() {
        return Err(PacketizeError::EmptyPayload);
    }
    let chunk = CapturedAudioChunk {
        sample_rate: meta.sample_rate,
        channels: meta.channels,
        bits_per_sample: 16,
        timestamp: meta.timestamp_ms,
        source: meta.source,
        data: pcm_bytes.to_vec(),
        ..CapturedAudioChunk::default()
    };
    Ok(serialize_packet(&chunk, Some(meta.source)))
}
