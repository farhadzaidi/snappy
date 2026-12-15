# The daemon and the app

This page is for anyone changing how Snappy starts, stops, or talks to its window. It covers the two programs' lifetimes, the threads inside the daemon, the messages between the daemon and the app, and how the app is put together.

## How the daemon starts

The daemon, `snappy`, understands one subcommand, these flags, and two environment variables. Their names are defined in `crates/platform/src/launch.rs`, and `apps/snappy/src/arguments.rs` reads them.

- `--background` starts it quietly, as the login item does. Started any other way, as when someone opens Snappy from a launcher, it also opens Snappy's window.
- `--version` prints the version, such as `Snappy 1.0.0`, and exits. It's useful in bug reports.
- `snappy uninstall` removes Snappy: everything it added, its files, and the program. After it, `--delete-settings` deletes the settings file too, `--yes` goes ahead without asking, and `--force` goes on when windows Snappy hid can't be brought back, and removes the program when something else couldn't be removed. Settings' **Uninstall Snappy** button runs it too. [Uninstalling](#uninstalling) explains it.
- `SNAPPY_HOME=<folder>` keeps every file Snappy writes in that folder instead of the usual places. The tests use it to run the daemon against scratch settings.
- `SNAPPY_DEBUG=1` turns the debug log on, whatever the settings say.

Anything else on the command line is refused with a short message and exit status 2, so a mistyped option never starts the daemon instead. The one exception is the `-psn_…` argument older macOS adds when it launches an app.

On Linux, the daemon then picks an adapter for the session it's in: GNOME on Wayland, KDE Plasma on Wayland, or X11 for everything else. [Linux](platforms/linux.md#picking-an-adapter) explains how.

## Two threads, and why

The daemon runs on two threads.

The **main thread** belongs to the adapter. It runs the OS's event loop, because AppKit and Win32 insist on it, along with everything that has to live there: input hooks, shortcuts, the overlay, the tray. It doesn't decide anything. It turns what happens into events and passes them on.

The **engine thread** runs the engine, in a single-threaded Tokio runtime (`apps/snappy/src/runtime.rs`). It reads and moves windows through the adapter, and sends work that must happen on the main thread, such as drawing the overlay, back to it.

```mermaid
flowchart LR
  main["Main thread: the OS event loop"] -->|"events"| engine["Engine thread"]
  engine -->|"read and move windows"| os["Other apps' windows"]
  engine -.->|"draw zones, register shortcuts"| main
```

Neither thread waits on the other for long, so a slow app can't freeze the pointer, and the engine's state needs no locks because only one thread ever touches it.

If the engine thread ends for any reason, a panic included, the adapter's loop stops too. The daemon exits rather than holding windows and keys with nothing behind them, and its next start picks up from the saved files.

## Only one Snappy at a time

Only one daemon runs per user. Launching a second one asks the running one to open Snappy's window, and then the second one exits. Each OS does this its own way:

- **macOS** takes a lock on `daemon.lock` in Snappy's state folder. Opening Snappy.app again reaches the running daemon as a reopen.
- **Linux** takes a lock on `snappy.lock` in `$XDG_RUNTIME_DIR`. A second launch sends the running daemon `SIGUSR1`.
- **Windows** holds a named mutex. A second launch signals a named event.

The platform pages have the details.

## How the app starts

The daemon starts the app, `snappy-app`, when someone asks for Snappy's window: from the menu's **Open Snappy…**, or by launching Snappy again. It passes the app `--daemon` and connects to its standard input and output (`apps/snappy/src/app_process.rs`).

Those pipes are the only connection between the two. There's no socket to find or secure, and the app can't outlive the daemon that started it. That's also why the two programs are always installed side by side: the daemon looks for `snappy-app` next to its own executable, or, inside the macOS app, at `Contents/Helpers/Snappy App.app`.

