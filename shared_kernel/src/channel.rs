//! Channel kinds that a peer can attach to on a session.

/// A logical channel multiplexed over the session transport.
///
/// Each channel gets its own attachment token; a token issued for one channel
/// cannot be replayed on another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelType {
    /// Screen video stream.
    Video,
    /// Audio stream.
    Audio,
    /// Remote keyboard/mouse control.
    RemoteControl,
    /// File transfer.
    FileTransfer,
}

impl ChannelType {
    /// Stable lowercase name used in logs and protocol metadata.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
            Self::RemoteControl => "remote-control",
            Self::FileTransfer => "file-transfer",
        }
    }
}

impl std::fmt::Display for ChannelType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
