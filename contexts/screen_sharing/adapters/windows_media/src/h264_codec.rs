//! Port of `MediaFoundationH264EncoderService` and `MediaFoundationH264DecoderService`.
//!
//! Implements [`VideoEncoderService`] and [`VideoDecoderService`] with:
//! - Hardware MFT selection via [`MftEncoderInfo`] and automatic software fallback;
//! - On-demand IDR keyframe emission triggered by [`AbrEvent::KeyframeRequested`];
//! - Annex-B NAL framing (`00 00 00 01`) for H.264 (`LSS2`) transport parity.

use screen_sharing_app::ports::{
    DecodeFrameRequest, EncodeFrameRequest, MediaServiceError, VideoDecoderService,
    VideoEncoderService,
};
use screen_sharing_domain::abr::AbrEvent;
use screen_sharing_domain::capture::DecodedVideoFrame;

use crate::mft_discovery::{MftEncoderInfo, select_preferred_encoder, software_fallback_encoder};

/// Annex-B 4-byte NAL start code.
pub const ANNEX_B_START_CODE: [u8; 4] = [0x00, 0x00, 0x00, 0x01];
/// H.264 SPS NAL header byte.
pub const NAL_TYPE_SPS: u8 = 0x67;
/// H.264 PPS NAL header byte.
pub const NAL_TYPE_PPS: u8 = 0x68;
/// H.264 IDR keyframe slice NAL header byte.
pub const NAL_TYPE_IDR: u8 = 0x65;
/// H.264 non-IDR delta slice NAL header byte.
pub const NAL_TYPE_NON_IDR: u8 = 0x41;

/// Configuration for [`MediaFoundationH264Encoder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct H264EncoderConfig {
    /// Target frame width in pixels.
    pub width: i32,
    /// Target frame height in pixels.
    pub height: i32,
    /// Target frame rate.
    pub fps: i32,
    /// Target bitrate in Mbps.
    pub bitrate_mbps: i32,
}

impl Default for H264EncoderConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_mbps: 8,
        }
    }
}

/// Frame width and height pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameDimensions {
    width: i32,
    height: i32,
}

impl FrameDimensions {
    fn expected_bgra_len(self) -> Result<usize, MediaServiceError> {
        let w = usize::try_from(self.width)
            .map_err(|_| MediaServiceError::new("frame width must be positive"))?;
        let h = usize::try_from(self.height)
            .map_err(|_| MediaServiceError::new("frame height must be positive"))?;
        if w == 0 || h == 0 {
            return Err(MediaServiceError::new("frame dimensions must be non-zero"));
        }
        w.checked_mul(h)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| MediaServiceError::new("frame byte size overflow"))
    }

    fn to_le_bytes(self) -> [u8; 8] {
        let mut buf = [0_u8; 8];
        buf[0..4].copy_from_slice(&self.width.to_le_bytes());
        buf[4..8].copy_from_slice(&self.height.to_le_bytes());
        buf
    }
}

/// Request passed to an [`H264EncodeBackend`] implementation.
#[derive(Clone, Copy, Debug)]
pub struct H264EncodeRequest<'a> {
    /// Source BGRA pixel buffer.
    pub bgra_data: &'a [u8],
    /// Frame width in pixels.
    pub width: i32,
    /// Frame height in pixels.
    pub height: i32,
    /// Whether an IDR keyframe must be emitted.
    pub keyframe: bool,
    /// Current target bitrate in Mbps.
    pub bitrate_mbps: i32,
}

