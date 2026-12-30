//! Application settings persistence compatible with `.NET` `SettingsService`.
//!
//! Port of `LanScreenShare.Core.Models.AppSettings` and
//! `LanScreenShare.Desktop.SettingsService`. Field names are serialized in
//! `PascalCase` so Rust and `.NET` share the exact same `settings.json` and
//! `install-defaults.json` files without migration friction.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform;

/// Named transmission quality preset mirrored from `MainWindow.PresetsAndUi.cs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransmissionPreset {
    /// Native resolution, 60 FPS, H.264, 15 Mbps.
    Quality,
    /// ~75% scale, 30 FPS, H.264, 8 Mbps.
    Balanced,
    /// ~50% scale, 30 FPS, H.264, 3 Mbps.
    Speed,
    /// User-customized values.
    Custom,
}

impl TransmissionPreset {
    /// Parses the serialized preset identifier used in `settings.json`.
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        match tag.trim().to_ascii_lowercase().as_str() {
            "quality" => Self::Quality,
            "speed" => Self::Speed,
            "custom" => Self::Custom,
            _ => Self::Balanced,
        }
    }

    /// Canonical serialized tag stored in `AppSettings::transmission_preset`.
    #[must_use]
    pub const fn as_tag(self) -> &'static str {
        match self {
            Self::Quality => "quality",
            Self::Balanced => "balanced",
            Self::Speed => "speed",
            Self::Custom => "custom",
        }
    }
}

/// Concrete encoding parameters attached to a non-custom [`TransmissionPreset`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetParameters {
    /// Optional target scale relative to native resolution (`None` means native 1:1).
    pub approximate_scale: Option<f64>,
    /// Target frames per second.
    pub fps: i32,
    /// Target codec tag (`"h264"`).
    pub codec: &'static str,
    /// Quality slider value.
    pub quality: i32,
    /// Target bitrate in Mbps.
    pub bitrate_mbps: i32,
}

impl TransmissionPreset {
    /// Returns the reference `.NET` parameters for built-in presets, or `None` for `Custom`.
    #[must_use]
    pub const fn parameters(self) -> Option<PresetParameters> {
        match self {
            Self::Quality => Some(PresetParameters {
                approximate_scale: None,
                fps: 60,
                codec: "h264",
                quality: 15,
                bitrate_mbps: 15,
            }),
            Self::Balanced => Some(PresetParameters {
                approximate_scale: Some(0.75),
                fps: 30,
                codec: "h264",
                quality: 8,
                bitrate_mbps: 8,
            }),
            Self::Speed => Some(PresetParameters {
                approximate_scale: Some(0.50),
                fps: 30,
                codec: "h264",
                quality: 3,
                bitrate_mbps: 3,
            }),
            Self::Custom => None,
        }
    }
}

/// Machine-wide installer defaults stored in `install-defaults.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct InstallDefaultsConfig {
    /// Default download folder configured during installation.
    pub default_download_directory: String,
}

