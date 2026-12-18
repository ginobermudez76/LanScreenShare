//! Remote control domain.
//!
//! Pure model of input events and the `LSI2` wire codec. Platform injection
//! (`SendInput`, X11, Wayland) belongs to adapters.

pub mod injected_input;
pub mod input;
pub mod lsi2;