/// Pluggable H.264 encoding backend (Media Foundation MFT or software fallback).
pub trait H264EncodeBackend: Send + Sync {
    /// Encodes one BGRA frame into an Annex-B H.264 access unit.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the frame dimensions or buffer are invalid.
    fn encode(&mut self, request: H264EncodeRequest<'_>) -> Result<Vec<u8>, MediaServiceError>;
}

/// Software Annex-B H.264 packetizer used as deterministic fallback and test harness.
#[derive(Clone, Copy, Debug, Default)]
pub struct SoftwareAnnexBBackend;

impl H264EncodeBackend for SoftwareAnnexBBackend {
    fn encode(&mut self, request: H264EncodeRequest<'_>) -> Result<Vec<u8>, MediaServiceError> {
        let dims = FrameDimensions {
            width: request.width,
            height: request.height,
        };
        let expected_len = dims.expected_bgra_len()?;
        if request.bgra_data.len() < expected_len {
            return Err(MediaServiceError::new("BGRA frame buffer is truncated"));
        }

        let mut packet = Vec::with_capacity(64 + expected_len.min(1024));
        if request.keyframe {
            append_nal(&mut packet, NalUnit::new(NAL_TYPE_SPS, &dims.to_le_bytes()));
            append_nal(
                &mut packet,
                NalUnit::new(NAL_TYPE_PPS, &request.bitrate_mbps.to_le_bytes()),
            );
            append_nal(
                &mut packet,
                NalUnit::new(NAL_TYPE_IDR, &request.bgra_data[..expected_len]),
            );
        } else {
            append_nal(
                &mut packet,
                NalUnit::new(NAL_TYPE_NON_IDR, &request.bgra_data[..expected_len]),
            );
        }
        Ok(packet)
    }
}

/// Media Foundation H.264 encoder adapter with ABR integration and MFT fallback.
pub struct MediaFoundationH264Encoder<B: H264EncodeBackend = SoftwareAnnexBBackend> {
    config: H264EncoderConfig,
    active_mft: MftEncoderInfo,
    backend: B,
    pending_keyframe: bool,
    encoded_frames: u64,
}

impl MediaFoundationH264Encoder<SoftwareAnnexBBackend> {
    /// Creates an encoder choosing the best MFT from `discovered` (falling back to software).
    #[must_use]
    pub fn from_discovered(config: H264EncoderConfig, discovered: &[MftEncoderInfo]) -> Self {
        Self::with_backend(
            config,
            select_preferred_encoder(discovered),
            SoftwareAnnexBBackend,
        )
    }

    /// Creates a software-only H.264 encoder.
    #[must_use]
    pub fn software(config: H264EncoderConfig) -> Self {
        Self::with_backend(config, software_fallback_encoder(), SoftwareAnnexBBackend)
    }
}

impl<B: H264EncodeBackend> MediaFoundationH264Encoder<B> {
    /// Creates an encoder with an explicit MFT descriptor and backend.
    #[must_use]
    pub fn with_backend(config: H264EncoderConfig, active_mft: MftEncoderInfo, backend: B) -> Self {
        Self {
            config,
            active_mft,
            backend,
            pending_keyframe: true,
            encoded_frames: 0,
        }
    }

    /// Returns the active encoder configuration.
    #[must_use]
    pub fn config(&self) -> H264EncoderConfig {
        self.config
    }

    /// Returns the selected Media Foundation MFT metadata.
    #[must_use]
    pub fn active_mft(&self) -> &MftEncoderInfo {
        &self.active_mft
    }

    /// Schedules an immediate IDR keyframe on the next encoded frame.
    pub fn request_keyframe(&mut self) {
        self.pending_keyframe = true;
    }

    /// Updates target bitrate in Mbps, clamped to at least 1 Mbps.
    pub fn set_bitrate_mbps(&mut self, mbps: i32) {
        self.config.bitrate_mbps = mbps.max(1);
    }

    /// Applies events emitted by [`screen_sharing_domain::abr::AdaptiveBitrateController`].
    pub fn apply_abr_events(&mut self, events: &[AbrEvent]) {
        for event in events {
            match event {
                AbrEvent::BitrateChanged { mbps, .. } => self.set_bitrate_mbps(*mbps),
                AbrEvent::FpsChanged { fps, .. } => self.config.fps = (*fps).max(1),
                AbrEvent::KeyframeRequested => self.request_keyframe(),
                AbrEvent::StateChanged { .. } => {}
            }
        }
    }
}

impl<B: H264EncodeBackend> VideoEncoderService for MediaFoundationH264Encoder<B> {
    fn codec_name(&self) -> &'static str {
        "h264"
    }

    fn is_hardware_accelerated(&self) -> bool {
        self.active_mft.is_hardware
    }

    fn encoder_description(&self) -> String {
        self.active_mft.display_name.clone()
    }

    fn encode_frame(
        &mut self,
        request: EncodeFrameRequest<'_>,
    ) -> Result<Vec<u8>, MediaServiceError> {
        let emit_keyframe =
            request.force_keyframe || self.pending_keyframe || self.encoded_frames == 0;
        let encode_req = H264EncodeRequest {
            bgra_data: request.bgra_data,
            width: request.width,
            height: request.height,
            keyframe: emit_keyframe,
            bitrate_mbps: self.config.bitrate_mbps,
        };
        let encoded = self.backend.encode(encode_req)?;
        self.pending_keyframe = false;
        self.encoded_frames += 1;
        Ok(encoded)
    }
}

