//! Windows WASAPI audio capture and playback adapter.
//!
//! Implements [`AudioCaptureService`] and [`AudioPlayerService`] from
//! `audio_app::ports` on top of the Windows Audio Session API:
//!
//! - **capture**: process-tree loopback through `ActivateAudioInterfaceAsync`
//!   with the `VAD\Process_Loopback` virtual device (the whole desktop
//!   excluding this process when no PID is given, one process tree when it
//!   is), falling back to the classic default-render loopback. The process
//!   path negotiates 48 kHz float32 stereo first and 44.1 kHz second;
//! - **playback**: shared-mode render client with a managed queue, the
//!   reference's volume/mute curve and its 80 ms overflow policy.
//!
//! Everything platform-independent lives in [`convert`] and runs on Linux;
//! the COM/WASAPI backend is only compiled on Windows, where COM interfaces
//! stay inside the worker thread that created them and the public services
//! expose only `Send`-safe state.

pub mod convert;
pub mod microphone;

pub use audio_app::ports::{AudioCaptureService, AudioObserver, AudioPlayerService};
pub use microphone::{MicrophoneCaptureConfig, MicrophoneRolePreference, VirtualMicrophoneCapture};

#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use win::capture::WasapiAudioCapture;
#[cfg(windows)]
pub use win::microphone::WasapiMicrophoneCapture;
#[cfg(windows)]
pub use win::playback::WasapiAudioPlayer;
