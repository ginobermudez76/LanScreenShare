//! macOS native adapters: `ScreenCaptureKit`, `CoreAudio`, `CGEvent` and TCC permissions (Issue #59, Fase 6).

pub mod audio;
pub mod capture;
pub mod input;
pub mod permissions;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use audio_app::ports::AudioPlayerService;
    use audio_domain::protocol::CapturedAudioChunk;
    use remote_control_app::ports::InputSimulatorService;
    use remote_control_domain::input::{InputEventType, RemoteInputMessage};
    use screen_sharing_domain::capture::CaptureSource;

    use crate::audio::CoreAudioPlayer;
    use crate::capture::{ScreenCaptureKitAdapter, ScreenCaptureKitConfig, ScreenCaptureKitError};
    use crate::input::CgEventInputInjector;
    use crate::permissions::MacOsPrivacyPermissions;

    #[test]
    fn screen_capture_kit_enforces_screen_recording_permission() {
        let mut adapter = ScreenCaptureKitAdapter::new(ScreenCaptureKitConfig::default());
        assert_eq!(
            adapter.start(MacOsPrivacyPermissions::default()),
            Err(ScreenCaptureKitError::ScreenRecordingPermissionDenied)
        );
        adapter
            .start(MacOsPrivacyPermissions {
                screen_recording_granted: true,
                ..MacOsPrivacyPermissions::default()
            })
            .unwrap();
        assert!(adapter.is_running());
        adapter.stop();
        assert!(!adapter.is_running());
    }

    #[test]
    fn cg_event_injector_requires_accessibility_and_maps_display_origin() {
        let mut injector = CgEventInputInjector::new(MacOsPrivacyPermissions::default());
        injector.set_target_source(&CaptureSource {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
            ..CaptureSource::default()
        });

        let msg = RemoteInputMessage {
            event_type: InputEventType::KeyDown,
            key_code: 0x0D,
            normalized_x: 0.5,
            normalized_y: 0.5,
            ..RemoteInputMessage::new(InputEventType::KeyDown)
        };
        injector.simulate_input(&msg);
        assert_eq!(injector.dispatched_events(), []);

        injector.set_permissions(MacOsPrivacyPermissions {
            accessibility_granted: true,
            ..MacOsPrivacyPermissions::default()
        });
        injector.simulate_input(&msg);
        assert_eq!(injector.dispatched_events().len(), 1);
        assert!((injector.dispatched_events()[0].display_x - 3200.0).abs() < f64::EPSILON);

        injector.release_injected_inputs();
        assert_eq!(injector.dispatched_events().len(), 2);
    }

    #[test]
    fn core_audio_player_queues_and_clears_chunks() {
        let mut player = CoreAudioPlayer::new();
        player.play_chunk(&CapturedAudioChunk {
            data: vec![7, 8, 9, 10],
            ..CapturedAudioChunk::default()
        });
        assert!(player.is_playing());
        assert_eq!(player.pop_next_chunk().unwrap().data, vec![7, 8, 9, 10]);
        player.stop();
        assert!(!player.is_playing());
    }
}