/// Media Foundation H.264 decoder adapter implementing [`VideoDecoderService`].
#[derive(Clone, Copy, Debug, Default)]
pub struct MediaFoundationH264Decoder {
    received_keyframe: bool,
}

impl MediaFoundationH264Decoder {
    /// Creates a new decoder waiting for an initial IDR keyframe.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the decoder has synchronized on at least one IDR keyframe.
    #[must_use]
    pub fn has_keyframe(&self) -> bool {
        self.received_keyframe
    }

    /// Resets decoder synchronization state.
    pub fn reset(&mut self) {
        self.received_keyframe = false;
    }
}

impl VideoDecoderService for MediaFoundationH264Decoder {
    fn codec_name(&self) -> &'static str {
        "h264"
    }

    fn try_decode_frame(&mut self, request: DecodeFrameRequest<'_>) -> Option<DecodedVideoFrame> {
        let dims = FrameDimensions {
            width: request.width,
            height: request.height,
        };
        let expected_len = dims.expected_bgra_len().ok()?;
        let nals = split_annex_b_nals(request.encoded_data);
        let slice = find_video_slice(&nals)?;

        if slice.is_idr {
            self.received_keyframe = true;
        } else if !self.received_keyframe {
            return None;
        }

        let mut pixels = vec![0_u8; expected_len];
        let copy_len = slice.payload.len().min(expected_len);
        pixels[..copy_len].copy_from_slice(&slice.payload[..copy_len]);
        Some(DecodedVideoFrame {
            pixels,
            width: request.width,
            height: request.height,
        })
    }
}

#[derive(Clone, Copy)]
struct NalUnit<'a> {
    header: u8,
    payload: &'a [u8],
}

impl<'a> NalUnit<'a> {
    const fn new(header: u8, payload: &'a [u8]) -> Self {
        Self { header, payload }
    }
}

struct VideoSlice<'a> {
    is_idr: bool,
    payload: &'a [u8],
}

fn find_video_slice<'a>(nals: &[&'a [u8]]) -> Option<VideoSlice<'a>> {
    for nal in nals {
        let Some((&header, payload)) = nal.split_first() else {
            continue;
        };
        let nal_unit_type = header & 0x1F;
        if nal_unit_type == (NAL_TYPE_IDR & 0x1F) {
            return Some(VideoSlice {
                is_idr: true,
                payload,
            });
        }
        if nal_unit_type == (NAL_TYPE_NON_IDR & 0x1F) {
            return Some(VideoSlice {
                is_idr: false,
                payload,
            });
        }
    }
    None
}

/// Checks whether an Annex-B bitstream contains an IDR keyframe NAL unit.
#[must_use]
pub fn contains_idr_keyframe(bitstream: &[u8]) -> bool {
    split_annex_b_nals(bitstream).iter().any(|nal| {
        nal.first()
            .is_some_and(|byte| (byte & 0x1F) == (NAL_TYPE_IDR & 0x1F))
    })
}

fn split_annex_b_nals(data: &[u8]) -> Vec<&[u8]> {
    let positions = find_annex_b_positions(data);
    extract_nal_slices(data, &positions)
}

fn find_annex_b_positions(data: &[u8]) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut index = 0;
    while index + 3 < data.len() {
        if data[index..index + 4] == ANNEX_B_START_CODE {
            positions.push(index);
            index += 4;
        } else {
            index += 1;
        }
    }
    positions
}

fn extract_nal_slices<'a>(data: &'a [u8], positions: &[usize]) -> Vec<&'a [u8]> {
    positions
        .iter()
        .enumerate()
        .filter_map(|(idx, &start)| {
            let payload_start = start + 4;
            let payload_end = positions.get(idx + 1).copied().unwrap_or(data.len());
            (payload_start < payload_end).then_some(&data[payload_start..payload_end])
        })
        .collect()
}

fn append_nal(out: &mut Vec<u8>, nal: NalUnit<'_>) {
    out.extend_from_slice(&ANNEX_B_START_CODE);
    out.push(nal.header);
    out.extend_from_slice(nal.payload);
}
