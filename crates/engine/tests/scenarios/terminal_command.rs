//! Adding the `snappy` command to the terminal from the settings, which the platform does in
//! the background, as it may wait on an administrator's password.

use snappy_core::terminal_command::TerminalCommand;
use snappy_fake::FakePlatform;
use snappy_ipc::{Command, ToApp};
use snappy_platform::PlatformEvent;

use crate::support::{app_state, command, event, live_engine, scenario};

fn without_the_command() -> FakePlatform {
    FakePlatform {
        terminal_command: TerminalCommand::Missing,
        ..FakePlatform::default()
    }
}

#[test]
fn the_settings_offer_the_command_only_where_the_platform_does() {
    scenario(|| async {
        let engine = live_engine("terminal-unoffered", FakePlatform::default());
        assert_eq!(app_state(&engine).terminal_command, TerminalCommand::Unavailable);
        let engine = live_engine("terminal-offered", without_the_command());
        assert_eq!(app_state(&engine).terminal_command, TerminalCommand::Missing);
    });
}

#[test]
fn adding_the_command_waits_for_the_platform_then_says_it_is_ready() {
    scenario(|| async {
        let engine = live_engine("terminal-added", without_the_command());
        command(&engine, Command::AddTerminalCommand);
        assert_eq!(app_state(&engine).terminal_command, TerminalCommand::Adding);
        command(&engine, Command::AddTerminalCommand);
        assert_eq!(
            engine.with_platform(|p| p.terminal_command_adds),
            1,
            "a second click while it's adding starts nothing"
        );

        engine.with_platform(|p| p.terminal_command = TerminalCommand::Ready);
        let added = "You can now run snappy in Terminal.";
        event(
            &engine,
            PlatformEvent::TerminalCommandAdded {
                added: true,
                message: added.into(),
            },
        );
        assert_eq!(app_state(&engine).terminal_command, TerminalCommand::Ready);
        let status = engine.status().unwrap();
        assert_eq!((status.message.as_str(), status.is_error), (added, false));
    });
}

#[test]
fn a_command_that_was_not_added_is_offered_again_with_the_reason() {
    scenario(|| async {
        let engine = live_engine("terminal-failed", without_the_command());
        command(&engine, Command::AddTerminalCommand);
        let failed = "Snappy couldn't add the snappy command. Try again.";
        event(
            &engine,
            PlatformEvent::TerminalCommandAdded {
                added: false,
                message: failed.into(),
            },
        );
        assert_eq!(app_state(&engine).terminal_command, TerminalCommand::Missing);
        let status = engine.status().unwrap();
        assert_eq!((status.message.as_str(), status.is_error), (failed, true));
    });
}

#[test]
fn a_file_that_isnt_snappys_is_refused_before_anything_starts() {
    scenario(|| async {
        let engine = live_engine("terminal-taken", without_the_command());
        let refusal = "Something else is already at /usr/local/bin/snappy, so Snappy left it as it is.";
        engine.with_platform(|p| p.terminal_command_refusal = Some(refusal.into()));
        engine.take_outbox();
        command(&engine, Command::AddTerminalCommand);
        assert!(engine.take_outbox().contains(&ToApp::Reply {
            id: 1,
            error: Some(refusal.to_owned().into()),
        }));
        assert_eq!(app_state(&engine).terminal_command, TerminalCommand::Missing);
        assert_eq!(engine.with_platform(|p| p.terminal_command_adds), 0);
    });
}
