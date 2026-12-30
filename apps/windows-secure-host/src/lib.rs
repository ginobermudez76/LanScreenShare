//! Secure desktop IPC host library (Issue #57).

pub mod protocol;
pub mod server;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use device_trust_domain::secure_desktop_policy::{
        PromptOnSecureDesktopStore, RegistryValue, SecureDesktopPolicyCheckResult,
    };
    use tokio::io::duplex;

    use crate::protocol::{AgentFrame, PIPE_NAME, decode_frame_payload, encode_frame_payload};
    use crate::server::{
        SecureAgentClient, SecureAgentPipeServer, SecureHostCliOptions, SecureHostRunMode,
    };

    struct DisabledPolicyStore;

    impl PromptOnSecureDesktopStore for DisabledPolicyStore {
        fn read_value(&self) -> std::io::Result<Option<RegistryValue>> {
            Ok(Some(RegistryValue::Int(0)))
        }

        fn write_enabled(&self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn cli_parses_service_and_pipe_flags() {
        let opts = SecureHostCliOptions::try_parse_args(&[
            "--service",
            "--pipe",
            "CustomPipe",
            "--parent-pid",
            "4321",
        ])
        .unwrap();
        assert_eq!(opts.mode, SecureHostRunMode::Service);
        assert_eq!(opts.pipe_name, "CustomPipe");
        assert_eq!(opts.parent_pid, Some(4321));

        let defaults = SecureHostCliOptions::try_parse_args(&[] as &[&str]).unwrap();
        assert_eq!(defaults.pipe_name, PIPE_NAME);
        assert_eq!(
            SecureAgentPipeServer::sanitize_policy(Some(&DisabledPolicyStore)),
            SecureDesktopPolicyCheckResult::RestoredToDefault
        );
    }

    #[test]
    fn binary_frame_payload_round_trips_in_little_endian() {
        let frame = AgentFrame {
            width: 1920,
            height: 1080,
            timestamp: 99_999,
            host_fps: 60,
            host_frame_time_ms: 14,
            format: "h264".to_owned(),
            data: vec![0, 0, 0, 1, 0x65],
        };
        let encoded = encode_frame_payload(&frame);
        let decoded = decode_frame_payload(&encoded).unwrap();
        assert_eq!(decoded, frame);
    }

    #[tokio::test]
    async fn ipc_client_and_server_exchange_ping_and_capture_status() {
        let (mut srv_stream, cli_stream) = duplex(64 * 1024);
        let server_task = tokio::spawn(async move {
            let mut server = SecureAgentPipeServer::new();
            server.serve_stream(&mut srv_stream).await.unwrap();
        });

        let mut client = SecureAgentClient::new(cli_stream);
        assert!(client.ping().await.unwrap());
        assert!(client.start_capture().await.unwrap().is_capturing);
        assert!(!client.stop_capture().await.unwrap().is_capturing);

        drop(client);
        server_task.await.unwrap();
    }
}
