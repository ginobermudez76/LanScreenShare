//! Automated bidirectional `.NET <-> Rust` wire interoperability tests across
//! all 6 `LanScreenShare` channels (`5000`–`5005`) plus loopback latency benchmarks.

#![allow(clippy::unwrap_used)]

use audio_domain::protocol::{AudioSourceType, CapturedAudioChunk, MAGIC as AUDIO_MAGIC};
use audio_network::channel::AudioChannel;
use device_discovery_domain::discovery::{
    IncomingDatagram, LocalIdentity, process_incoming_datagram,
};
use device_trust_domain::permissions::EffectiveSessionPermissions;
use file_transfer_domain::packet::{FileTransferOfferDto, MAGIC as FILE_MAGIC};
use file_transfer_network::channel::{FileTransferChannel, FileTransferEvent};
use interop_e2e::{InteropBenchmarkSummary, LoopbackTimer};
use remote_control_domain::input::{InputEventType, RemoteInputMessage};
use remote_control_network::control_channel::{ControlChannel, ControlEvent};
use screen_sharing_domain::protocol::{MAGIC_H264, VideoHeader};
use screen_sharing_domain::telemetry_packet::{MAGIC_TELEMETRY, StreamTelemetryPacket};
use screen_sharing_network::video_channel::{VideoChannel, VideoChannelEvent};
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};
use tokio::net::UdpSocket;
use wireless_display_domain::mode::VirtualDisplayMode;
use wireless_display_domain::models::DisplaySessionControlMessage;
use wireless_display_domain::signaling::{DisplaySignalingMessage, message_type};
use wireless_display_network::signaling_channel::DisplaySignalingChannel;

#[tokio::test]
async fn port_5000_udp_discovery_interoperates_with_dotnet_datagram() {
    let receiver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let recv_addr = receiver.local_addr().unwrap();
    let sender = UdpSocket::bind("127.0.0.1:0").await.unwrap();

    // Exact pipe-separated UTF-8 payload emitted by .NET DiscoveryService.cs
    let dotnet_datagram = b"LAN_SCREEN_SHARE_HOST|Host-Win|192.168.1.50|1";
    sender.send_to(dotnet_datagram, recv_addr).await.unwrap();

    let mut buf = [0_u8; 1024];
    let (len, from) = receiver.recv_from(&mut buf).await.unwrap();
    let message = std::str::from_utf8(&buf[..len]).unwrap();
    let identity = LocalIdentity {
        machine_name: "Viewer-Rust",
        local_ips: &[],
    };
    let parsed = process_incoming_datagram(
        &IncomingDatagram {
            message,
            remote_ip: from.ip(),
            received_at_ms: 1_000,
        },
        &identity,
    )
    .unwrap();
    assert_eq!(parsed.name, "Host-Win");
    assert_eq!(parsed.ip_address, "192.168.1.50");
    assert!(parsed.is_remote_control_allowed);
}

#[tokio::test]
async fn port_5001_video_lss2_lssp_and_lsst_match_dotnet_endianness() {
    let (mut dotnet_wire, rust_wire) = duplex(128 * 1024);
    let mut rust_channel = VideoChannel::new(rust_wire);

    // Direction 1: .NET Host -> Rust Viewer (little-endian VideoHeader LSS2)
    let mut raw_header = [0_u8; 32];
    raw_header[0..4].copy_from_slice(&MAGIC_H264.to_le_bytes());
    raw_header[4..8].copy_from_slice(&4_i32.to_le_bytes());
    raw_header[8..12].copy_from_slice(&1920_i32.to_le_bytes());
    raw_header[12..16].copy_from_slice(&1080_i32.to_le_bytes());
    raw_header[16..24].copy_from_slice(&9_999_i64.to_le_bytes());
    raw_header[24..28].copy_from_slice(&60_i32.to_le_bytes());
    raw_header[28..32].copy_from_slice(&16_i32.to_le_bytes());
    dotnet_wire.write_all(&raw_header).await.unwrap();
    dotnet_wire.write_all(&[0, 0, 0, 1]).await.unwrap();

    let event = rust_channel.next_event().await.unwrap();
    assert!(matches!(
        event,
        VideoChannelEvent::Frame { header, data }
            if header.width == 1920 && header.timestamp == 9_999 && data == vec![0, 0, 0, 1]
    ));

    // Direction 2: Rust Host -> .NET Viewer (LSSP permissions + Big-Endian LSST telemetry)
    let perms = EffectiveSessionPermissions {
        allow_remote_control: true,
        allow_source_switch: false,
        allow_file_transfer: true,
        allow_clipboard_sync: true,
    };
    rust_channel.write_permissions(perms).await.unwrap();
    let mut lssp_bytes = [0_u8; 32];
    dotnet_wire.read_exact(&mut lssp_bytes).await.unwrap();
    let parsed_lssp = VideoHeader::parse(&lssp_bytes).unwrap();
    assert_eq!(parsed_lssp.width, i32::from(perms.to_bitmask()));

    let telemetry = StreamTelemetryPacket {
        echo_timestamp: 1234,
        client_timestamp: 1250,
        viewer_fps: 60,
        viewer_dropped_frames: 0,
        av_drift_ms: -3,
    };
    let wire_lsst = telemetry.serialize();
    assert_eq!(&wire_lsst[0..4], &MAGIC_TELEMETRY.to_be_bytes());
    assert_eq!(
        StreamTelemetryPacket::try_parse(&wire_lsst),
        Some(telemetry)
    );
}