The window starts hidden and shows once the UI has drawn. The web view takes a moment to start, and a window shown before then would sit empty and ignore clicks. If the UI hasn't drawn within 3 seconds, the window shows anyway, so a UI that fails to start still leaves a window to close (`src/visibility.rs`). On macOS the app is an accessory app from launch, with no Dock icon; switching to that only once the window showed would hand activation back to the app that had it, leaving the window in front but not taking clicks. It also stays inactive until the window shows: the active app is sent the pointer's events, which back up while the web view starts, and when the window server drops that backlog it drops the activation with it.

The app quits when its window closes, and when the daemon closes the pipes, except while an uninstall it started runs ([From Snappy's window](#from-snappys-window)). If someone asks for the window while the app is already running, the daemon tells it to come forward, first switching to the workspace the window is in if that workspace isn't showing.

## What the two programs say to each other

Each message is JSON, sent as a 4-byte little-endian length and then that many bytes. A message can be at most 8 MB. The messages and their framing are defined in `crates/ipc`.

```mermaid
sequenceDiagram
  participant App as The app
  participant Daemon as The daemon
  App->>Daemon: Hello, with the protocol version
  Daemon->>App: Hello, with the protocol version
  App->>Daemon: Command, with an ID
  Daemon->>App: Reply, with the same ID, or a refusal
  Daemon->>App: State: everything the app shows
```

**Hello** comes first, from both sides. If the protocol versions differ, the app exits, so an app and a daemon from different builds never misread each other.

**Commands** are what people do in Snappy's window: save a layout, record a shortcut, add a workspace. Each one gets a **reply** with the same ID. When the daemon says no, the reply carries a short message for the user. If the problem is a clash with one of Snappy's own shortcuts, it also names that shortcut, so the app can point at it.

**State** follows every command. It's the whole picture, not a change, so there's no partial update for the app to get wrong.

Three other messages go from the daemon to the app. One answers whether a chord is free to use as a shortcut. One carries the settings as text for exporting. And one asks the app to bring its window forward.

### Why the app opens import and export files

When someone imports or exports settings, the app shows the file picker, reads or writes the chosen file, and sends the daemon only the text. The daemon still checks that text and refuses anything that isn't valid settings.

That keeps the file in the program that showed the picker, and the daemon never opens a path it was sent: it only checks text, the same way on every platform.

## Inside the app

The app is two layers.

**A Rust shell**, in `apps/app/src-tauri`, built with Tauri. It passes messages between the pipes and the web UI, adds the Edit menu that text fields on macOS need for copy and paste, reports which display the window is on, shows the window when the UI says it has drawn or after a deadline, reads and writes import and export files (`src/settings_file.rs`), runs the uninstall Settings asks for (`src/uninstall.rs`), and opens the links at the foot of Settings (`src/links.rs`). Its content security policy allows only bundled files, and its one plugin is the file dialog.

**A React UI**, in `apps/app/ui/src`. It has four pages, Layouts, Editor, Workspaces, and Settings, each in a folder of its own. `state/daemonClient.ts` sends commands and turns each new state into what the pages draw.

### Core, as WebAssembly

The UI never works out a rule itself. Where a zone lands, what an editor gesture does, whether two shortcuts clash, what a shortcut is called: it asks core, compiled to WebAssembly by `crates/wasm` and loaded by `core/snappyCore.ts`.

That's why a zone drawn in the editor lands exactly where the daemon puts the window, and why a clash the shortcut recorder reports is the one the daemon would.

### The layout editor

Every editing step is a rule in `crates/core/src/editor/` that takes zones and gives back zones: moving, resizing, drawing, cutting, merging, pasting, snapping to guides, and repairing overlaps. A property test checks that no sequence of steps leaves zones overlapping, too small, or more than 32 of them.

The UI keeps the draft, the selection, the clipboard, and undo (`editor/draft.ts` and `editor/editorStore.ts`), and sends the finished layout when it's saved.

### The fake daemon

`apps/app/ui/src/bridge/fake/` stands in for the real daemon during development and in the UI's tests. It speaks the same messages and applies commands with the real core rules, so the UI behaves as it would against the real thing. [CONTRIBUTING.md](../CONTRIBUTING.md#working-on-the-app-in-a-browser) shows how to use it.

### The fine print at the foot of Settings

Under the last group, Settings shows Snappy's version, its author, and that it's free software under the GNU GPL, version 3 or later, then four links: **License**, **Source code**, **Report a bug**, and **Third-party notices** (`settings/About.tsx`). The version is the one Tauri reports for the app, which comes from Cargo.

The UI names a link, never an address, and the shell decides where it leads, so the window can't have it open anything else. Source code opens the repository and Report a bug its issues, in the browser. License and Third-party notices open the `LICENSE` and `THIRD-PARTY-NOTICES.md` installed with the program, in the system's viewer for them: on macOS in `Snappy.app/Contents/Resources`, on Windows beside the programs, and on Linux in `share/licenses/snappy-app` under the folder whose `bin` holds them, as the packages and the tarball install them. When the file isn't there, as in a development build, or the system reports it can't open it, the link opens that file in the repository at the version's tag instead. The shell opens them with the opener plugin's functions, without the plugin's commands, so the web view has no way to open anything itself.

## Adding a command

1. Add a variant to `Command` in `crates/ipc/src/command.rs`.
2. Handle it in `crates/engine/src/commands.rs`. If it changes settings, write the change itself as a rule in core's `settings` module, so the fake daemon can run it too.
3. Send it from the UI, and teach the fake daemon in `apps/app/ui/src/bridge/fake/` to apply it.

## Keeping Rust and TypeScript in step

Some values exist on both sides, such as the protocol version, operation and event names, and error codes. Each is checked by a Rust test that reads the TypeScript source. For example, a test in `crates/ipc/src/messages.rs` checks that the fake daemon speaks the same protocol version as the real one.

## Quitting, or stopping for a restart

The daemon can stop in two ways, and the difference is what happens to windows hidden in other workspaces.

**Quitting** brings every hidden window back on screen first. The menu's **Quit** does this. So do `SIGTERM`, `SIGINT`, and `SIGHUP` on macOS and Linux, a quit Apple Event on macOS (logging out sends one, and so do scripts), and on Windows a close request, the session ending, or Ctrl+C in a console.

**Stopping for a restart** leaves every window where it is. `SIGUSR2` does this on macOS and Linux, and on Windows, which has no such signal, setting the named event `Local\Snappy.Restart`. The installers do this before replacing a running Snappy, and start it again afterwards. The next start puts each window back in its workspace without moving it.

A crash leaves things as stopping for a restart does. [Restarts](features.md#after-a-restart-or-a-crash) explains how windows are recognized again.

## Uninstalling

`snappy uninstall` removes Snappy from the computer (`apps/snappy/src/uninstall/`): it undoes everything Snappy added to the system, deletes its files except the settings, and removes the program the way it was installed. It works through the same code that makes each change. The uninstall scripts in `tools/uninstall/`, published with each release, only find the installed program and run it. It's the complete uninstall, whichever way Snappy was installed; an installer's own uninstall does less ([below](#when-an-installer-removes-snappy)).

1. **It refuses to run as root** on macOS and Linux, since root's home folder isn't the person's. When removing the program needs an administrator, it asks for the password itself, through sudo when there's a terminal for sudo to ask in or sudo needs no password, and otherwise through the system's own password dialog: `osascript`'s `do shell script … with administrator privileges` on macOS, and polkit's `pkexec` on Linux when it's installed (each adapter's `admin` module). Each removal asks once, whatever it takes.
2. **It finds how the program was installed** (each adapter's `installation` module, below) and says so. A copy it can't place, such as a development build, has its changes and files removed, and the program stays.
3. **It asks once**, in the terminal, before changing anything: "Uninstall Snappy, keeping your settings?", or "…and delete your settings?" with `--delete-settings`. When removing the program needs sudo, the question says so first. It reads the answer from the terminal itself (`/dev/tty`, or `CONIN$` on Windows), so it still asks when its input comes through a pipe. With no terminal to ask in, it stops unless given `--yes`; on Windows it opens a console window of its own to ask in instead, as when Settings → Apps runs it, and keeps it open until Enter is pressed, so what it said can be read.
4. **It quits the running daemon** as Quit does, so hidden windows come back and Caps Lock is given back, and waits up to 30 seconds. On macOS and Linux it sends `SIGTERM` to the process ID in the daemon's lock file; on Windows it sends the daemon's hidden window a close request and waits on its mutex. If the daemon doesn't quit, it stops there. It says windows couldn't be brought back only when the journal still lists one last seen hidden: the journal outlives a quit for the windows it brought back, listing the spots their hides went to, which a late hide may still reach (`windows_left_hidden`). Then it stops there too, before removing anything, since the journal is the only record of where those windows are and only Snappy can bring them back: it says to open Snappy, quit it from its menu, and run it again. `--force` goes on anyway, leaving them hidden.
5. **When nothing was running** but an earlier run may have left windows hidden or Caps Lock changed, as a crash does, it starts Snappy once. Windows may be hidden when the journal lists one last seen hidden, or one a hide was sent to whose app still runs, since a hide its app applied late may have reached it after the quit (`windows_may_be_hidden`); a journal left by a quit whose apps have all ended doesn't count. It starts in the same process, without opening its window. Starting picks up what that run left. As soon as Snappy controls the desktop, or after 15 seconds, it quits, which brings the windows back and gives Caps Lock back (`Mode::Settle` in `apps/snappy/src/runtime.rs`).
6. **Each adapter removes what it added** outside Snappy's folders, in its `uninstall` module: Open at login everywhere, on macOS Snappy's entry in the Accessibility list, with `tccutil` while the app is still there, since macOS finds the entry by the app, and on Linux the app icon, the GNOME extension, Snappy's XKB option, KDE's keyboard settings and its applications entry, and what KDE's shortcut service keeps. Linux runs every desktop's part, since Snappy may have run on more than one.
7. **The folders go**: Snappy's state and logs folders, the web view's data that Tauri keeps for the app, and on macOS what the system keeps for it in `~/Library`. The settings file stays, and the folders that lead to it, unless `--delete-settings` was given. With `SNAPPY_HOME` set, only Snappy's own entries in that folder go. On Windows a folder a running program holds open, as the web view of Snappy's window holds its data while the window shows the uninstall, goes once that program lets go: a hidden PowerShell tries again after `snappy uninstall` has exited, for up to 30 seconds. [Files and diagnostics](files-and-diagnostics.md#where-the-files-are) lists where the settings are on each system.
8. **The program goes**, once everything else has; while anything is left it stays, so the uninstall can be run again, unless given `--force`:

| Installed with | How it's found | How it's removed |
|---|---|---|
| Homebrew (macOS) | The running app is in an Applications folder, and `brew`, on the `PATH` or in `/opt/homebrew` or `/usr/local`, has a `Caskroom/snappy` | `brew uninstall --cask snappy`, which finds Snappy already quit and removes the `snappy` command it linked |
| The `.pkg` (macOS) | `pkgutil` knows the receipt `io.github.farhadzaidi.Snappy.pkg` | `sudo rm -rf` the app, then `sudo pkgutil --forget` the receipt |
| The `.dmg` (macOS) | Any other app the program runs from | Deleted, with sudo only when the person doesn't own it or can't write to its folder |
| The setup program (Windows) | An entry under Settings → Apps, from Snappy's publisher, whose install location is the program's folder | The setup program's `uninstall.exe /S`, then what the uninstaller can leave behind with itself in it: the whole folder when it's `%LOCALAPPDATA%\Programs\Snappy`, and anywhere else, as `/D=` may have put it, only the setup program's own files, and the folder once it's empty |
| The `.msi` (Windows) | An entry from Snappy's publisher named by a product code, with the program in `%LOCALAPPDATA%\Programs\Snappy` | `msiexec /x <product code> /passive` |
| A copy (Windows) | The program in `%LOCALAPPDATA%\Programs\Snappy`, with no entry | The folder is deleted |
| The `.deb` or `.rpm` (Linux) | The program is `/usr/bin/snappy`, and `dpkg-query` or `rpm` says `snappy-app` is installed | `sudo apt-get remove`, or `dpkg`, `dnf`, `zypper`, or `rpm`, whichever is there |
| The tarball (Linux) | The program is in some `<prefix>/bin`, beside `snappy-app`, as in `~/.local` or `/usr/local` | Each of the tarball's files, and nothing else, with sudo when `<prefix>/bin` isn't the person's |

On macOS the `snappy` command's link, `/usr/local/bin/snappy`, goes with the app when it links to that app's program, or to an app that's gone; a link to another copy, or a file that isn't Snappy's link, stays (`removes_with` in `crates/core/src/terminal_command.rs`). When both need an administrator, one password removes both. On Windows both installers take the folder off the person's `Path` as they remove the program, and on Linux the line `install.sh` added for a copy in `~/.local` goes with that copy.

On Windows a running program can't delete itself, so the removal waits until `snappy uninstall` has exited: a hidden PowerShell waits for its process, and for up to 30 seconds for Snappy's window from the same folder, then runs the uninstaller. The PowerShell holds none of `snappy uninstall`'s output, so whoever reads it sees it end when `snappy uninstall` exits. Both installers then take Snappy off Settings → Apps.

It says what it did, one line at a time, and exits with status 1 if anything is left or the person said no. On Windows the daemon has no console of its own, so it attaches to the terminal it was run from, or opens one as step 3 says.

### From Snappy's window

Settings' last group is **Uninstall Snappy**. It asks first, "Uninstall Snappy?", with **Also delete my settings** unticked, then the app's shell runs the daemon's program, the one inside the macOS app or beside the app's own, as `snappy uninstall --yes`, adding `--delete-settings` when the box is ticked. So it's the same uninstall as in a terminal, step for step. While it runs the dialog shows a spinner, then "Snappy is uninstalled" with an OK button that closes the app, or what went wrong. On Windows the app closes as soon as it succeeds, so the installer's uninstaller can delete it. It has no terminal, so a removal that needs an administrator shows the system's password dialog (step 1), and on Windows the setup program's or Windows Installer's own uninstall takes over once it exits, as above.

The window shows each line the uninstall says as it goes. The uninstall quits the daemon, which closes the app's pipes; the app stays open anyway until the uninstall ends. Then:

- **Everything went**: the window says Snappy is uninstalled and the app closes itself, after two seconds, or at once on Windows, where the installer's uninstaller starts the moment `snappy uninstall` exits and can't delete a program that still runs.
- **Something is left**, such as a password dialog someone cancelled: the window says what, and stays open. **Close** goes back to the app while the daemon still runs, as when the uninstall stopped before quitting it, and closes the app otherwise.

With Homebrew, the cask's quit list names Snappy's window too, so `brew uninstall` may close it while it removes the app. The uninstall carries on without it: what it says no longer has anywhere to go, and that never stops it.

### When an installer removes Snappy

An installer's own uninstall runs none of Snappy's code. Each does its platform's usual job, which is less than `snappy uninstall` does:

- **The setup program (Windows).** Its entry in Settings → Apps runs `snappy.exe uninstall`, so uninstalling there is the complete uninstall; its quiet uninstall, for tools that uninstall without asking, runs `snappy.exe uninstall --yes`. Started from Settings → Apps, `snappy uninstall` has no terminal, so it opens a console window to ask in (step 3). Once it has exited, it runs the setup program's own `uninstall.exe /S`, which deletes the program, the Start menu shortcut, and the Settings → Apps entry, and nothing else. Run on its own, `uninstall.exe` does only that too, quitting a running Snappy first so hidden windows come back and its files can go; Open at login, the state, the logs, and the settings stay.
- **The `.msi` (Windows).** Settings → Apps runs Windows Installer itself, which closes Snappy the way its **Quit** does, so hidden windows come back, deletes the `Run` value for Open at login when it starts this copy, and deletes the program, the Start menu shortcut, and the entry. Snappy's state, logs, and settings stay, in `%LOCALAPPDATA%\Snappy` and `%APPDATA%\Snappy`. An upgrade instead stops Snappy for a restart and keeps Open at login.
- **Homebrew (macOS).** `brew uninstall --cask snappy` quits Snappy, so hidden windows come back, and deletes the app. Snappy's settings, state, logs, Accessibility entry, and Open at login registration stay, though with the app gone nothing starts at login; `--zap` also trashes Snappy's folders and what macOS and the app's web view keep for it in `~/Library`, the same files `snappy uninstall --delete-settings` deletes, and still leaves the Accessibility entry. Homebrew runs the same `quit` on upgrades and reinstalls, and opens Snappy again after an upgrade. When `snappy uninstall` finds a Homebrew install, it does all of its steps itself, then runs `brew uninstall --cask snappy`, which finds Snappy already quit.
- **The `.deb` and `.rpm` (Linux)** remove the program and nothing else, and can't do more properly. Their removal scripts run as root, for no particular user, often from a graphical package manager with no one's session to reach, while everything Snappy changed is in each person's home folder and desktop session: Open at login, the GNOME extension and its settings in dconf, KDE's settings, the XKB option. `snappy uninstall` refuses to run as root for that reason. Running it as each user would reach only the ones logged in, through their session's bus, and system packages aren't meant to change files in people's home folders anyway. So removing the package leaves Snappy's changes and files. `snappy uninstall`, which the uninstall script runs, removes them and the package together; once the package is gone, the script can only offer to delete the files Snappy left. The tarball has no uninstaller of its own either.

### Swapping in your own build

Installing your own build to use day to day is fine. To replace a running Snappy without every hidden window coming back, stop it for a restart first, then start the new one.

These commands assume a release build (`cargo build --release -p snappy -p snappy-app`), installed where the README puts it.

On macOS:

```sh
pkill -USR2 -x snappy; while pgrep -x snappy >/dev/null; do sleep 0.2; done
ditto dist/Snappy.app /Applications/Snappy.app
open -g /Applications/Snappy.app --args --background
```

On Linux:

```sh
pkill -USR2 -x snappy; while pgrep -x snappy >/dev/null; do sleep 0.2; done
install -Dm755 target/release/snappy target/release/snappy-app -t ~/.local/bin/
~/.local/bin/snappy --background
```

On Windows, in PowerShell:

```powershell
$dest = "$env:LOCALAPPDATA\Programs\Snappy"
$running = Get-Process snappy -ErrorAction SilentlyContinue
if ($running) {
    [System.Threading.EventWaitHandle]::OpenExisting('Local\Snappy.Restart').Set() | Out-Null
    $running | Wait-Process -Timeout 30
}
Copy-Item target\release\snappy.exe, target\release\snappy-app.exe $dest
& "$dest\snappy.exe" --background
```

## The macOS app

`tools/macos/bundle.sh` builds `dist/Snappy.app`. Inside it:

- the daemon is `Contents/MacOS/snappy`, described by `packaging/macos/Snappy.plist`;
- the app is a helper app, `Contents/Helpers/Snappy App.app`, described by `packaging/macos/SnappyApp.plist`;
- the login item is a launch agent, `Contents/Library/LaunchAgents/io.github.farhadzaidi.Snappy.Agent.plist`, which runs the daemon with `--background`.

Neither program shows a Dock icon or appears in Command-Tab. macOS ties the Accessibility permission to the app's code signature, which is why [CONTRIBUTING.md](../CONTRIBUTING.md#on-macos) asks you to create a local signing identity.
