# Testing on a real desktop

This page is for anyone who changed an adapter, or anything else that depends on how a real desktop behaves. It explains the two kinds of tests that need a real desktop, how to run them for each desktop, and how each sandbox keeps them away from yours.

## Never on your own desktop

These tests move windows, press keys, register shortcuts, and change keyboard settings. So they never run in the session you're working in. Each one runs in a desktop of its own: a container, a sealed-off KWin, or a test machine. The scripts are in `tools/live/`, and each copies its results to `target/live/<desktop>/`.

Each sandbox has two virtual monitors; a test machine has whatever screens it has.

## The two kinds of desktop tests

### Adapter integration tests

These test one adapter against a real window system with real input: finding windows, reading and writing frames, displays, drags, shortcuts, overlays, hiding windows for workspaces, and Caps Lock. They live with each adapter, such as `crates/x11/tests/x11/`.

- **Only in a sandbox.** Each test skips itself, printing "skipped", unless its sandbox has set the environment variable that says it's inside one: `SNAPPY_X11_TEST_DISPLAY`, `SNAPPY_GNOME_TEST`, `SNAPPY_KWIN_TEST`, or `SNAPPY_WINDOWS_TEST`.
- **One at a time.** The tests share one screen, pointer, and keyboard, so the scripts run them one by one.
- **The default shortcuts must be free.** Each suite checks every default shortcut, so a default that the desktop itself already uses fails the suite.
- **On KDE, the real daemon too.** The KDE suite also runs the whole daemon: dragging a window into a zone around panels, moving it with a shortcut, and switching workspaces.

What these tests need to read from an adapter, such as its view of displays and key codes, lives in the adapter's `reference` module, compiled only with its `reference` feature. That keeps test code out of the shipped daemon.

### The live suite

The live suite, in `crates/live`, is the closest thing to a person using Snappy. It runs the real daemon against real windows with real input, and checks where the windows end up.

It's two programs:

- **`snappy-fixture`** opens plain windows on request: ordinary ones, ones with a minimum size, ones that size in steps like a terminal, and, on macOS, native tabs. On macOS it can also move a window to the desktop showing, as a window set to follow the user moves, and answer slowly, as an app starved of CPU does. Each window reports its own frame, which is the ground truth. A scenario that needs windows of a second app starts a second fixture.
- **`snappy-live`** writes scratch settings, starts the daemon with `SNAPPY_HOME` pointing at a scratch folder and the debug log on, and runs the scenarios. It moves the pointer and presses keys the way hardware does, and writes `results.json` and a screenshot of each failure.

`snappy-live` stops any running Snappy and takes over the pointer and keyboard. So it refuses to start unless a sandbox script has set `SNAPPY_LIVE_SANDBOX=1`.

The scenarios are in `crates/live/src/scenarios/`, one file per feature. How each desktop is driven is in `crates/live/src/desktop/`. A few things to know when reading them:

- **Shortcuts come from the run's settings**, with the Snappy key expanded. So the same scenario presses Control+Option+Command+1 on macOS and Ctrl+Alt+Super+1 on Linux.
- **Scenarios read the debug log** for what Snappy measured and decided, such as how long a move took to settle or what a zone's caption said.
- **Hung and starved apps are played by the fixture.** A hung app is the fixture's process stopped with a signal (`crates/live/src/hung_apps.rs`), so every Accessibility call to it times out. A starved app is the fixture making each turn of its main thread's event loop wait 80 ms first, as a starved app's waits for the CPU, so every call it answers, each a turn, takes that long. The runner reads that fixture's frames only once it answers at once again.
- **Drags let go fast.** They release the drag key right after the mouse button, as fast as input allows. An adapter that reads the modifiers too late loses the drop.
- **Some scenarios don't apply everywhere**, and skip with the reason, which counts as a pass. Tabs, desktops, display-size changes, apps that don't answer, and Snappy's window becoming active run only on macOS, and a minimized window through switches only on Windows, which keeps minimized windows off screen. Snapping to a terminal's cell grid is skipped for Wayland windows, which can't ask to be sized in steps.

