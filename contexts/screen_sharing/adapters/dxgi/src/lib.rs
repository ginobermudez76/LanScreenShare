//! Windows DXGI Desktop Duplication capture adapter.
//!
//! Ports `DxgiScreenCaptureService` and `DxgiOutputSelector` from
//! `LanScreenShare.Media` onto the Rust `ScreenCaptureService` port.
//!
//! The crate is split in two halves:
//!
//! - Platform-independent modules ([`output`], [`cursor`], [`frame`],
//!   [`geometry`], [`scaling`], [`dirty`] and [`desktop`]) with unit tests
//!   that run on every host.
//! - A `cfg(windows)` backend that talks to DXGI, D3D11 and Win32 and is
//!   cross-checked for `x86_64-pc-windows-gnu` but can only be exercised on
//!   real Windows hardware.

pub mod cursor;
pub mod desktop;
pub mod dirty;
pub mod frame;
pub mod geometry;
pub mod output;
pub mod scaling;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{DxgiScreenCapture, DxgiTarget, dxgi_outputs, dxgi_sources};