/// Persistent user settings matching `LanScreenShare.Core.Models.AppSettings`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[allow(clippy::struct_excessive_bools)] // 1:1 wire/JSON parity with .NET AppSettings.cs
pub struct AppSettings {
    /// Capture engine identifier (`"dxgi"`, `"gdi"`, etc.).
    pub engine: String,
    /// Video codec identifier (`"h264"` or `"jpeg"`).
    pub codec: String,
    /// Target frames per second.
    pub fps: i32,
    /// JPEG quality or H.264 quality slider value.
    pub quality: i32,
    /// Target H.264 bitrate in Mbps.
    pub bitrate_mbps: i32,
    /// Resolution tag (e.g. `"1920x1080"` or `""` for native).
    pub resolution_tag: String,
    /// Active transmission preset tag (`"quality"`, `"balanced"`, `"speed"`, `"custom"`).
    pub transmission_preset: String,
    /// Whether the advanced settings panel is expanded.
    pub show_advanced_settings: bool,
    /// Selected capture source identifier (`"screen:0"`).
    pub capture_source_id: String,
    /// Selected capture source display name.
    pub capture_source_name: String,
    /// Whether system audio is shared.
    pub share_audio: bool,
    /// Whether host microphone is shared.
    pub share_microphone: bool,
    /// Whether incoming remote control is allowed.
    pub allow_remote_control: bool,
    /// Stream access policy (`"auto"` or `"ask"`).
    pub stream_access_mode: String,
    /// Control access policy (`"auto"` or `"ask"`).
    pub control_access_mode: String,
    /// Playback audio volume `[0.0, 1.0]`.
    pub audio_volume: f32,
    /// Whether playback audio is muted.
    pub audio_muted: bool,
    /// Microphone volume `[0.0, 1.0]`.
    pub mic_volume: f32,
    /// Whether microphone is muted.
    pub mic_muted: bool,
    /// Whether viewer voice chat is enabled.
    pub viewer_voice_chat_enabled: bool,
    /// Whether bidirectional clipboard sync is enabled.
    pub clipboard_sync_enabled: bool,
    /// Viewer aspect stretch mode (`"Uniform"`, `"Fill"`, etc.).
    pub stretch_mode: String,
    /// Whether AIMD adaptive bitrate is active.
    pub enable_adaptive_bitrate: bool,
    /// Minimum adaptive bitrate floor in Mbps.
    pub min_adaptive_bitrate_mbps: i32,
    /// Maximum adaptive bitrate ceiling in Mbps.
    pub max_adaptive_bitrate_mbps: i32,
    /// Destination directory for received LAN file transfers.
    pub download_directory: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            engine: "dxgi".to_owned(),
            codec: "h264".to_owned(),
            fps: 60,
            quality: 85,
            bitrate_mbps: 15,
            resolution_tag: String::new(),
            transmission_preset: "balanced".to_owned(),
            show_advanced_settings: false,
            capture_source_id: "screen:0".to_owned(),
            capture_source_name: "Pantalla 1".to_owned(),
            share_audio: true,
            share_microphone: true,
            allow_remote_control: true,
            stream_access_mode: "auto".to_owned(),
            control_access_mode: "auto".to_owned(),
            audio_volume: 1.0,
            audio_muted: false,
            mic_volume: 1.0,
            mic_muted: false,
            viewer_voice_chat_enabled: true,
            clipboard_sync_enabled: true,
            stretch_mode: "Uniform".to_owned(),
            enable_adaptive_bitrate: true,
            min_adaptive_bitrate_mbps: 2,
            max_adaptive_bitrate_mbps: 25,
            download_directory: String::new(),
        }
    }
}

impl AppSettings {
    /// Applies a built-in [`TransmissionPreset`] to the encoding fields.
    pub fn apply_preset(&mut self, preset: TransmissionPreset) {
        preset.as_tag().clone_into(&mut self.transmission_preset);
        if let Some(params) = preset.parameters() {
            self.fps = params.fps;
            params.codec.clone_into(&mut self.codec);
            self.quality = params.quality;
            self.bitrate_mbps = params.bitrate_mbps;
        }
    }
}

/// JSON file store for [`AppSettings`], matching `SettingsService.cs`.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    settings_path: PathBuf,
    install_defaults_path: Option<PathBuf>,
}

impl SettingsStore {
    /// Creates a store targeting explicit file paths.
    #[must_use]
    pub fn new(settings_path: PathBuf, install_defaults_path: Option<PathBuf>) -> Self {
        Self {
            settings_path,
            install_defaults_path,
        }
    }

    /// Creates a store using the standard platform directories.
    #[must_use]
    pub fn with_default_paths() -> Self {
        let settings_path = platform::config_directory()
            .unwrap_or_default()
            .join("LanScreenShare")
            .join("settings.json");
        let install_defaults_path = platform::common_data_directory()
            .map(|dir| dir.join("LanScreenShare").join("install-defaults.json"));
        Self::new(settings_path, install_defaults_path)
    }

    /// Path to `settings.json`.
    #[must_use]
    pub fn settings_path(&self) -> &Path {
        &self.settings_path
    }

    /// Loads `settings.json`, falling back to defaults when missing or corrupt,
    /// and applies `install-defaults.json` when `download_directory` is blank.
    #[must_use]
    pub fn load(&self) -> AppSettings {
        let mut settings =
            read_json_or_none::<AppSettings>(&self.settings_path).unwrap_or_default();
        self.apply_install_defaults(&mut settings);
        settings
    }

