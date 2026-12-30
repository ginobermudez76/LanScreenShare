//! Linux Wayland / `PipeWire` native adapters (Issue #59, Fase 5).

pub mod input_injector;
pub mod pipewire_audio;
pub mod portal;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{Arc, Mutex};

    use audio_app::ports::{AudioCaptureService, AudioObserver, AudioPlayerService};
    use audio_domain::protocol::CapturedAudioChunk;
    use remote_control_app::ports::InputSimulatorService;
    use remote_control_domain::input::{InputEventType, RemoteInputMessage};
    use screen_sharing_domain::capture::CaptureSource;

    use crate::input_injector::{LinuxInputBackend, WaylandInputInjector};
    use crate::pipewire_audio::{PipeWireAudioCapture, PipeWireAudioPlayer};
    use crate::portal::{PipeWireStreamInfo, PortalError, PortalSourceType, WaylandPortalSession};

    struct CollectAudio(Mutex<Vec<CapturedAudioChunk>>);

    impl AudioObserver for CollectAudio {
        fn on_audio_captured(&self, chunk: CapturedAudioChunk) {
            self.0.lock().unwrap().push(chunk);
        }
    }

    #[test]
    fn portal_session_tracks_pipewire_stream_and_restore_token() {
        assert_eq!(
            WaylandPortalSession::open(" ", PortalSourceType::Monitor, None),
            Err(PortalError::InvalidSessionHandle)
        );

        let mut session = WaylandPortalSession::open(
            "/org/freedesktop/portal/desktop/session/1",
            PortalSourceType::Monitor,
            None,
        )
        .unwrap();
        assert_eq!(session.source_type().to_portal_bitmask(), 1);

        session
            .activate(
                PipeWireStreamInfo {
                    node_id: 42,
                    width: 2560,
                    height: 1440,
                    restore_token: Some("tok-wayland-1".to_owned()),
                },
                true,
            )
            .unwrap();
        assert_eq!(session.restore_token(), Some("tok-wayland-1"));
        assert!(session.remote_desktop_granted());

        session.close();
        assert!(session.active_stream().is_none());
    }

    #[test]
    fn pipewire_capture_and_playback_satisfy_audio_ports() {
        let observer = Arc::new(CollectAudio(Mutex::new(Vec::new())));
        let mut capture = PipeWireAudioCapture::new();
        capture
            .start_capture_process(1234, observer.clone())
            .unwrap();
        assert!(capture.is_capturing());
        assert_eq!(capture.target_process_id(), Some(1234));

        let chunk = CapturedAudioChunk {
            data: vec![1, 2, 3, 4],
            ..CapturedAudioChunk::default()
        };
        capture.push_captured_chunk(chunk.clone());
        assert_eq!(observer.0.lock().unwrap().len(), 1);

        let mut player = PipeWireAudioPlayer::new();
        player.play_chunk(&chunk);
        assert!(player.is_playing());
        assert_eq!(player.current_buffered_duration_ms(), 20);
        assert_eq!(player.pop_next_chunk().unwrap().data, vec![1, 2, 3, 4]);
    }

    #[test]
    fn wayland_input_injector_maps_coordinates_and_releases_held_keys() {
        let mut injector = WaylandInputInjector::new(LinuxInputBackend::LibEiPortal);
        injector.set_target_source(&CaptureSource {
            width: 2560,
            height: 1440,
            ..CaptureSource::default()
        });

        injector.simulate_input(&RemoteInputMessage {
            event_type: InputEventType::KeyDown,
            key_code: 0x41,
            normalized_x: 0.5,
            normalized_y: 0.5,
            ..RemoteInputMessage::new(InputEventType::KeyDown)
        });
        assert_eq!(injector.active_hold_count(), 1);

        injector.release_injected_inputs();
        assert_eq!(injector.active_hold_count(), 0);
        assert_eq!(injector.dispatched_events().len(), 2);
    }
}
