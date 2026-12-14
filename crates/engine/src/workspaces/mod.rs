//! Running workspaces against real windows, split by what drives it: what the engine keeps
//! between events (`controller`), starting and stopping (`lifecycle`), visiting one window at
//! a time to carry a change out (`visiting`), passes and rounds of visits on the queue
//! (`rounds`), what a change knows while it visits (`access`), bringing windows into the
//! session (`members`), switching (`switching`), sending windows to another workspace
//! (`sending`), what the platform reports (`events`), keeping parked windows hidden
//! (`containment`), the journal of hidden windows (`journal`), and what a restart keeps
//! (`recovery`).

mod access;
mod containment;
mod controller;
mod events;
mod journal;
mod lifecycle;
mod members;
mod recovery;
mod rounds;
mod sending;
mod switching;
mod visiting;

pub use containment::CONTAINMENT_RETRY;
pub(crate) use containment::{pointer_released, window_moved};
pub(crate) use controller::WorkspaceController;
pub use events::DISPLAY_SETTLE;
pub(crate) use events::{
    app_terminated, displays_changed, focus_changed, native_desktop_changed, window_destroyed,
};
pub(crate) use lifecycle::{configure, configure_at_launch, detach, resume, stop};
pub use recovery::{windows_left_hidden, windows_may_be_hidden};
pub use rounds::{CATCH_UP_DELAY_SECONDS, SWITCH_BUDGET_SECONDS};
pub(crate) use sending::{AfterSend, send_and_stay, send_focused};
pub(crate) use switching::{SwitchFocus, cycle, remove_workspace, request_switch, shown_on_active_workspace};
