//! rvt: configure Rapoo VT-series mice without the vendor application.
//!
//! The crate has no dependencies. Everything except `hid_windows` is pure and
//! testable without hardware. Unsafe code is confined to `hid_windows`.

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod backup;
pub mod buttons;
pub mod cli;
mod cli_exec;
pub mod device;
pub mod error;
pub mod keys;
pub mod macro_dev;
pub mod macros;
pub mod pairing;
pub mod profile;
pub mod profiles;
pub mod protocol;
pub mod settings;
pub mod status;
pub mod transport;

#[cfg(windows)]
pub mod hid_windows;

/// In-memory fake mouse and receiver: used by the tests, and by the window's demo mode
/// when the `demo` feature is on.
#[cfg(any(test, feature = "demo"))]
pub mod fake;
