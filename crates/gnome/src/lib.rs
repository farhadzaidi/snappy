//! The GNOME on Wayland platform adapter.
//!
//! Wayland lets no ordinary program move other apps' windows, watch global input, or own
//! global shortcuts; on GNOME only GNOME Shell can. Snappy's GNOME Shell extension
//! (`crates/gnome/extension`) does those things when asked over the session bus and reports
//! what happens. Every decision stays here and in the engine.
//!
//! `App` owns the event loop, which turns the extension's events into engine events;
//! `GnomePlatform` is the engine thread's handle. Both share one bus connection.
#![cfg(target_os = "linux")]

mod app;
mod bus;
mod caps_lock;
mod displays;
mod error;
pub mod extension;
mod hotkeys;
mod keys;
mod menu;
mod messages;
mod platform;
pub mod protocol;
/// Snappy's own view of the desktop, for the tests to check against; built only for them.
#[cfg(feature = "reference")]
pub mod reference;
mod shared;
pub mod uninstall;
mod windows;

pub use app::{App, Stopper};
pub use error::GnomeError;
pub use platform::GnomePlatform;
