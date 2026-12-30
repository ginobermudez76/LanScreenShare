//! Ports implemented by capture, encoder and decoder adapters.
//!
//! Mirrors `LanScreenShare.Core.Interfaces` (`IScreenCaptureService`,
//! `IVideoEncoderService`, `IVideoDecoderService`). The .NET events become an
//! observer port so adapters never depend on a UI framework.

use std::sync::Arc;

use screen_sharing_domain::capture::{CaptureProfile, CapturedFrame, DecodedVideoFrame};

/// Receives capture callbacks.
pub trait CaptureObserver: Send + Sync {
    /// A new frame was captured.
    fn on_frame_captured(&self, frame: CapturedFrame);
    /// The secure desktop was entered or left.
    fn on_secure_desktop_changed(&self, active: bool);
}

/// Error returned by a media service adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaServiceError {
    message: String,
}

impl MediaServiceError {
    /// Wraps an adapter-specific message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// Human-readable detail.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for MediaServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MediaServiceError {}

/// Screen capture backend (`DXGI`/`GDI` on Windows, `PipeWire` on Linux,
/// `ScreenCaptureKit` on macOS).
pub trait ScreenCaptureService: Send + Sync {
    /// Whether capture is running.
    fn is_capturing(&self) -> bool;
    /// Starts capture with the given profile.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the backend cannot start.
    fn start_capture(
        &mut self,
        profile: &CaptureProfile,
        observer: Arc<dyn CaptureObserver>,
    ) -> Result<(), MediaServiceError>;
    /// Applies new settings without restarting when possible.
    fn update_settings(&mut self, profile: &CaptureProfile);
    /// Stops capture.
    fn stop_capture(&mut self);
    /// Asks the encoder for an IDR frame.
    fn request_keyframe(&mut self) {}
    /// Encoder description, when the backend can report one.
    fn active_encoder_description(&self) -> Option<String> {
        None
    }
    /// Whether hardware acceleration is in use.
    fn is_hardware_accelerated(&self) -> bool {
        false
    }
}

/// Input parameters for [`VideoEncoderService::encode_frame`].
#[derive(Clone, Copy, Debug)]
pub struct EncodeFrameRequest<'a> {
    /// Raw BGRA pixel buffer.
    pub bgra_data: &'a [u8],
    /// Frame width in pixels.
    pub width: i32,
    /// Frame height in pixels.
    pub height: i32,
    /// Whether the encoder must emit a keyframe (IDR).
    pub force_keyframe: bool,
}

/// Input parameters for [`VideoDecoderService::try_decode_frame`].
#[derive(Clone, Copy, Debug)]
pub struct DecodeFrameRequest<'a> {
    /// Encoded bitstream or JPEG payload.
    pub encoded_data: &'a [u8],
    /// Expected frame width in pixels.
    pub width: i32,
    /// Expected frame height in pixels.
    pub height: i32,
}

/// Video encoder (`Media Foundation` on Windows, platform codecs elsewhere).
pub trait VideoEncoderService: Send + Sync {
    /// Codec name.
    fn codec_name(&self) -> &str;
    /// Whether the encoder is hardware accelerated.
    fn is_hardware_accelerated(&self) -> bool {
        false
    }
    /// Encoder description for the UI.
    fn encoder_description(&self) -> String {
        "Software".to_owned()
    }
    /// Encodes one BGRA frame.
    ///
    /// # Errors
    ///
    /// Returns [`MediaServiceError`] when the encoder rejects the frame.
    fn encode_frame(
        &mut self,
        request: EncodeFrameRequest<'_>,
    ) -> Result<Vec<u8>, MediaServiceError>;
}

/// Video decoder.
pub trait VideoDecoderService: Send + Sync {
    /// Codec name.
    fn codec_name(&self) -> &str;
    /// Decodes one frame, returning `None` on failure.
    fn try_decode_frame(&mut self, request: DecodeFrameRequest<'_>) -> Option<DecodedVideoFrame>;
}
