//! Snappy's rules: where zones sit, how layouts are edited, and how windows are
//! placed. No operating-system dependencies and no I/O.

pub mod editor;
pub mod eligibility;
pub mod error;
pub mod geometry;
pub mod keys;
pub mod layout;
pub mod placement;
pub mod send_to_back;
pub mod settings;
pub mod shortcuts;
pub mod terminal_command;
pub mod window;
pub mod workspace;
