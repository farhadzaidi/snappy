//! What the runner and the fixture app say to each other: one JSON object per line.

use serde::{Deserialize, Serialize};
use snappy_core::geometry::{Point, Rect, Size};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    /// Open a window at `frame`'s origin with `frame`'s size as its content size.
    Open {
        id: String,
        frame: Rect,
        min_size: Option<Size>,
        /// Sizes change in steps of this much, like a terminal's character grid.
        grid: Option<Size>,
    },
    /// The window's outer frame, in top-left global points.
    Frame {
        id: String,
    },
    Focus {
        id: String,
    },
    Close {
        id: String,
    },
    /// Open a window as a new native tab of `into`, shown and focused. Only macOS makes each
    /// tab a window of its own.
    Tab {
        id: String,
        into: String,
    },
    /// Move tab `id` into a window of its own with its top left at `at`, as dragging it out
    /// of the tab bar does.
    TearOut {
        id: String,
        at: Point,
    },
    /// Make the window follow the user to the native desktop showing, as some apps' windows
    /// do, and bring it there now without activating the fixture; or let it stay on its
    /// desktop again. Only macOS keeps windows on desktops that aren't showing this way.
    FollowActiveSpace {
        id: String,
        on: bool,
    },
    /// Minimize the window, or restore it.
    Minimize {
        id: String,
        on: bool,
    },
    /// Enter or leave the system's full screen.
    FullScreen {
        id: String,
        on: bool,
    },
    /// Make the fixture's main thread wait `wait_ms` before each turn of its event loop, as
    /// a starved app's waits for the CPU, so it answers each request, Accessibility's
    /// included, about that late; 0 lets it run normally again. Only macOS asks an app's main
    /// thread for its windows' frames.
    Starve {
        wait_ms: u64,
    },
    /// Which window has keyboard focus, if one of the fixture's does.
    Focused,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub frame: Option<Rect>,
    /// The window with keyboard focus, for `Request::Focused`.
    pub focused: Option<String>,
    pub error: Option<String>,
}

impl Reply {
    pub fn frame(frame: Rect) -> Self {
        Self {
            frame: Some(frame),
            ..Self::default()
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            error: Some(message.into()),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_as_tagged_json() {
        let request = Request::Open {
            id: "a".into(),
            frame: Rect::new(10.0, 20.0, 300.0, 200.0),
            min_size: None,
            grid: Some(Size::new(7.0, 17.0)),
        };
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.starts_with(r#"{"op":"open","id":"a""#));
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request);
    }
}
