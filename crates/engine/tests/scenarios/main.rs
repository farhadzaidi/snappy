//! End-to-end behavior on the fake platform, one module per feature. `support` sets up
//! engines, acts like the user, and reads what the engine did.
#![allow(clippy::unwrap_used)]

mod caps_lock;
mod containment;
mod desktop_parking;
mod display_blink;
mod displays_during_changes;
mod dragging;
mod enrolling;
mod focus;
mod history;
mod layouts;
mod live_control;
mod nearest_empty;
mod partial;
mod passes;
mod pending_hides;
mod restarts;
mod selection;
mod send_to_back;
mod sending;
mod settings;
mod shortcuts;
mod snappy_key;
mod stale_input;
mod support;
mod swaps;
mod tabs;
mod terminal_command;
mod workspaces;
mod yielding;
