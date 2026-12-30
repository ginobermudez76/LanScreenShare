//! Slim Rust core for the iOS `ReplayKit` Broadcast Upload Extension (ADR-007).
//!
//! Compiled as a standalone `staticlib` without the Flutter engine or Dart VM
//! so resident memory stays well below iOS's 50 MiB `ReplayKit` extension ceiling.

pub mod config;
pub mod encoder;
pub mod session;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use audio_domain::protocol::AudioSourceType;
    use screen_sharing_domain::protocol::{HEADER_SIZE, MAGIC_H264, VideoHeader};

    use crate::config::{DEFAULT_APP_GROUP_ID, IosBroadcastConfig};
    use crate::encoder::{AudioSampleMeta, EncodedVideoFrameMeta, PacketizeError};
    use crate::session::IosBroadcastSession;

    #[test]
    fn ios_sender_always_disables_incoming_remote_control() {
        let config = IosBroadcastConfig::default();
        assert_eq!(config.app_group_id, DEFAULT_APP_GROUP_ID);
        assert!(!config.is_remote_control_allowed());

        let session = IosBroadcastSession::new(config);
        assert!(!session.is_remote_control_allowed());
    }

    #[test]
    fn packetizes_annex_b_h264_and_rejects_non_annex_b() {
        let mut session = IosBroadcastSession::new(IosBroadcastConfig::default());
        session.start();
        assert!(session.is_active());

        let meta = EncodedVideoFrameMeta {
            width: 1170,
            height: 2532,
            timestamp_ms: 42,
            host_fps: 60,
            frame_time_ms: 8,
        };
        assert_eq!(
            session.submit_video_frame(meta, &[0x67, 0x42, 0x00]),
            Err(PacketizeError::MissingAnnexBStartCode)
        );

        let annex_b = [0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1E];
        let packet = session.submit_video_frame(meta, &annex_b).unwrap();
        let header = VideoHeader::parse(&packet[..HEADER_SIZE]).unwrap();
        assert_eq!(header.magic, MAGIC_H264);
        assert_eq!(header.width, 1170);
        assert_eq!(header.data_length, 8);
        assert_eq!(&packet[HEADER_SIZE..], &annex_b);
        assert_eq!(session.video_frames_sent(), 1);
    }

    #[test]
    fn respects_audio_source_toggles_and_memory_budget() {
        let mut session = IosBroadcastSession::new(IosBroadcastConfig {
            capture_app_audio: true,
            capture_microphone: false,
            ..IosBroadcastConfig::default()
        });

        let app_pkt = session
            .submit_audio_sample(
                AudioSampleMeta {
                    source: AudioSourceType::DESKTOP,
                    sample_rate: 48_000,
                    channels: 2,
                    timestamp_ms: 100,
                },
                &[1, 2, 3, 4],
            )
            .unwrap();
        assert!(app_pkt.is_some());
        assert_eq!(session.audio_chunks_sent(), 1);

        let mic_pkt = session
            .submit_audio_sample(
                AudioSampleMeta {
                    source: AudioSourceType::MICROPHONE,
                    sample_rate: 48_000,
                    channels: 1,
                    timestamp_ms: 101,
                },
                &[5, 6],
            )
            .unwrap();
        assert!(mic_pkt.is_none());

        let healthy = IosBroadcastSession::check_memory_budget(18);
        assert!(healthy.within_target && !healthy.near_os_limit);
        let warning = IosBroadcastSession::check_memory_budget(46);
        assert!(!warning.within_target && warning.near_os_limit);
    }
}
