//! JPEG (`LSS1`) video encoder and decoder adapters.
//!
//! Encodes BGRA frames into standard baseline JPEG payloads and decodes JPEG
//! payloads back into BGRA [`DecodedVideoFrame`] buffers.

use jpeg_decoder::{Decoder, PixelFormat};
use jpeg_encoder::{ColorType, Encoder};
use screen_sharing_app::ports::{
    DecodeFrameRequest, EncodeFrameRequest, MediaServiceError, VideoDecoderService,
    VideoEncoderService,
};
use screen_sharing_domain::capture::DecodedVideoFrame;

/// Clamped JPEG quality percentage (`1..=100`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegQuality(u8);

impl Default for JpegQuality {
    fn default() -> Self {
        Self(70)
    }
}

impl JpegQuality {
    /// Clamps any integer quality into `1..=100`.
    #[must_use]
    pub fn clamped(value: i32) -> Self {
        Self(u8::try_from(value.clamp(1, 100)).unwrap_or(70))
    }

    /// Raw quality value (`1..=100`).
    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

/// Baseline JPEG encoder for `LSS1` frames.
#[derive(Clone, Copy, Debug, Default)]
pub struct JpegVideoEncoder {
    quality: JpegQuality,
}

impl JpegVideoEncoder {
    /// Creates an encoder with quality clamped to `1..=100`.
    #[must_use]
    pub fn new(quality: JpegQuality) -> Self {
        Self { quality }
    }

    /// Current JPEG quality (`1..=100`).
    #[must_use]
    pub const fn quality(&self) -> JpegQuality {
        self.quality
    }

    /// Updates JPEG quality (`1..=100`).
    pub fn set_quality(&mut self, quality: JpegQuality) {
        self.quality = quality;
    }
}

impl VideoEncoderService for JpegVideoEncoder {
    fn codec_name(&self) -> &'static str {
        "jpeg"
    }

    fn encoder_description(&self) -> String {
        format!("JPEG Software (Q{})", self.quality.value())
    }

    fn encode_frame(
        &mut self,
        request: EncodeFrameRequest<'_>,
    ) -> Result<Vec<u8>, MediaServiceError> {
        let layout = ValidatedJpegLayout::from_request(request)?;
        if request.bgra_data.len() < layout.expected_len {
            return Err(MediaServiceError::new("BGRA frame buffer is truncated"));
        }

        let mut out = Vec::new();
        let encoder = Encoder::new(&mut out, self.quality.value());
        encoder
            .encode(
                &request.bgra_data[..layout.expected_len],
                layout.width,
                layout.height,
                ColorType::Bgra,
            )
            .map_err(|error| MediaServiceError::new(format!("JPEG encode failed: {error}")))?;
        Ok(out)
    }
}

/// Baseline JPEG decoder for `LSS1` frames.
#[derive(Clone, Copy, Debug, Default)]
pub struct JpegVideoDecoder;

impl JpegVideoDecoder {
    /// Creates a new JPEG decoder.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDecoderService for JpegVideoDecoder {
    fn codec_name(&self) -> &'static str {
        "jpeg"
    }

    fn try_decode_frame(&mut self, request: DecodeFrameRequest<'_>) -> Option<DecodedVideoFrame> {
        let mut decoder = Decoder::new(request.encoded_data);
        let raw_pixels = decoder.decode().ok()?;
        let info = decoder.info()?;
        let pixels = convert_to_bgra(&raw_pixels, info.pixel_format)?;
        Some(DecodedVideoFrame {
            pixels,
            width: i32::from(info.width),
            height: i32::from(info.height),
        })
    }
}

struct ValidatedJpegLayout {
    width: u16,
    height: u16,
    expected_len: usize,
}

impl ValidatedJpegLayout {
    fn from_request(request: EncodeFrameRequest<'_>) -> Result<Self, MediaServiceError> {
        let width = u16::try_from(request.width)
            .map_err(|_| MediaServiceError::new("JPEG width must fit in 1..=65535"))?;
        let height = u16::try_from(request.height)
            .map_err(|_| MediaServiceError::new("JPEG height must fit in 1..=65535"))?;
        if width == 0 || height == 0 {
            return Err(MediaServiceError::new("JPEG dimensions must be non-zero"));
        }
        let expected_len = usize::from(width)
            .checked_mul(usize::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| MediaServiceError::new("JPEG frame byte size overflow"))?;
        Ok(Self {
            width,
            height,
            expected_len,
        })
    }
}

fn convert_to_bgra(raw: &[u8], format: PixelFormat) -> Option<Vec<u8>> {
    match format {
        PixelFormat::RGB24 => {
            let mut bgra = Vec::with_capacity((raw.len() / 3) * 4);
            for rgb in raw.chunks_exact(3) {
                bgra.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
            }
            Some(bgra)
        }
        PixelFormat::L8 => {
            let mut bgra = Vec::with_capacity(raw.len() * 4);
            for &luma in raw {
                bgra.extend_from_slice(&[luma, luma, luma, 255]);
            }
            Some(bgra)
        }
        _ => None,
    }
}
