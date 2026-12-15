//! The app: a Tauri shell around the web UI. It relays daemon messages to the UI as
//! events and the UI's commands back to the daemon, and quits when its window closes.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod daemon;
mod links;
mod settings_file;
mod uninstall;
mod visibility;
mod window;

use std::path::PathBuf;

use snappy_ipc::Command;
use tauri::{AppHandle, State};

use crate::daemon::{Inbox, Outbox};
use crate::links::Link;
use crate::settings_file::SettingsFileError;
use crate::uninstall::{Outcome, Uninstall, UninstallError};
use crate::visibility::Visibility;

/// The web UI is listening; deliver the messages that arrived before it was.
#[tauri::command]
fn ui_ready(app: AppHandle, inbox: State<'_, Inbox>) {
    inbox.open(&app);
}

/// The UI has drawn: show the window.
#[tauri::command]
fn show_window(app: AppHandle, visibility: State<'_, Visibility>) {
    visibility.drawn(&app);
}

/// The frame of the display the window is on, or null when it can't be read.
#[tauri::command]
fn window_display_frame(app: AppHandle) -> Option<window::Frame> {
    window::current_display_frame(&app)
}

#[tauri::command]
fn send_command(id: u64, command: Command, outbox: State<'_, Outbox>) {
    outbox.send_command(id, command);
}

/// The text of the file the user chose to import. Async, so the file is read off the main thread.
#[tauri::command]
async fn read_settings_file(path: PathBuf) -> Result<String, SettingsFileError> {
    settings_file::read(&path)
}

/// Write exported settings to the file the user chose. Async, so it's written off the main thread.
#[tauri::command]
async fn write_settings_file(path: PathBuf, contents: String) -> Result<(), SettingsFileError> {
    settings_file::write(&path, &contents)
}

/// Remove Snappy as `snappy uninstall` does, relaying what it says on the uninstall event.
/// Async, so the window keeps drawing while it runs.
#[tauri::command]
async fn uninstall(
    app: AppHandle,
    uninstall: State<'_, Uninstall>,
    delete_settings: bool,
) -> Result<Outcome, UninstallError> {
    uninstall.run(&app, delete_settings)
}

/// Open one of the links at the foot of Settings. Async, so finding the file and starting its
/// viewer or the browser happen off the main thread.
#[tauri::command]
async fn open_link(app: AppHandle, link: Link) {
    links::open(&app, link);
}

/// Close the app, as after an uninstall that stopped part way left it with no daemon.
#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let (outbox, link) = daemon::open();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Inbox::default())
        .manage(Visibility::default())
        .manage(Uninstall::default())
        .manage(outbox.clone());
    // Only macOS needs a menu: there it is the system menu bar, and its Edit items give text
    // fields the standard shortcuts. Elsewhere it would sit inside the window, and the web
    // view handles those shortcuts itself.
    #[cfg(target_os = "macos")]
    let builder = builder.menu(window::menu);
    #[cfg(target_os = "macos")]
    let builder = activate_when_shown(builder);
    let built = builder
        .invoke_handler(tauri::generate_handler![
            ui_ready,
            show_window,
            send_command,
            window_display_frame,
            read_settings_file,
            write_settings_file,
            uninstall,
            open_link,
            quit
        ])
        .setup(move |app| {
            if let Some(link) = link {
                link.start(app.handle());
            }
            Visibility::start_deadline(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match built {
        Ok(app) => app,
        Err(error) => {
            eprintln!("snappy-app: {error}");
            std::process::exit(1);
        }
    };
    #[cfg(target_os = "macos")]
    let app = without_dock_icon(app);
    app.run(|_, _| {});
}

/// An accessory app, with no Dock icon or Command-Tab entry. Set before the event loop starts,
/// so it applies at launch: changed any later, macOS hands activation back to the app that had
/// it, and the window stays in front without taking clicks until the user switches away and back.
#[cfg(target_os = "macos")]
fn without_dock_icon(mut app: tauri::App) -> tauri::App {
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app
}

/// Keeps the app from taking activation at launch, so it becomes active once its window shows
/// (`visibility.rs`). The active app is sent the pointer's events, which back up while the
/// web view starts; the window server drops the backlog, and the activation with it, so the
/// window would show in front without taking clicks.
#[cfg(target_os = "macos")]
fn activate_when_shown(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.activate_ignoring_other_apps(false)
}

#[cfg(test)]
mod tests {
    /// Tauri takes the app's version from Cargo; the UI's package says the same.
    #[test]
    fn the_ui_package_carries_snappys_version() {
        let package = include_str!("../../ui/package.json");
        assert!(package.contains(&format!("\"version\": \"{}\"", env!("CARGO_PKG_VERSION"))));
    }

    /// The UI listens on the same event and invokes these commands by the same names.
    #[test]
    fn the_ui_names_the_shells_event_and_commands_alike() {
        let bridge = include_str!("../../ui/src/bridge/tauriBridge.ts");
        let commands = [
            "ui_ready",
            "show_window",
            "send_command",
            "window_display_frame",
            "read_settings_file",
            "write_settings_file",
            "uninstall",
            "open_link",
            "quit",
        ];
        let events = [crate::daemon::MESSAGE_EVENT, crate::uninstall::UNINSTALL_EVENT];
        for name in events.into_iter().chain(commands) {
            assert!(bridge.contains(&format!("\"{name}\"")), "{name}");
        }
    }

    /// The UI asks for the same arguments by the same names.
    #[test]
    fn the_ui_names_the_uninstalls_arguments_and_outcome_alike() {
        let bridge = include_str!("../../ui/src/bridge/tauriBridge.ts");
        assert!(bridge.contains("deleteSettings"));
        let outcome = serde_json::to_value(crate::uninstall::Outcome {
            succeeded: true,
            daemon_connected: false,
        })
        .unwrap();
        let ui = include_str!("../../ui/src/bridge/bridge.ts");
        for field in outcome.as_object().unwrap().keys() {
            assert!(ui.contains(&format!("{field}: boolean")), "{field}");
        }
    }

    /// The UI shows the same messages when a file fails without one.
    #[test]
    fn the_ui_words_file_failures_as_the_shell_does() {
        use crate::settings_file::SettingsFileError;
        let bridge = include_str!("../../ui/src/bridge/bridge.ts");
        for error in [SettingsFileError::Unreadable, SettingsFileError::Unwritable] {
            assert!(bridge.contains(&format!("\"{error}\"")), "{error}");
        }
    }
}
