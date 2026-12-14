//! Input that waited too long to be handled. Input waits while the engine is busy, and a
//! press that waited longer than `STALE_INPUT` is dropped instead of acted on: a backlog of
//! shortcuts and clicks replayed as a burst, long after they were made, does what the user
//! no longer wants.

use std::time::Duration;

use snappy_core::shortcuts::HotKeyAction;
use snappy_platform::{Platform, PlatformEvent};

use crate::diagnostics::millis;
use crate::log_event::LogEvent;
use crate::state::{DragSession, EngineState};
use crate::{caps_lock, send_to_back};

/// Longest a press may wait and still be acted on. A step of a workspace change costs one
/// call to an app, about 1.3 s at most under the worst starvation measured, so a press that
/// waited longer means something stalled.
pub const STALE_INPUT: Duration = Duration::from_millis(1500);

const SKIPPED_SHORTCUT: &str = "Snappy was busy, so it skipped a shortcut. Press it again.";

/// A stall's dropped shortcuts are announced once; input handled in time ends the stall.
#[derive(Debug, Default)]
pub(crate) struct Stall {
    announced: bool,
}

/// Drop `event` when it's a press that waited `waited` and that's too long, doing what a
/// dropped press still must. Releases, modifier changes, Caps Lock, shortcuts that move no
/// window, and every other event are always handled, however late. Returns whether `event`
/// was dropped.
pub(crate) fn drop_if_stale<P: Platform>(
    core: &mut EngineState<P>,
    event: &PlatformEvent,
    waited: Duration,
) -> bool {
    if waited <= STALE_INPUT {
        core.stall.announced = false;
        return false;
    }
    let (kind, action) = match event {
        PlatformEvent::PointerDown { .. } => {
            drop_press(core);
            (Dropped::PointerDown, None)
        }
        PlatformEvent::PointerDragged { .. } => (Dropped::PointerDragged, None),
        PlatformEvent::HotKey(id) => {
            let Some(action) = moving_action(core, *id) else {
                return false;
            };
            drop_shortcut(core, &action);
            (Dropped::Shortcut, Some(action.name()))
        }
        _ => return false,
    };
    let (kind, waited_ms) = (kind.name(), millis(waited.as_secs_f64()).round());
    core.flag(
        LogEvent::InputDropped,
        || serde_json::json!({ "kind": kind, "action": action, "waitedMs": waited_ms }),
    );
    true
}

/// What kind of input was dropped, as the debug log names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dropped {
    PointerDown,
    PointerDragged,
    Shortcut,
}

impl Dropped {
    fn name(self) -> &'static str {
        match self {
            Dropped::PointerDown => "pointerDown",
            Dropped::PointerDragged => "pointerDragged",
            Dropped::Shortcut => "shortcut",
        }
    }
}

/// A press would have ended the drag still tracked, as one whose release went unheard.
fn drop_press<P: Platform>(core: &mut EngineState<P>) {
    if !matches!(core.drag, DragSession::Idle) {
        core.end_drag();
    }
}

/// The action of shortcut `id` when pressing it moves or restacks windows or changes
/// workspaces, the presses a late replay must not make.
fn moving_action<P: Platform>(core: &EngineState<P>, id: u32) -> Option<HotKeyAction> {
    if core.recording || !core.settings.snapping.shortcuts_enabled {
        return None;
    }
    let action = core.hotkey(id)?.action.clone();
    action.acts_on_windows().then_some(action)
}

/// A dropped shortcut still counts as another key for Caps Lock, and still replaces a press
/// of send to back under way, so a late release can't make that old press a hold. The user
/// is told once a stall.
fn drop_shortcut<P: Platform>(core: &mut EngineState<P>, action: &HotKeyAction) {
    caps_lock::note_other_input(core);
    if *action == HotKeyAction::SendToBack {
        send_to_back::forget_press(core);
    }
    if !std::mem::replace(&mut core.stall.announced, true) {
        core.announce_error(SKIPPED_SHORTCUT);
    }
}
