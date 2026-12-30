//! Secure desktop host executable (Rust port of `LanScreenShare.SecureHost`).

use std::process::ExitCode;

use windows_secure_host::server::{SecureAgentPipeServer, SecureHostCliOptions};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(_options) = SecureHostCliOptions::try_parse_args(&args) else {
        return ExitCode::FAILURE;
    };
    let _ = SecureAgentPipeServer::sanitize_policy(None);
    ExitCode::SUCCESS
}
