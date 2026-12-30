//! Binary viewer-to-host telemetry packet (`LSST`).
//!
//! Port of `LanScreenShare.Core.Models.StreamTelemetryPacket`.
//! Unlike [`crate::protocol::VideoHeader`] (little-endian), `LSST` is written
//! in **big-endian** using .NET `BinaryPrimitives.Write*BigEndian`.

/// Magic for a viewer telemetry packet (`"LSST"`).
pub const MAGIC_TELEMETRY: u32 = 0x4C53_5354;
/// Fixed wire size of a telemetry packet in bytes.
pub const TELEMETRY_PACKET_SIZE: usize = 32;

/// Compact 32-byte telemetry packet sent by the viewer to the host (`LSST`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamTelemetryPacket {
    /// Host timestamp echoed back for exact host-clock RTT calculation.
    pub echo_timestamp: i64,
    /// Local viewer timestamp.
    pub client_timestamp: i64,
    /// Actual decode/render FPS observed on the viewer.
    pub viewer_fps: i32,
    /// Frames dropped on the viewer.
    pub viewer_dropped_frames: i32,
    /// Measured Audio - Video drift in milliseconds.
    pub av_drift_ms: i32,
}

impl StreamTelemetryPacket {
    /// Serializes the packet in the 32-byte big-endian wire layout.
    #[must_use]
    pub fn serialize(self) -> [u8; TELEMETRY_PACKET_SIZE] {
        let mut buffer = [0_u8; TELEMETRY_PACKET_SIZE];
        buffer[0..4].copy_from_slice(&MAGIC_TELEMETRY.to_be_bytes());
        buffer[4..12].copy_from_slice(&self.echo_timestamp.to_be_bytes());
        buffer[12..20].copy_from_slice(&self.client_timestamp.to_be_bytes());
        buffer[20..24].copy_from_slice(&self.viewer_fps.to_be_bytes());
        buffer[24..28].copy_from_slice(&self.viewer_dropped_frames.to_be_bytes());
        buffer[28..32].copy_from_slice(&self.av_drift_ms.to_be_bytes());
        buffer
    }

    /// Parses a telemetry packet from the start of `source`.
    ///
    /// Returns `None` when `source` is shorter than 32 bytes or does not begin
    /// with [`MAGIC_TELEMETRY`].
    #[must_use]
    pub fn try_parse(source: &[u8]) -> Option<Self> {
        if source.len() < TELEMETRY_PACKET_SIZE {
            return None;
        }
        let magic = read_be_u32(source, 0)?;
        if magic != MAGIC_TELEMETRY {
            return None;
        }

        Some(Self {
            echo_timestamp: read_be_i64(source, 4)?,
            client_timestamp: read_be_i64(source, 12)?,
            viewer_fps: read_be_i32(source, 20)?,
            viewer_dropped_frames: read_be_i32(source, 24)?,
            av_drift_ms: read_be_i32(source, 28)?,
        })
    }
}

fn read_be_u32(source: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = source.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(bytes))
}

fn read_be_i32(source: &[u8], offset: usize) -> Option<i32> {
    let bytes: [u8; 4] = source.get(offset..offset + 4)?.try_into().ok()?;
    Some(i32::from_be_bytes(bytes))
}

fn read_be_i64(source: &[u8], offset: usize) -> Option<i64> {
    let bytes: [u8; 8] = source.get(offset..offset + 8)?.try_into().ok()?;
    Some(i64::from_be_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_size_and_ascii_magic_match_dotnet_reference() {
        let bytes = StreamTelemetryPacket::default().serialize();
        assert_eq!(bytes.len(), TELEMETRY_PACKET_SIZE);
        assert_eq!(&bytes[0..4], b"LSST");
    }

    #[test]
    fn serialize_and_parse_round_trips_all_fields() {
        let original = StreamTelemetryPacket {
            echo_timestamp: 1_730_000_000_123,
            client_timestamp: 1_730_000_000_150,
            viewer_fps: 60,
            viewer_dropped_frames: 2,
            av_drift_ms: -12,
        };

        let bytes = original.serialize();
        assert_eq!(StreamTelemetryPacket::try_parse(&bytes), Some(original));
    }

    #[test]
    fn rejects_short_buffer_and_corrupted_magic() {
        assert_eq!(StreamTelemetryPacket::try_parse(&[0_u8; 31]), None);

        let mut bytes = StreamTelemetryPacket {
            echo_timestamp: 1000,
            client_timestamp: 2000,
            ..StreamTelemetryPacket::default()
        }
        .serialize();
        bytes[0] = 0xFF;
        assert_eq!(StreamTelemetryPacket::try_parse(&bytes), None);
    }
}
