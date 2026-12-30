//! Port of `SecureHostCliOptions`, `SecureAgentPipeServer`, `SecureAgentClient`,
//! and `SecureHostServiceManager`.

use device_trust_domain::secure_desktop_policy::{
    PromptOnSecureDesktopStore, SecureDesktopPolicyCheckResult, restore_if_disabled,
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::protocol::{
    AgentStatusSnapshot, PIPE_NAME, ProtocolError, SecureAgentMessageType, SecureAgentPacket,
    read_packet, write_packet,
};

/// Execution mode for `windows-secure-host`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecureHostRunMode {
    /// Interactive / child process pipe server.
    Interactive,
    /// Windows SCM Service mode (`--service`).
    Service,
}

/// Parsed CLI options for `windows-secure-host`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecureHostCliOptions {
    /// Execution mode.
    pub mode: SecureHostRunMode,
    /// Named pipe name (default [`PIPE_NAME`]).
    pub pipe_name: String,
    /// Optional parent host PID to monitor.
    pub parent_pid: Option<u32>,
}

impl SecureHostCliOptions {
    /// Parses `--service`, `--pipe <name>`, and `--parent-pid <pid>`.
    #[must_use]
    pub fn try_parse_args<S: AsRef<str>>(args: &[S]) -> Option<Self> {
        let mut mode = SecureHostRunMode::Interactive;
        let mut pipe_name = PIPE_NAME.to_owned();
        let mut parent_pid = None;

        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_ref();
            if arg.eq_ignore_ascii_case("--service") {
                mode = SecureHostRunMode::Service;
                i += 1;
            } else if arg.eq_ignore_ascii_case("--pipe") && i + 1 < args.len() {
                args[i + 1].as_ref().clone_into(&mut pipe_name);
                i += 2;
            } else if arg.eq_ignore_ascii_case("--parent-pid") && i + 1 < args.len() {
                parent_pid = args[i + 1].as_ref().parse::<u32>().ok();
                i += 2;
            } else {
                return None;
            }
        }
        Some(Self {
            mode,
            pipe_name,
            parent_pid,
        })
    }
}

/// Server-side IPC dispatcher for the secure desktop host.
#[derive(Default)]
pub struct SecureAgentPipeServer {
    capturing: bool,
}

impl SecureAgentPipeServer {
    /// Creates a new idle secure agent server.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs `SecureDesktopPolicySanitizer::restore_if_disabled` on startup.
    #[must_use]
    pub fn sanitize_policy(
        store: Option<&dyn PromptOnSecureDesktopStore>,
    ) -> SecureDesktopPolicyCheckResult {
        restore_if_disabled(store)
    }

    /// Serves framed IPC commands on `stream` until EOF.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError`] on malformed frames or I/O errors (clean EOF returns `Ok(())`).
    pub async fn serve_stream<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        stream: &mut S,
    ) -> Result<(), ProtocolError> {
        loop {
            let packet = match read_packet(stream).await {
                Ok(pkt) => pkt,
                Err(ProtocolError::Io(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(());
                }
                Err(err) => return Err(err),
            };
            if let Some(reply) = self.handle_packet(&packet) {
                write_packet(stream, &reply).await?;
            }
        }
    }

    fn handle_packet(&mut self, packet: &SecureAgentPacket) -> Option<SecureAgentPacket> {
        match packet.message_type {
            SecureAgentMessageType::Ping => Some(SecureAgentPacket {
                message_type: SecureAgentMessageType::Pong,
                payload: Vec::new(),
            }),
            SecureAgentMessageType::StartCapture => {
                self.capturing = true;
                Some(self.status_packet())
            }
            SecureAgentMessageType::StopCapture => {
                self.capturing = false;
                Some(self.status_packet())
            }
            _ => None,
        }
    }

    fn status_packet(&self) -> SecureAgentPacket {
        let snapshot = AgentStatusSnapshot {
            is_capturing: self.capturing,
            active_encoder_description: Some("RustSecureHost".to_owned()),
            is_hardware_accelerated: false,
        };
        let payload = serde_json::to_vec(&snapshot).unwrap_or_default();
        SecureAgentPacket {
            message_type: SecureAgentMessageType::StatusSnapshot,
            payload,
        }
    }
}

/// Client-side IPC helper talking to [`SecureAgentPipeServer`].
pub struct SecureAgentClient<S> {
    stream: S,
}

impl<S: AsyncRead + AsyncWrite + Unpin> SecureAgentClient<S> {
    /// Wraps an established pipe/duplex stream.
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    /// Sends a `Ping` and waits for `Pong`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError`] on I/O failure.
    pub async fn ping(&mut self) -> Result<bool, ProtocolError> {
        write_packet(
            &mut self.stream,
            &SecureAgentPacket {
                message_type: SecureAgentMessageType::Ping,
                payload: Vec::new(),
            },
        )
        .await?;
        let reply = read_packet(&mut self.stream).await?;
        Ok(reply.message_type == SecureAgentMessageType::Pong)
    }

    /// Sends `StartCapture` and reads the resulting [`AgentStatusSnapshot`].
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError`] on I/O or JSON failure.
    pub async fn start_capture(&mut self) -> Result<AgentStatusSnapshot, ProtocolError> {
        self.send_capture_command(SecureAgentMessageType::StartCapture)
            .await
    }

    /// Sends `StopCapture` and reads the resulting [`AgentStatusSnapshot`].
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError`] on I/O or JSON failure.
    pub async fn stop_capture(&mut self) -> Result<AgentStatusSnapshot, ProtocolError> {
        self.send_capture_command(SecureAgentMessageType::StopCapture)
            .await
    }

    async fn send_capture_command(
        &mut self,
        cmd: SecureAgentMessageType,
    ) -> Result<AgentStatusSnapshot, ProtocolError> {
        write_packet(
            &mut self.stream,
            &SecureAgentPacket {
                message_type: cmd,
                payload: Vec::new(),
            },
        )
        .await?;
        let reply = read_packet(&mut self.stream).await?;
        let snapshot = serde_json::from_slice(&reply.payload).map_err(|err| {
            ProtocolError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, err))
        })?;
        Ok(snapshot)
    }
}

/// Service registration metadata matching `SecureHostServiceManager.cs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecureHostServiceSpec {
    /// Windows SCM service name.
    pub service_name: String,
    /// Pipe name with restricted ACL (`LocalSystem` + `Administrators`).
    pub pipe_name: String,
}

impl Default for SecureHostServiceSpec {
    fn default() -> Self {
        Self {
            service_name: "LanScreenShareSecureHost".to_owned(),
            pipe_name: PIPE_NAME.to_owned(),
        }
    }
}
