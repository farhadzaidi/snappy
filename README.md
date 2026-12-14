<div align="center">
<h3><img src="assets/icon/snappy.svg" width="152" height="152" alt=""><br>Snappy</h3>
<p>Arrange your windows into zones, on macOS, Windows, and Linux.</p>
<p>
  <a href="#install">Install</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="https://github.com/farhadzaidi/snappy/issues">Report a bug</a>
</p>
<p>
  <a href="https://github.com/farhadzaidi/snappy/releases/latest"><img src="https://img.shields.io/github/v/release/farhadzaidi/snappy" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="License: GPL-3.0-or-later"></a>
</p>
<p><img src="assets/screenshots/snapping.webp" alt="Three overlapping windows, a code editor, a terminal, and a second editor, each dragged with Shift held into a zone of the Main + stack layout"></p>
</div>

Snappy arranges your windows into zones. Pick a layout for each display, then drag a window with Shift held, or press a shortcut, and it snaps into place.

- **Layouts.** Eight ready-made ones, or draw your own, for each display.
- **Keyboard control.** Move windows between zones, move focus, and switch workspaces with [shortcuts](#shortcuts).
- **Workspaces.** Switch between groups of windows, each brought back where it was.
- **Swaps and selection.** Drop a window on a taken zone to trade places, or select several to move together.
- **Send to back.** Tuck a window behind the ones it covers, or hold to peek. Undo and redo any move.
- **Everywhere.** The same app and shortcuts on macOS, Windows, and Linux, GNOME and KDE Plasma on Wayland included.

---

<h4 align="center">Pick a layout for each display</h4>
<p align="center">
  <img src="assets/screenshots/layouts.webp" width="640" alt="The Layouts page, with Center stage in use">
</p>

---

<h4 align="center">Draw your own in the layout editor</h4>
<p align="center">
  <img src="assets/screenshots/editor.webp" width="640" alt="The layout editor, with three zones">
</p>

---

<h4 align="center">Give each workspace its own layouts</h4>
<p align="center">
  <img src="assets/screenshots/workspaces.webp" width="640" alt="The Workspaces page, with three workspaces">
</p>

---

<h4 align="center">Make it work your way in Settings</h4>
<p align="center">
  <img src="assets/screenshots/settings.webp" width="640" alt="Snappy's Settings, with the drag key and the Snappy key">
</p>

## Install

**[Download Snappy](https://farhadzaidi.github.io/snappy/)**. The page picks the right file for your computer, and has the commands to install from a terminal or with Homebrew. Every file is also on the [releases page](https://github.com/farhadzaidi/snappy/releases/latest).

Snappy runs on macOS 14 or later, Windows 11, and Linux, with Apple silicon, Intel, x64, or Arm64 processors.

Once it's installed:

- Snappy's icon appears in the menu bar or the tray, and its window opens.
- Hold Shift while you drag a window, and drop it on a zone.
- To start Snappy when you log in, turn on **Open at login** in Settings.

To update, run the install command again, or `brew upgrade` with Homebrew, or install the new download over the old one.

### Notes for your system

<details>
<summary><b>macOS</b></summary>

- **Installing.** Open the `.dmg` and drag Snappy to Applications, or run the `.pkg`, which puts it there itself.
- **Permission.** Allow Snappy in Accessibility: click **Open System Settings** in Snappy's window. It starts working as soon as you do.
- **In a terminal**, `snappy` works after the `.pkg`, Homebrew, or the install script. After the `.dmg`, choose **Add** under **Terminal** in Snappy's Settings.
- [More about macOS](docs/platforms/macos.md#limitations)

</details>

<details>
<summary><b>Windows</b></summary>

- **Installing.** Run the `setup.exe` or the `.msi`. On an Arm PC, get the `arm64` one.
- **SmartScreen.** Snappy isn't signed yet, so Windows may warn you. Choose **More info**, then **Run anyway**.
- **Windows' own snapping.** Turn off **Snap windows** in Settings → System → Multitasking, so Windows doesn't snap your drags too.
- Snappy can't move windows of apps running as administrator.
- [More about Windows](docs/platforms/windows.md#limitations)

</details>

<details>
<summary><b>Linux</b></summary>

- **Requirements.** Ubuntu 22.04 or newer, or glibc 2.35 or later on other distributions. X11, or Wayland with GNOME 46–49 or KDE Plasma 6.8.
- **Installing a package.** On an Arm PC, get the file with `arm64` or `aarch64` in its name.

  Debian or Ubuntu:

  ```sh
  sudo apt install ./snappy-app_<version>_amd64.deb
  ```

  Fedora and other RPM-based distributions:

  ```sh
  sudo dnf install ./snappy-app-<version>-1.x86_64.rpm
  ```

- **Anywhere else.** Install WebKitGTK 4.1 and GTK 3, unpack `snappy-app-<version>-linux-x86_64.tar.gz`, and copy its `usr/` folder into `~/.local/`.
- **Then** start Snappy from your apps, or run `snappy`.

**GNOME on Wayland**

- Log out and back in once when Snappy asks, and again after some updates. GNOME loads Snappy's extension only at login.
- If Ubuntu's Enhanced Tiling or the Tiling Assistant extension is on, turn it off. Snappy tells you where.
- [More about GNOME](docs/platforms/gnome.md#limitations-and-settings-that-get-in-the-way)

**KDE Plasma on Wayland**

- Snappy works straight away.
- If Shift-dragging also snaps windows into KWin's tiles, empty the tile layout in KWin's tile editor (Meta+T).
- [More about KDE Plasma](docs/platforms/kde.md#kwin-settings-that-get-in-the-way)

**X11**

- Snappy works with most window managers. It's tested with Xfce's.
- The tray icon needs a desktop that shows tray icons.
- [More about X11](docs/platforms/x11.md#limitations)

</details>

## Shortcuts

Every shortcut is the **Snappy key** plus one other key. For example, Snappy + <kbd>→</kbd> moves the focused window one zone to the right.

<div align="center">

| System | Snappy key |
|---|---|
| macOS | <kbd>Control</kbd> <kbd>Option</kbd> <kbd>Command</kbd> |
| Windows | <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>Win</kbd> |
| Linux | <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>Super</kbd> |

</div>

You can also use <kbd>Caps Lock</kbd> as the Snappy key: turn on **Also use Caps Lock as the Snappy key** in Settings. A tap still toggles Caps Lock.

<div align="center">

| Snappy + | Action |
|---|---|
| <kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Move the focused window to the neighboring zone |
| <kbd>I</kbd> <kbd>J</kbd> <kbd>K</kbd> <kbd>L</kbd> | Focus the next window up, left, down, or right |
| <kbd>B</kbd> | Press to send the window to the back; hold to peek |
| <kbd>Space</kbd> | Move the focused window, or the selection, into the nearest empty zone |
| <kbd>Return</kbd> | Select or unselect the focused window |
| <kbd>&#92;</kbd> | Clear the selection |
| <kbd>1</kbd> … <kbd>9</kbd> | Switch to that workspace |
| <kbd>;</kbd> <kbd>'</kbd> | Previous or next workspace |
| <kbd>.</kbd> <kbd>/</kbd> | Send the focused window, or the selection, to the previous or next workspace |

</div>

## Uninstalling

Click **Uninstall Snappy** at the bottom of Settings, or run:

```sh
# macOS and Linux
/bin/bash -c "$(curl -fsSL https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.sh)"
```

```powershell
# Windows, in PowerShell
irm https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.ps1 | iex
```

It removes Snappy and everything it changed, and keeps your settings. To delete those too, tick **Also delete my settings** in Settings, or run `snappy uninstall --delete-settings`.

## Contributing

- **Found a bug, or have an idea?** [Open an issue](https://github.com/farhadzaidi/snappy/issues).
- **Want to build Snappy yourself, or send a change?** Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## Privacy

Snappy collects nothing and never uses the network. [PRIVACY.md](PRIVACY.md) lists exactly what it keeps on your computer.

## License

Snappy is free software under the [GNU General Public License, version 3 or later](LICENSE) (GPL-3.0-or-later), from version 1.1.0 on. Version 1.0.0 was released under the Functional Source License (FSL-1.1-ALv2), whose terms still apply to that release.

- **You can** use, study, change, and share Snappy, for any purpose.
- **What you share stays free.** Copies and changed versions you give to others go under the same license, with their source.
- **Forks are welcome, under another name.** A changed version keeps the credit "Snappy, by Syed F Zaidi", but doesn't call itself Snappy or use its logo. [NOTICE](NOTICE) has these terms in full.

Snappy includes open-source libraries under their own licenses, listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
