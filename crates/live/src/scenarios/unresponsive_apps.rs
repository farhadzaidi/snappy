//! Switching workspaces while an app doesn't answer, or answers slowly, as on a loaded
//! machine. Only macOS asks each app to move its own windows, so only there can an app hold
//! a switch up. A stopped fixture can't answer, so its frames are read only once it runs
//! again, and a starved one's only once it answers at once again.

use std::time::{Duration, Instant};

use snappy_core::geometry::{Point, Rect};
use snappy_engine::LogEvent;

use super::Outcome;
use super::support::{Context, FRAME_TOLERANCE, SETTLE_TIMEOUT, floating, near, parked, wait_for_frame};
use crate::fixture::Fixture;
use crate::hung_apps::Hung;
use crate::input::pause;

/// The windows of the app that stops answering, as many as a busy terminal has.
const SLOW_WINDOWS: [&str; 7] = [
    "slow-1", "slow-2", "slow-3", "slow-4", "slow-5", "slow-6", "slow-7",
];
/// The window of the app that keeps answering.
const OTHER_WINDOW: &str = "other-app";
/// How far each window opens from the one before, so every one shows a part of itself.
const CASCADE_STEP: f64 = 30.0;

/// How long a switch is watched before giving up: long enough to time one that waits out
/// every call to an app that doesn't answer.
const MEASURE_TIMEOUT: Duration = Duration::from_secs(90);
/// How soon a switch past an app that doesn't answer moves the rest: one wait for that app,
/// then the other windows.
const PAST_A_HUNG_APP_MS: f64 = 2000.0;
/// What Snappy says about windows an app that doesn't answer kept where they were.
const NOT_RESPONDING: &str = "isn't responding";
/// How long the starved app waits for the CPU before each request it answers: about what
/// each Accessibility call took while a starved app froze switching for most of a minute.
const STARVED_WAIT_MS: u64 = 80;
/// How long after one switch the next is asked for.
const TAKEOVER_AFTER_MS: u64 = 300;
/// How late a press may be handled while a switch runs: a switch hands control back after
/// each call to an app, and a call asks a starved app only a few questions.
const RESPONSIVE_INPUT_MS: f64 = 1000.0;

fn only_on_macos() -> Option<Outcome> {
    (!cfg!(target_os = "macos")).then(|| {
        Outcome::skipped(
            "Only macOS asks each app to move its own windows, so only there can an app hold up a switch.",
        )
    })
}

/// With one app stopped, a switch to an empty workspace parks the other app's window at once
/// and says the stopped app isn't responding. Once it answers again, switching again parks
/// its windows too, and the journal lists every parked window.
pub(super) fn switching_past_an_app_that_isnt_responding(context: &mut Context) -> Result<Outcome, String> {
    if let Some(skipped) = only_on_macos() {
        return Ok(skipped);
    }
    let mut other_app = context.fixture.another()?;
    let outcome = past_an_app_that_isnt_responding(context, &mut other_app);
    drop(other_app);
    outcome
}

