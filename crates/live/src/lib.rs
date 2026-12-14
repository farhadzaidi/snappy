//! Live tests: the real daemon, real windows, and real input, checked against what the
//! windows report about themselves. They run only inside a sandbox, a VM or a container,
//! never in the owner's session.

pub mod desktop;
pub mod display_mode;
pub mod fixture;
pub mod hung_apps;
pub mod input;
pub mod protocol;
pub mod scenarios;
pub mod screen;
pub mod session;
pub mod spaces;
