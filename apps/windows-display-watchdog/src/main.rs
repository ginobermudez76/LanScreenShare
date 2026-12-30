//! Recovery watchdog executable for orphaned virtual displays (Issue #57).
//!
//! Port of `LanScreenShare.DisplayWatchdog/Program.cs`.

use std::process::ExitCode;

use wireless_display_app::ports::VirtualDisplayBackend;
use wireless_display_windows::topology::WindowsDisplayTopologyManager;
use wireless_display_windows::vdd_backends::{ParsecVddBackend, VirtualDriversVddBackend};
use wireless_display_windows::watchdog::{WatchdogCommandOptions, execute_recovery_if_orphaned};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(options) = WatchdogCommandOptions::try_parse_args(&args) else {
        return ExitCode::FAILURE;
    };

    let vdd = VirtualDriversVddBackend::new(cfg!(windows));
    let parsec = ParsecVddBackend::new(cfg!(windows));
    let topology = WindowsDisplayTopologyManager::default();
    let backends: [&dyn VirtualDisplayBackend; 2] = [&vdd, &parsec];

    let _ = execute_recovery_if_orphaned(&options, &backends, &topology);
    ExitCode::SUCCESS
}