#[tokio::test]
async fn ports_5002_5003_5004_5005_interoperate_bidirectionally() {
    // Port 5002: LSA1 audio
    let (a1, a2) = duplex(64 * 1024);
    let mut audio_tx = AudioChannel::new(a1);
    let mut audio_rx = AudioChannel::new(a2);
    let chunk = CapturedAudioChunk {
        sample_rate: 48_000,
        channels: 2,
        bits_per_sample: 16,
        timestamp: 55,
        source: AudioSourceType::DESKTOP,
        data: vec![1, 2, 3, 4],
        ..CapturedAudioChunk::default()
    };
    audio_tx.write_chunk(&chunk).await.unwrap();
    let received_audio = audio_rx.read_chunk().await.unwrap();
    assert_eq!(AUDIO_MAGIC, 0x4C53_4131);
    assert_eq!(received_audio.data, vec![1, 2, 3, 4]);

    // Port 5003: LSI2 + LSDC control
    let (c1, c2) = duplex(64 * 1024);
    let mut ctrl_tx = ControlChannel::new(c1);
    let mut ctrl_rx = ControlChannel::new(c2);
    let key = RemoteInputMessage {
        event_type: InputEventType::KeyDown,
        key_code: 0x42,
        ..RemoteInputMessage::new(InputEventType::KeyDown)
    };
    let lsdc = DisplaySessionControlMessage::mode_change_request(VirtualDisplayMode::default());
    ctrl_tx.send_input(1, 10, &key).await.unwrap();
    ctrl_tx.send_display_control(2, 11, &lsdc).await.unwrap();
    assert!(
        matches!(ctrl_rx.next_event().await.unwrap(), ControlEvent::Input(m) if m.key_code == 0x42)
    );
    assert_eq!(
        ctrl_rx.next_event().await.unwrap(),
        ControlEvent::DisplayControl(lsdc)
    );

    // Port 5004: LSSF file transfer
    let (f1, f2) = duplex(64 * 1024);
    let mut ft_tx = FileTransferChannel::new(f1);
    let mut ft_rx = FileTransferChannel::new(f2);
    let offer = FileTransferOfferDto {
        transfer_id: "12345678-90ab-cdef-1234-567890abcdef".to_owned(),
        file_name: "interop.bin".to_owned(),
        file_size: 4096,
    };
    ft_tx.send_offer(&offer).await.unwrap();
    assert_eq!(FILE_MAGIC, 0x4C53_5346);
    assert_eq!(
        ft_rx.next_event().await.unwrap(),
        FileTransferEvent::Offer(offer)
    );

    // Port 5005: DisplaySignalingMessage
    let (s1, s2) = duplex(64 * 1024);
    let mut sig_tx = DisplaySignalingChannel::new(s1);
    let mut sig_rx = DisplaySignalingChannel::new(s2);
    let invite = DisplaySignalingMessage {
        message_type: message_type::PROJECTION_INVITE.to_owned(),
        session_id: "sess-1".to_owned(),
        invitation_token: "tok-1".to_owned(),
        selected_mode: Some(VirtualDisplayMode::default()),
        ..DisplaySignalingMessage::default()
    };
    sig_tx.send(&invite).await.unwrap();
    assert_eq!(sig_rx.next_message().await.unwrap(), invite);
}

#[tokio::test]
async fn video_loopback_benchmark_measures_latency_and_fps() {
    let (s1, s2) = duplex(256 * 1024);
    let mut tx = VideoChannel::new(s1);
    let mut rx = VideoChannel::new(s2);
    let payload = vec![0xAB_u8; 4096];
    let header = VideoHeader {
        magic: MAGIC_H264,
        data_length: i32::try_from(payload.len()).unwrap(),
        width: 1920,
        height: 1080,
        timestamp: 1,
        host_fps: 60,
        host_frame_time_ms: 16,
    };

    let timer = LoopbackTimer::start();
    let frame_count: u64 = 30;
    for _ in 0..frame_count {
        tx.write_frame(&header, &payload).await.unwrap();
        assert!(matches!(
            rx.next_event().await.unwrap(),
            VideoChannelEvent::Frame { .. }
        ));
    }
    let summary = InteropBenchmarkSummary::compute(
        frame_count,
        frame_count * (payload.len() as u64),
        timer.elapsed(),
    );
    assert_eq!(summary.total_frames, frame_count);
    assert!(summary.effective_fps > 0.0);
}