Posted input doesn't take exactly the path a real keyboard does. On macOS it joins after the point where Caps Lock is remapped, and after the point where the window server swallows Control-Option-Command-Delete. So the Caps Lock scenario presses F18 there instead, and a passing scenario doesn't prove a chord reaches apps ([macOS](platforms/macos.md#limitations)).

## Running the tests

Every live script takes a scenario name prefix, to run only the scenarios whose names start with it. The GNOME, KDE, and Windows adapter test scripts take a test name filter.

### X11

**What you need:** Docker.

```sh
tools/live/x11/run.sh tools/live/x11/x11-session.sh    # the adapter's tests
tools/live/x11/live.sh                                  # the live suite
```

To run any other command in the X11 session, add it after `x11-session.sh`:

```sh
tools/live/x11/run.sh tools/live/x11/x11-session.sh xprop -root
```

**How it works.** A Debian container runs Xorg on the dummy driver, with two 1920×1080 outputs, a US keyboard layout, the Xfwm4 window manager, and a D-Bus session.

- Input comes from XTest, which the X server treats like a real device.
- Xfwm4 runs with its compositor on. `SNAPPY_X11_COMPOSITOR=off` runs it without.
- Nothing shows a tray, so the menu scenario only checks that the daemon registered its tray item.
- Build output goes to a Docker volume, so your own `target/` isn't touched. Only the results are copied out.

### GNOME on Wayland

**What you need:** Docker.

```sh
tools/live/gnome/test.sh                              # the adapter's tests
tools/live/gnome/test.sh --gnome 46,47,48,49          # the same, on several GNOME versions
tools/live/gnome/live.sh                              # the live suite
tools/live/gnome/live.sh --static-workspaces          # with a fixed number of GNOME workspaces
```

GNOME 46 is the default.

**How it works.** Each GNOME version gets a container: 46 on Ubuntu 24.04, and 47, 48, and 49 on Fedora. Each runs a headless GNOME Shell with two virtual monitors, its own system and session buses, and animations off.

- **It refuses to run outside a container.** The session script starts GNOME Shell and rewrites GNOME settings, so it checks first.
- **Installing the extension is part of the test.** The daemon's first launch has to install it. Then GNOME Shell restarts, as it would at the next login, and the extension has to answer.
- **Twice over.** The live scenarios run once with the fixture's windows on Wayland and once through Xwayland. The uninstalling scenarios remove the extension, so they run last, each after installing it and logging in again.
- **A test-only extension**, `tools/live/gnome/test-extension`, loaded only in these containers, provides the input and frames. It adds virtual devices that GNOME Shell treats like hardware, and places and reads the fixture's windows, which Wayland apps can't do for themselves.

### KDE Plasma on Wayland

**What you need:** KWin 6 and Bubblewrap to run your own KWin, sealed off; otherwise Docker.

```sh
tools/live/kwin/test.sh                  # the adapter's tests, including the daemon end to end
tools/live/kwin/live.sh                  # the live suite
tools/live/kwin/live.sh --container      # in Docker, even with KWin installed
```

To run any other command in the sealed-off KWin:

```sh
tools/live/kwin/kwin-session.sh <command>
```

**How it works.** A headless KWin with two virtual outputs, Xwayland, its own D-Bus session, and no GPU. It runs one of two ways:

- **With Bubblewrap**, when the machine has KWin 6 and Bubblewrap. This is your machine's own KWin, so the KWin under test is the one Snappy will meet. It gets a private `/tmp`, `/run`, and `/var`, its own network namespace, an empty environment, and sees only `/usr`, `/etc`, and a read-only copy of the repository. It refuses to start if anything from your desktop's session shows through.
- **In a Fedora container**, without KWin and Bubblewrap, or with `--container`. The container is the seal.

Without a GPU, KWin doesn't draw anything, so there are no screenshots. Frames, focus, and which surfaces Snappy has come from throwaway KWin scripts that answer over D-Bus. Whether the overlay showed comes from the daemon's debug log. Input goes through KWin's fake-input protocol.

As on GNOME, the live suite runs once on Wayland and once through Xwayland.

### macOS and Windows: a test machine

The macOS and Windows tests run on a test machine: a virtual machine or a spare computer whose state you don't mind losing, never the one you work at. The scripts reach it over SSH, with these settings:

| Variable | Is |
|---|---|
| `TEST_MACHINE_HOST` | its address |
| `TEST_MACHINE_PORT` | its SSH port, 22 if unset |
| `TEST_MACHINE_USER` | the user to log in as, who must be the one logged on to its desktop |
| `TEST_MACHINE_KEY` | the private key that user accepts, so nothing asks for a password |
| `TEST_MACHINE_OS` | `macos` or `windows`; each script checks it |
| `TEST_MACHINE_KNOWN_HOSTS` | where the machine's host key is kept, `target/live/known_hosts` if unset |
| `TEST_MACHINE_ARCH` | Windows only: `arm64`, the default, or `x64`, the build to copy over |

Tests that need the desktop don't run in the SSH session, which has none. On macOS they run as a one-time launchd agent in the logged-on user's session (`tools/live/macos/desktop.sh`); on Windows, as a one-time scheduled task with that user's interactive token (`tools/live/windows/desktop.sh`). Results come back to `target/live/<desktop>/`.

Throw the machine away, or reset it, after a run: the tests change its settings and permissions.

### macOS

**What the machine needs:** macOS 15, an administrator logged on to the desktop with `sudo` that asks for no password, Remote Login (SSH) on with your key, System Integrity Protection turned off, and no sleep or screen saver. On this computer, you need what [building on macOS](../CONTRIBUTING.md#on-macos) needs.

```sh
tools/live/macos/live.sh
```

**How it works.** The script copies the signed build, the runner, and the fixture onto the machine, grants Accessibility to that exact build (and to the runner, which sends keys and clicks), and runs the scenarios on its desktop. Turning System Integrity Protection off is what lets the script grant Accessibility, by writing the system's privacy database. Uninstalling takes Snappy off the Accessibility list, so the uninstalling scenarios run last, each on its own after granting Accessibility again.

One scenario leaves a window on a second desktop. The runner adds the desktop, goes between desktops, and removes the desktop again by pressing Mission Control's own buttons through Accessibility (`crates/live/src/desktop/mission_control.rs`), since the machine should keep Mission Control's Control-arrow shortcuts off for Snappy's defaults.

There's no adapter test script for macOS. Its unit tests run on a Mac with:

```sh
cargo test -p snappy-macos --lib
```

### Windows

**What the machine needs:** Windows 11 on ARM64 (or x64, with `TEST_MACHINE_ARCH=x64`); an administrator logged on to the desktop automatically, with elevation that doesn't prompt (the tests open an elevated window); the OpenSSH server, with Windows PowerShell as its shell and your key for that user; and no sleep, lock screen, or automatic updates. On this computer, you need the cross-compiling tools from [CONTRIBUTING.md](../CONTRIBUTING.md#if-you-changed-an-adapter).

```sh
tools/live/windows/test.sh          # the adapter's unit and integration tests
tools/live/windows/live.sh          # the live suite
```

To see its screen, or run a command on it:

```sh
tools/live/windows/screenshot.sh
tools/live/windows/ssh.sh "Get-ComputerInfo | Select OsName, OsArchitecture"
```

**How it works.**

- Programs started over SSH land in a session with no desktop. So tests run on the machine's own desktop, through a scheduled task (`tools/live/windows/desktop.sh`).
- Input is sent with `SendInput` by scan code, which Windows treats like a hardware keyboard.
- While a window running as administrator is in front, Windows drops sent input, so the tests wait for such windows to close.

### Installing a release on a test machine

The install test's smoke scripts (`tools/install/smoke/`, [Testing](testing.md#the-daemons-own-checks)) also run on a test machine, to try a Release run's packages before it's published:

```sh
gh run download <Release run ID> --dir target/packages
tools/install/smoke/machine.sh pkg target/packages        # or homebrew, on macOS
tools/install/smoke/machine.sh msi target/packages        # or setup, on Windows
```

They install Snappy for real, so use a machine you'll throw away or reset. `homebrew` needs Homebrew on the machine.

## Shared builds

The GNOME suites, and the KDE ones when they run in a container, build Snappy once in a shared Ubuntu 24.04 image (`tools/live/build/`). That's the oldest system they run on, so the same binaries run in every newer image. The X11 suites build inside their own container.