    /// Atomically persists `settings` as pretty-printed `PascalCase` JSON.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the parent directory cannot be created or the
    /// file cannot be written.
    pub fn save(&self, settings: &AppSettings) -> io::Result<()> {
        if let Some(parent) = self.settings_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let payload = serde_json::to_string_pretty(settings)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let temp_path = temp_settings_path(&self.settings_path);
        std::fs::write(&temp_path, payload)?;
        if let Err(error) = std::fs::rename(&temp_path, &self.settings_path) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(error);
        }
        Ok(())
    }

    fn apply_install_defaults(&self, settings: &mut AppSettings) {
        if !settings.download_directory.trim().is_empty() {
            return;
        }
        let Some(defaults_path) = self.install_defaults_path.as_deref() else {
            return;
        };
        if let Some(defaults) = read_json_or_none::<InstallDefaultsConfig>(defaults_path) {
            let trimmed = defaults.default_download_directory.trim();
            if !trimmed.is_empty() {
                trimmed.clone_into(&mut settings.download_directory);
            }
        }
    }
}

fn read_json_or_none<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let raw = std::fs::read_to_string(path).ok()?;
    let without_bom = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    serde_json::from_str(without_bom).ok()
}

fn temp_settings_path(destination: &Path) -> PathBuf {
    let mut os = destination.as_os_str().to_os_string();
    os.push(format!(".{}.tmp", std::process::id()));
    PathBuf::from(os)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "lss-settings-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn deserializes_dotnet_pascal_case_settings_json() {
        let dotnet_json = r#"{
  "Engine": "gdi",
  "Codec": "jpeg",
  "Fps": 30,
  "Quality": 70,
  "BitrateMbps": 8,
  "ResolutionTag": "1280x720",
  "TransmissionPreset": "speed",
  "ShowAdvancedSettings": true,
  "CaptureSourceId": "screen:1",
  "CaptureSourceName": "Pantalla 2",
  "ShareAudio": false,
  "ShareMicrophone": false,
  "AllowRemoteControl": false,
  "StreamAccessMode": "ask",
  "ControlAccessMode": "ask",
  "AudioVolume": 0.5,
  "AudioMuted": true,
  "MicVolume": 0.25,
  "MicMuted": true,
  "ViewerVoiceChatEnabled": false,
  "ClipboardSyncEnabled": false,
  "StretchMode": "Fill",
  "EnableAdaptiveBitrate": false,
  "MinAdaptiveBitrateMbps": 4,
  "MaxAdaptiveBitrateMbps": 20,
  "DownloadDirectory": "C:\\Downloads\\LSS"
}"#;

        let parsed: AppSettings = serde_json::from_str(dotnet_json).unwrap();
        assert_eq!(parsed.engine, "gdi");
        assert_eq!(parsed.codec, "jpeg");
        assert_eq!(parsed.fps, 30);
        assert_eq!(parsed.transmission_preset, "speed");
        assert_eq!(parsed.download_directory, r"C:\Downloads\LSS");
        assert!(parsed.show_advanced_settings);
        assert!(!parsed.enable_adaptive_bitrate);
    }

    #[test]
    fn load_applies_install_defaults_when_download_directory_is_empty() {
        let temp = TempDir::new();
        let settings_path = temp.0.join("settings.json");
        let defaults_path = temp.0.join("install-defaults.json");
        std::fs::write(
            &defaults_path,
            r#"{ "DefaultDownloadDirectory": "  D:\\SharedDownloads  " }"#,
        )
        .unwrap();

        let store = SettingsStore::new(settings_path, Some(defaults_path));
        let loaded = store.load();
        assert_eq!(loaded.download_directory, r"D:\SharedDownloads");
        assert_eq!(loaded.fps, 60);
        assert_eq!(loaded.transmission_preset, "balanced");
    }

    #[test]
    fn save_and_reload_round_trips_and_preserves_pascal_case_keys() {
        let temp = TempDir::new();
        let settings_path = temp.0.join("nested").join("settings.json");
        let store = SettingsStore::new(settings_path.clone(), None);

        let mut settings = AppSettings::default();
        settings.apply_preset(TransmissionPreset::Quality);
        settings.download_directory = "/tmp/downloads".to_owned();
        store.save(&settings).unwrap();

        let raw_json = std::fs::read_to_string(&settings_path).unwrap();
        assert!(raw_json.contains("\"TransmissionPreset\": \"quality\""));
        assert!(raw_json.contains("\"BitrateMbps\": 15"));
        assert_eq!(store.load(), settings);
    }

    #[test]
    fn corrupt_settings_file_falls_back_to_defaults() {
        let temp = TempDir::new();
        let settings_path = temp.0.join("settings.json");
        std::fs::write(&settings_path, "{ not valid json").unwrap();

        let store = SettingsStore::new(settings_path, None);
        assert_eq!(store.load(), AppSettings::default());
    }
}