fn past_an_app_that_isnt_responding(
    context: &mut Context,
    other_app: &mut Fixture,
) -> Result<Outcome, String> {
    let homes = open_slow_windows(context)?;
    other_app.open(OTHER_WINDOW, cascaded(context, SLOW_WINDOWS.len()), None, None)?;
    let other_home = other_app.frame(OTHER_WINDOW)?;
    other_app.focus(OTHER_WINDOW)?;
    pause(300);

    let statuses = context.logged(LogEvent::Status).len();
    let (parked_ms, active_ms, message) = {
        let _hung = Hung::stop(context.fixture.pid())?;
        context.press(&context.switch_key(2)?)?;
        let display = context.display.frame;
        wait_for_frame(
            other_app,
            OTHER_WINDOW,
            "a parked position",
            MEASURE_TIMEOUT,
            |frame| parked(display, frame),
        )?;
        let parked_ms = context.elapsed_ms();
        context.wait_active_within("workspace-2", MEASURE_TIMEOUT)?;
        let active_ms = context.elapsed_ms();
        let message = context
            .wait_logged(LogEvent::Status, statuses, SETTLE_TIMEOUT, |record| {
                record["message"]
                    .as_str()
                    .is_some_and(|message| message.contains(NOT_RESPONDING))
            })
            .map(|record| record["message"].as_str().unwrap_or_default().to_owned());
        (parked_ms, active_ms, message)
    };
    let timing = format!(
        "the other app's window parked after {parked_ms:.0} ms, workspace 2 was active after {active_ms:.0} ms"
    );
    if parked_ms.max(active_ms) > PAST_A_HUNG_APP_MS {
        return Err(format!(
            "{timing}, over {PAST_A_HUNG_APP_MS:.0} ms; Snappy said {:?}",
            said(context, statuses)
        ));
    }
    let message = message.map_err(|_| {
        format!(
            "Snappy never said an app isn't responding; it said {:?}",
            said(context, statuses)
        )
    })?;

    context.press(&context.switch_key(2)?)?;
    let mut parked_at = Vec::new();
    for id in SLOW_WINDOWS {
        context.wait_parked(id)?;
        parked_at.push(context.fixture.frame(id)?);
    }
    let pid = context.fixture.pid();
    let mut expected: Vec<Journaled> = homes
        .iter()
        .zip(&parked_at)
        .map(|(home, parked)| Journaled::new(pid, *home, *parked))
        .collect();
    expected.push(Journaled::new(
        other_app.pid(),
        other_home,
        other_app.frame(OTHER_WINDOW)?,
    ));
    wait_journal(context, "every parked window", |entries| {
        expected
            .iter()
            .all(|window| entries.iter().any(|entry| entry.is(window)))
    })?;

    context.press(&context.switch_key(1)?)?;
    for (id, home) in SLOW_WINDOWS.iter().zip(&homes) {
        context.wait_shown(id, *home)?;
    }
    wait_for_frame(other_app, OTHER_WINDOW, "its home", SETTLE_TIMEOUT, |frame| {
        near(frame, other_home)
    })?;
    context.wait_active("workspace-1")?;
    Ok(Outcome {
        elapsed_ms: Some(parked_ms),
        note: Some(format!("{timing}; Snappy said: {message}")),
        skipped: None,
    })
}

/// With one app starved, answering every request late, a switch asked for while another runs
/// takes over: the press is handled at once instead of after the first switch, and every
/// window ends where the newer switch says. An idle switch first proves every window is in
/// the workspace.
pub(super) fn switching_while_an_app_is_starved(context: &mut Context) -> Result<Outcome, String> {
    if let Some(skipped) = only_on_macos() {
        return Ok(skipped);
    }
    let homes = open_slow_windows(context)?;
    let idle_ms = switch_away_and_back(context, &homes)?;

    let shortcuts = context.logged(LogEvent::Shortcut).len();
    let switches = context.logged(LogEvent::WorkspaceSwitch).len();
    let statuses = context.logged(LogEvent::Status).len();
    context.fixture.starve(STARVED_WAIT_MS)?;
    let starved = switch_and_take_over(context, shortcuts, switches);
    let answering_again = context.fixture.starve(0);
    let (between_presses, switched_ms) = starved?;
    answering_again?;
    for (id, home) in SLOW_WINDOWS.iter().zip(&homes) {
        context.wait_shown(id, *home)?;
    }
    context.wait_active("workspace-1")?;
    let last = context
        .logged(LogEvent::WorkspaceSwitch)
        .split_off(switches)
        .pop();
    if last.as_ref().is_none_or(|record| record["to"] != "workspace-1") {
        return Err("a switch to workspace 2 ran after the switch back".to_owned());
    }
    let pid = context.fixture.pid();
    wait_journal(context, "no parked window", |entries| {
        !entries.iter().any(|entry| entry.pid == pid)
    })?;

    let late_ms = handled_late_ms(context, shortcuts, between_presses)?;
    let timing = format!(
        "an idle switch took {idle_ms:.0} ms; starved, the second press was handled {late_ms:.0} ms late"
    );
    if late_ms > RESPONSIVE_INPUT_MS {
        return Err(format!(
            "{timing}, over {RESPONSIVE_INPUT_MS:.0} ms; Snappy said {:?}",
            said(context, statuses)
        ));
    }
    Ok(Outcome {
        elapsed_ms: Some(switched_ms),
        note: Some(format!("{timing}; Snappy said {:?}", said(context, statuses))),
        skipped: None,
    })
}

/// Switch to workspace 2, then back to workspace 1 `TAKEOVER_AFTER_MS` after Snappy handled
/// the first press, and wait until the switch back is logged. Returns the time between the
/// presses and when the switch back was logged.
fn switch_and_take_over(
    context: &mut Context,
    shortcuts: usize,
    switches: usize,
) -> Result<(Duration, f64), String> {
    context.press(&context.switch_key(2)?)?;
    context.wait_logged(LogEvent::Shortcut, shortcuts, SETTLE_TIMEOUT, |_| true)?;
    let first_handled = Instant::now();
    pause(TAKEOVER_AFTER_MS);
    let between_presses = first_handled.elapsed();
    context.press(&context.switch_key(1)?)?;
    context.wait_logged(LogEvent::WorkspaceSwitch, switches, MEASURE_TIMEOUT, |record| {
        record["to"] == "workspace-1"
    })?;
    Ok((between_presses, context.elapsed_ms()))
}

