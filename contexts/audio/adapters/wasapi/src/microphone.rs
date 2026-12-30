//! Platform-independent microphone capture helpers and mockable service wrapper.
//!
//! Supports both [`AudioSourceType::MICROPHONE`] (host microphone) and
//! [`AudioSourceType::VIEWER_MICROPHONE`] (viewer return-channel microphone),
//! matching `LanScreenShare.Media.WasapiMicrophoneCaptureService`.

use std::sync::Arc;
use std::time::SystemTime;

use audio_app::ports::{AudioCaptureService, AudioObserver, AudioServiceError};
use audio_domain::protocol::{AudioSourceType, CapturedAudioChunk};

use crate::convert::{AudioFormatSpec, CapturedChunkMeta, captured_chunk};

/// Endpoint role selection order for default capture devices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MicrophoneRolePreference {
    /// Try `eMultimedia` first, then `eCommunications` (matches `.NET` reference).
    #[default]
    MultimediaThenCommunications,
    /// Prefer `eCommunications` first, then `eMultimedia`.
    CommunicationsThenMultimedia,
}

/// Configuration for microphone capture sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MicrophoneCaptureConfig {
    /// Origin tag stamped on every captured chunk (`MICROPHONE` or `VIEWER_MICROPHONE`).
    pub source_type: AudioSourceType,
    /// Endpoint role selection preference.
    pub role_preference: MicrophoneRolePreference,
}

impl Default for MicrophoneCaptureConfig {
    fn default() -> Self {
        Self {
            source_type: AudioSourceType::MICROPHONE,
            role_preference: MicrophoneRolePreference::MultimediaThenCommunications,
        }
    }
}

impl MicrophoneCaptureConfig {
    /// Creates a config for the host microphone ([`AudioSourceType::MICROPHONE`]).
    #[must_use]
    pub const fn host_microphone() -> Self {
        Self {
            source_type: AudioSourceType::MICROPHONE,
            role_preference: MicrophoneRolePreference::MultimediaThenCommunications,
        }
    }

    /// Creates a config for the viewer return-channel microphone
    /// ([`AudioSourceType::VIEWER_MICROPHONE`]).
    #[must_use]
    pub const fn viewer_microphone() -> Self {
        Self {
            source_type: AudioSourceType::VIEWER_MICROPHONE,
            role_preference: MicrophoneRolePreference::CommunicationsThenMultimedia,
        }
    }
}

/// Builds a [`CapturedAudioChunk`] tagged with the configured microphone source type.
#[must_use]
pub fn build_microphone_chunk(
    pcm_bytes: Vec<u8>,
    format: AudioFormatSpec,
    source_type: AudioSourceType,
    timestamp: SystemTime,
) -> Option<CapturedAudioChunk> {
    if pcm_bytes.is_empty() {
        return None;
    }
    let meta = CapturedChunkMeta::at_system_time(format, source_type, timestamp);
    Some(captured_chunk(pcm_bytes, meta))
}

/// Cross-platform microphone capture state machine implementing [`AudioCaptureService`].
///
/// Used directly in platform-neutral tests and headless pipelines; on Windows,
/// [`crate::WasapiMicrophoneCapture`] wraps the live WASAPI `eCapture` endpoint.
pub struct VirtualMicrophoneCapture {
    config: MicrophoneCaptureConfig,
    format: AudioFormatSpec,
    observer: Option<Arc<dyn AudioObserver>>,
    capturing: bool,
}

impl VirtualMicrophoneCapture {
    /// Creates a stopped microphone capture adapter.
    #[must_use]
    pub fn new(config: MicrophoneCaptureConfig, format: AudioFormatSpec) -> Self {
        Self {
            config,
            format,
            observer: None,
            capturing: false,
        }
    }

    /// Returns the configured [`AudioSourceType`].
    #[must_use]
    pub const fn source_type(&self) -> AudioSourceType {
        self.config.source_type
    }

    /// Pushes one raw PCM capture buffer to the active observer.
    ///
    /// # Errors
    ///
    /// Returns [`AudioServiceError`] if capture is not active.
    pub fn push_captured_bytes(
        &self,
        pcm_bytes: Vec<u8>,
        timestamp: SystemTime,
    ) -> Result<(), AudioServiceError> {
        if !self.capturing {
            return Err(AudioServiceError::new("microphone capture is not running"));
        }
        let Some(chunk) =
            build_microphone_chunk(pcm_bytes, self.format, self.config.source_type, timestamp)
        else {
            return Ok(());
        };
        if let Some(observer) = &self.observer {
            observer.on_audio_captured(chunk);
        }
        Ok(())
    }
}

impl AudioCaptureService for VirtualMicrophoneCapture {
    fn is_capturing(&self) -> bool {
        self.capturing
    }

    fn start_capture(&mut self, observer: Arc<dyn AudioObserver>) -> Result<(), AudioServiceError> {
        if self.capturing {
            return Ok(());
        }
        self.observer = Some(observer);
        self.capturing = true;
        Ok(())
    }

    fn start_capture_process(
        &mut self,
        _process_id: u32,
        observer: Arc<dyn AudioObserver>,
    ) -> Result<(), AudioServiceError> {
        // Mirrors WasapiMicrophoneCaptureService.StartCapture(int processId) => StartCapture();
        self.start_capture(observer)
    }

    fn stop_capture(&mut self) {
        self.capturing = false;
        self.observer = None;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{Arc, Mutex};
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[derive(Default)]
    struct Collector {
        chunks: Mutex<Vec<CapturedAudioChunk>>,
    }

    impl AudioObserver for Collector {
        fn on_audio_captured(&self, chunk: CapturedAudioChunk) {
            self.chunks.lock().unwrap().push(chunk);
        }
    }

    #[test]
    fn host_and_viewer_microphones_stamp_expected_source_types() {
        let format = AudioFormatSpec::ieee_float(48_000, 1, 32);
        let observer = Arc::new(Collector::default());

        let mut host_mic =
            VirtualMicrophoneCapture::new(MicrophoneCaptureConfig::host_microphone(), format);
        host_mic.start_capture(observer.clone()).unwrap();
        assert!(host_mic.is_capturing());
        host_mic
            .push_captured_bytes(vec![1, 2, 3, 4], UNIX_EPOCH + Duration::from_millis(10))
            .unwrap();
        host_mic.stop_capture();

        let mut viewer_mic =
            VirtualMicrophoneCapture::new(MicrophoneCaptureConfig::viewer_microphone(), format);
        viewer_mic
            .start_capture_process(1234, observer.clone())
            .unwrap();
        viewer_mic
            .push_captured_bytes(vec![5, 6, 7, 8], UNIX_EPOCH + Duration::from_millis(20))
            .unwrap();
        viewer_mic.stop_capture();

        let chunks = observer.chunks.lock().unwrap();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].source, AudioSourceType::MICROPHONE);
        assert_eq!(chunks[0].timestamp, 10);
        assert_eq!(chunks[1].source, AudioSourceType::VIEWER_MICROPHONE);
        assert_eq!(chunks[1].timestamp, 20);
    }

    #[test]
    fn empty_microphone_buffers_are_ignored() {
        let format = AudioFormatSpec::pcm(48_000, 1, 16);
        assert!(
            build_microphone_chunk(Vec::new(), format, AudioSourceType::MICROPHONE, UNIX_EPOCH)
                .is_none()
        );
    }
}