/// Open the slow app's windows, each focused again once all are open so that Snappy knows
/// every one. Returns their frames.
fn open_slow_windows(context: &mut Context) -> Result<Vec<Rect>, String> {
    let mut homes = Vec::new();
    for (index, id) in SLOW_WINDOWS.iter().enumerate() {
        context.open(id, cascaded(context, index))?;
        homes.push(context.fixture.frame(id)?);
    }
    for id in SLOW_WINDOWS {
        context.focus(id)?;
    }
    Ok(homes)
}

fn cascaded(context: &Context, index: usize) -> Rect {
    floating(&context.display, CASCADE_STEP * index as f64)
}

/// Switch to an empty workspace and back. Returns how long parking every window took.
fn switch_away_and_back(context: &mut Context, homes: &[Rect]) -> Result<f64, String> {
    context.press(&context.switch_key(2)?)?;
    let mut parked_ms = 0.0;
    for id in SLOW_WINDOWS {
        parked_ms = context.wait_parked(id)?;
    }
    context.wait_active("workspace-2")?;
    context.press(&context.switch_key(1)?)?;
    for (id, home) in SLOW_WINDOWS.iter().zip(homes) {
        context.wait_shown(id, *home)?;
    }
    context.wait_active("workspace-1")?;
    Ok(parked_ms)
}

/// How much later Snappy handled the second of two presses than `between_presses`, the time
/// from when the first was seen handled to when the second was pressed, from when Snappy
/// logged each.
fn handled_late_ms(context: &Context, seen: usize, between_presses: Duration) -> Result<f64, String> {
    let handled: Vec<f64> = context
        .logged(LogEvent::Shortcut)
        .iter()
        .skip(seen)
        .filter_map(|record| record["t"].as_f64())
        .collect();
    let [first, second] = handled[..] else {
        return Err(format!("Snappy handled {} of the 2 presses", handled.len()));
    };
    Ok((second - first) * 1000.0 - between_presses.as_secs_f64() * 1000.0)
}

/// The messages Snappy showed after the first `seen`.
fn said(context: &Context, seen: usize) -> Vec<String> {
    context
        .logged(LogEvent::Status)
        .iter()
        .skip(seen)
        .filter_map(|record| record["message"].as_str().map(str::to_owned))
        .collect()
}

/// A window the journal lists as parked: its process, its home, and where it's hidden.
struct Journaled {
    pid: u32,
    home: Rect,
    parked: Point,
}

impl Journaled {
    fn new(pid: u32, home: Rect, parked: Rect) -> Self {
        Self {
            pid,
            home,
            parked: parked.origin(),
        }
    }

    /// The same window, hidden at the same spot, up to rounding.
    fn is(&self, other: &Journaled) -> bool {
        let (a, b) = (self.parked, other.parked);
        self.pid == other.pid
            && near(self.home, other.home)
            && (a.x - b.x).abs() <= FRAME_TOLERANCE
            && (a.y - b.y).abs() <= FRAME_TOLERANCE
    }
}

/// The windows the journal lists as parked; none when there's no journal.
fn journaled(context: &Context) -> Vec<Journaled> {
    let text = std::fs::read_to_string(context.daemon.paths().journal()).unwrap_or_default();
    let journal: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    journal["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            Some(Journaled {
                pid: u32::try_from(entry["key"]["pid"].as_u64()?).ok()?,
                home: serde_json::from_value(entry["frame"].clone()).ok()?,
                parked: serde_json::from_value(entry["parkedOrigin"].clone()).ok()?,
            })
        })
        .collect()
}

/// Wait until the journal's parked windows satisfy `done`, which Snappy writes as it parks
/// and shows them.
fn wait_journal(context: &Context, what: &str, done: impl Fn(&[Journaled]) -> bool) -> Result<(), String> {
    let started = Instant::now();
    while !done(&journaled(context)) {
        if started.elapsed() > SETTLE_TIMEOUT {
            return Err(format!("the journal never listed {what}"));
        }
        pause(20);
    }
    Ok(())
}
