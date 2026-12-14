# Releasing

This page is for the maintainer cutting a release. It covers how a version of Snappy goes from `main` to a published GitHub release: the workflow that sets the version and builds every package, what each package is, and the secrets that let the macOS build be signed.

GitHub releases are the only place Snappy is published. After the release, [Package managers](package-managers.md) covers the Homebrew cask, which installs from it.

The download page at [farhadzaidi.github.io/snappy](https://farhadzaidi.github.io/snappy/) is `site/`, which the **Pages** workflow publishes on each push to `main` that changes it. The page finds the latest release's files itself, so a release needs nothing there.

## The short version

Releases are run by hand, from `main`. Nobody bumps the version in a commit of their own: the release run does.

1. Actions → **Release** → **Run workflow**. Pick the bump (`patch`, `minor`, `major`), or type an exact **version** such as `1.0.0`, which overrides the bump (use that for the first release). Leave **Dry run** ticked, run it, and check the artifacts.
2. Run it again with **Dry run** unticked. Once every build passes, it commits "Release X.Y.Z" with the new version to `main`, tags it `vX.Y.Z`, and drafts a GitHub release with every package.
3. Read the draft's generated notes, rewrite them as what changed for users, and press **Publish release**. Publishing starts the Homebrew update.

The same from the command line:

```sh
gh workflow run release.yml -R farhadzaidi/snappy -f version=1.0.0 -f dry-run=true    # the first release
gh workflow run release.yml -R farhadzaidi/snappy -f bump=patch -f dry-run=true      # later ones
gh workflow run release.yml -R farhadzaidi/snappy -f bump=patch -f dry-run=false     # for real
```

## The version

The version is written in several files, all listed under `version-files` in `.github/workflows/release.yml`: `Cargo.toml`'s `[workspace.package]` version (the source of truth) and the workspace crates in `Cargo.lock`, both property lists in `packaging/macos`, the GNOME extension's `version-name`, and the app's `package.json`. The release run checks they agree, sets the new version in all of them for the build, and commits them only once everything passed. Tests check they all match too: `the_bundles_carry_snappys_version` in `apps/snappy/tests/bundle.rs`, and tests in `crates/gnome` and `apps/app/src-tauri`.

Versions are plain `X.Y.Z`, with no pre-release suffix, because Windows Installer and macOS bundle versions can only be numbers. A tag that already exists is refused.

## What the workflow does

The pipeline lives in [ship](https://github.com/farhadzaidi/ship), whose reusable workflows Snappy calls at the commit its `v1` tag pointed at, pinned by its full SHA so a moved tag can't change what runs with Snappy's secrets. Each caller passes only the secrets the workflow it calls declares. To take a newer ship, put the commit `git ls-remote https://github.com/farhadzaidi/ship refs/tags/v1` prints in each caller, after reading what changed. Snappy keeps only short callers in `.github/workflows/`, the command that compiles each platform, and its own configuration in `packaging/`:

| Caller | Calls | Runs |
|---|---|---|
| `release.yml` | ship's `release.yml` | By hand, as above |
| `publish-homebrew.yml` | ship's `publish-homebrew.yml` | When a release is published, or by hand; see [Package managers](package-managers.md) |
| `pages.yml` | ship's `pages.yml` | On a push to `main` that changes `site/`, or by hand |

`ci.yml`, the checks on every push and pull request, and `install-test.yml`, which [installs the packages](#the-install-test) after every release run, are Snappy's own.

The Release workflow's `build-matrix` names each build's machine, the tools ship installs (Rust targets, `wasm-bindgen-cli`, Node.js and pnpm, the Linux libraries), the build command, and what ship packages from it:

| Packages | Runner | Built by | Packaged from |
|---|---|---|---|
| macOS, universal (Apple silicon and Intel) | `macos-15` | `tools/macos/bundle.sh --universal` | the `dmg` and `pkg` fields, `packaging/macos/` |
| Windows x64 | `windows-latest` | `cargo build` | `packaging/windows/snappy.wxs` and `snappy.nsi` |
| Windows Arm64 | `windows-11-arm` | `cargo build` | the same |
| Linux x86_64 | `ubuntu-22.04`, whose older glibc lets the binaries run on more distributions | `cargo build` | `packaging/linux/nfpm.yaml` |
| Linux aarch64 | `ubuntu-22.04-arm`, for the same reason | `cargo build` | the same |

A run:

1. works out the next version and checks the version files agree;
2. builds every platform with the new version, each on its own machine, and packages it: on macOS ship signs the app, notarizes and staples it, then builds, signs, and notarizes the disk image and the installer package; on Windows the MSI and the setup program; on Linux the .deb, the .rpm, and the tarball;
3. adds the install scripts from `tools/install/` and the uninstall scripts from `tools/uninstall/`, so `releases/latest/download/install.sh`, `install.ps1`, `uninstall.sh`, and `uninstall.ps1` are always the latest release's;
4. checks that every expected file is there, and nothing else, and writes `SHA256SUMS`;
5. only then commits "Release X.Y.Z" and tags it, pushing both at once, records where each file was built as [build provenance](https://docs.github.com/actions/security-for-github-actions/using-artifact-attestations), and creates a **draft** release with notes generated from the merged pull requests;
6. installs the macOS and Windows packages on real machines and uninstalls them again ([below](#the-install-test)), for a dry run too. A failure there leaves the draft as it is, for a person not to publish.

A real release fails unless both Developer ID certificates and the App Store Connect API key are set, so it can't go out unsigned.

### Dry runs

A dry run does everything up to the commit, which it makes only inside the job: it pushes, tags, attests, and releases nothing, and leaves the packages and `SHA256SUMS` as the run's artifacts (`gh run download <run id> -R farhadzaidi/snappy`). Do one before every release, and after changing anything under `packaging/`, `tools/macos/bundle.sh`, or the workflows.

### The install test

`install-test.yml` checks the packages the way people install them, on GitHub's own throwaway machines, with the scripts in `tools/install/smoke/`, which refuse to run anywhere else. Each job installs one package silently, then checks in a new shell that `snappy` runs the installed program and `snappy --version` prints the run's version. Then it runs `snappy uninstall --yes --delete-settings` and checks that the program, the command, and Snappy's files are gone, and that the uninstall script run again says Snappy isn't installed. Nothing opens Snappy's window or starts the daemon.

| Job | Runner | Installs with | Then checks |
|---|---|---|---|
| macOS pkg | `macos-15` | `sudo installer -pkg … -target /` | `/usr/local/bin/snappy` links to the app's program, and a new login shell with nothing of the runner's environment finds it there; afterwards the app, the link, and the receipt are gone |
| macOS homebrew | `macos-15` | `brew install --cask` from the release's cask template, filled in for the run's disk image in a local tap | Homebrew's `bin/snappy` runs the app's program; afterwards the cask is uninstalled. A dry run's app isn't notarized, so the job takes Homebrew's quarantine off it first |
| Windows msi, setup | `windows-latest` (x64), `windows-11-arm` (Arm64) | `msiexec /i … /qn`, and the setup program with `/S` | The person's `Path` holds the install folder once, and a new PowerShell, with its `Path` built from the registry as a new terminal's is, finds `snappy.exe` there; afterwards the folder, the Settings → Apps entry, the shortcut, and Snappy's files are gone, and the `Path` is exactly as before |

The Release workflow runs it on its own packages after the release job. To test an earlier run's, give its ID, the number its URL on the Actions tab ends in:

```sh
gh run list -R farhadzaidi/snappy --workflow release.yml                        # find the run ID
gh workflow run install-test.yml -R farhadzaidi/snappy -f run-id=<run ID>
gh run watch -R farhadzaidi/snappy "$(gh run list -R farhadzaidi/snappy --workflow install-test.yml --limit 1 --json databaseId --jq '.[0].databaseId')"
```

It reads the version from the packages' names, or takes `-f version=X.Y.Z` to check against.

### When a job fails

A failed run changes nothing in the repository: fix the cause and run the release again. If only the last job failed after the push, rerun it from the run's page; it finds its own tag and carries on, and a draft release from an earlier attempt gets its files replaced.

Never move a tag after its release has been published.

## Hotfixes

Sometimes `main` already holds work that isn't ready to ship. Then make the fix on a release branch, cut from the last tag, and run the Release workflow on that branch (`release/*` branches may release):

```sh
git switch -c release/1.0 v1.0.0          # once per minor version; reuse it for 1.0.2
git cherry-pick <the fix's commit>        # land the fix on main first, then bring it over
git push origin release/1.0
gh workflow run release.yml -R farhadzaidi/snappy --ref release/1.0 -f bump=patch -f dry-run=false
```

Keep `main`'s version ahead of the release branch's, so its next release is a minor one.

## The packages

`{v}` is the version without the `v`. These names are fixed, because the Homebrew cask and the install scripts find files by them.

| File | What it is |
|---|---|
| `Snappy-{v}-macos-universal.dmg` | `Snappy.app`, built by `tools/macos/bundle.sh --universal`, with a link to Applications to drag it onto, in a window laid out by the release workflow's `dmg` field |
| `Snappy-{v}-macos-universal.pkg` | The same `Snappy.app`, in an installer package that puts it in `/Applications`, from `packaging/macos/installer/` |
| `Snappy-{v}-windows-x64.msi`, `Snappy-{v}-windows-arm64.msi` | Windows Installer packages, from `packaging/windows/snappy.wxs` (WiX 5) |
| `Snappy-{v}-windows-x64-setup.exe`, `Snappy-{v}-windows-arm64-setup.exe` | Setup programs, from `packaging/windows/snappy.nsi` (NSIS 3) |
| `snappy-app_{v}_amd64.deb`, `snappy-app_{v}_arm64.deb` | Debian and Ubuntu packages |
| `snappy-app-{v}-1.x86_64.rpm`, `snappy-app-{v}-1.aarch64.rpm` | Fedora, openSUSE, and other RPM-based distributions |
| `snappy-app-{v}-linux-x86_64.tar.gz`, `snappy-app-{v}-linux-aarch64.tar.gz` | The same files as the Linux packages, for anywhere else |
| `install.sh`, `install.ps1` | The install scripts from `tools/install/`, which the README runs from the latest release. They find the latest version from the name of its `.pkg` in `SHA256SUMS`, then download the file for the computer they run on |
| `uninstall.sh`, `uninstall.ps1` | The uninstall scripts from `tools/uninstall/`, which the README runs from the latest release |
| `SHA256SUMS` | The SHA-256 of every file above |

### Windows

**Where it installs.** Both kinds of package install for the current user only, with no administrator rights, into `%LOCALAPPDATA%\Programs\Snappy`, the folder Windows uses for per-user programs. They add a Start menu shortcut, **Snappy**, and an entry in Settings → Apps to uninstall. Both end with a page that offers to open Snappy, ticked to start with.

**The `snappy` command.** Both add the install folder to the end of the person's own `Path` (`HKCU\Environment`), so a terminal opened afterwards runs `snappy`, and take exactly that entry off again when they uninstall. The MSI does it with WiX's `Environment` element, on a component of its own. The setup program reads `Path` with plain registry calls, adds the folder only when it isn't there, writes it back as `REG_EXPAND_SZ`, and broadcasts `WM_SETTINGCHANGE` for `Environment`; its uninstaller removes that one entry and leaves every other as it was. NSIS's strings hold 1,024 characters, so with a `Path` too long for that the setup program changes nothing, rather than cut it short, and its details say to add the folder by hand.

**Replacing a running Snappy.** Installing over a running Snappy stops it for a restart, as the macOS installer package does, so windows hidden in other workspaces stay hidden, and starts it again afterwards without opening its window. Both packages set the named event `Local\Snappy.Restart` and wait up to 30 seconds for Snappy to exit: the setup program through NSIS's System plugin, the MSI with a PowerShell custom action, which leaves a mark in `%TEMP%`, naming the program it stopped, for the one that starts Snappy again after the install from the folder the package installed into. An install that fails or is cancelled starts Snappy again too: the setup program from `.onInstFailed`, the MSI from a rollback custom action that runs the same script, which then starts the program the rollback put back. The stop clears any mark an unfinished install left first, so a later install never starts Snappy unasked. A Snappy that doesn't listen for the event is quit instead: the setup program sends its hidden window a close request, and the MSI sends the messages for the session ending, ending the process only if it's still running after 30 seconds.

**Uninstalling.** The setup program's entry in Settings → Apps runs Snappy's own `snappy.exe uninstall`, and its quiet uninstall `snappy.exe uninstall --yes`, so uninstalling it from Settings → Apps does what [`snappy uninstall`](../daemon-and-app.md#uninstalling) does: it quits Snappy, bringing back every hidden workspace window, turns off Open at login, deletes Snappy's state and logs in `%LOCALAPPDATA%\Snappy`, keeping the settings in `%APPDATA%\Snappy`, and then runs the setup program's `uninstall.exe /S`. Started from Settings → Apps, it opens a console window to ask in, which stays until Enter is pressed. `uninstall.exe` itself only quits a running Snappy and deletes the program, the shortcut, and the entry. The MSI's uninstall is Windows Installer's own, running none of Snappy's code: it closes Snappy with the session-end messages, so hidden windows come back, deletes the `Run` value with `reg.exe` when it starts this copy, since no component of the package owns that value, and deletes the program, leaving Snappy's state, logs, and settings. It turns off Windows Installer's Restart Manager (`MSIRESTARTMANAGERCONTROL`), which would otherwise ask about closing Snappy too and could close it its own way. `snappy uninstall`, which `uninstall.ps1` runs, is the complete uninstall for either package: it does its own steps, then hands the program to the package's uninstaller; `--delete-settings` deletes the settings too. Use one kind of package or the other, not both: both install into `%LOCALAPPDATA%\Programs\Snappy`, and removing either would delete the other's program, so each refuses to install while the other is there, telling the person to uninstall it first. The setup program's `.onInit` asks Windows Installer for a product with the MSI's upgrade code (`MsiEnumRelatedProducts`); the MSI has a launch condition on the setup program's entry under `HKCU\…\Uninstall\Snappy`, checked before it stops a running Snappy.

**Not signed.** There's no budget for a Windows code signing certificate. So SmartScreen warns the first time Snappy runs: **More info**, then **Run anyway**. The build summary says so too.

### How the installers look

Every installer asks nothing but to go ahead, with no read-me page, in the download page's colors, with Snappy's icon.

**The license.** The Windows installers show it, for information: the GPL doesn't have to be accepted to use Snappy (its section 9 says so), so their license page has **Next**, not **I accept**, and no box to tick, as VLC's does. The macOS installers don't show it: the installer package's license step and a disk image's license agreement both make the person click **Agree** or **Disagree**, as if Snappy couldn't be used otherwise. Every package carries `LICENSE` and `NOTICE` beside the program instead, the app's `Contents/Resources` on macOS.

The license pages' text is `LICENSE` itself, made at build time so it can't drift: each Windows build's step in `release.yml` runs `packaging/windows/license-rtf.ps1`, which writes it as RTF to `target/installer/License.rtf`, and the release workflow passes that file to WiX as `LicenseRtf` and to NSIS as `LICENSE_RTF`. WiX's license box takes only RTF, and the setup program shows the same file. The script joins each paragraph's lines so the narrow boxes wrap them, keeps the lines of blocks indented throughout, such as the sample notices, and makes the centered lines and the numbered sections' titles bold.

- **The disk image** opens a fixed 640 by 360 point window with no toolbar or sidebar, the app and the Applications link as large icons, and an arrow drawn between them. It's on the light page's background, since Finder writes the names under the icons in black on a picture, in dark mode too. dmgbuild writes the layout into the image, without driving Finder.
- **The installer package** shows the icon under its list of steps, in a light and a dark version, a one-line welcome, and a one-line summary. Its pictures and text are in `packaging/macos/installer/resources/`.
- **The MSI** opens on a welcome page, then the license page, whose **Next** installs, then shows its progress and a finish page with an **Open Snappy** box, ticked to start with. WiX's own license page, which its smallest set of pages, `WixUI_Minimal`, opens on, has a box to tick before **Next**, so `snappy.wxs` uses that set's common pages with welcome, license, and finish pages of its own instead. Running the package again while Snappy is installed offers WiX's own pages to remove it. Its banner and the side picture of its first and last pages are `msi-banner.bmp` and `msi-dialog.bmp`.
- **The setup program** opens on a welcome page, then the license page, whose **Next** installs, and ends on a page that offers to open Snappy. Its license page is NSIS's, with **Next** in place of **I Agree** (`MUI_LICENSEPAGE_BUTTON`) and its own text above and below the license. Its side and header pictures are `setup-welcome.bmp` and `setup-header.bmp`.

`packaging/branding/generate.py` draws every one of these pictures from `assets/icon/snappy.svg`, at the exact sizes each installer takes, with a 2x version for Retina screens on macOS. After changing it or the icon, run it on a Mac and commit what it writes, so builds need none of its tools. It needs Python 3 and `rsvg-convert` (`brew install librsvg`). On Linux it writes the Windows bitmaps and stops there: the macOS TIFFs, each holding a 1x and a 2x picture, need macOS's `tiffutil`.

```sh
python3 packaging/branding/generate.py
```

### Linux

The package is called `snappy-app`, because the name `snappy` is taken by Google's compression library in Fedora, Debian, and Arch. The commands are still `snappy` and `snappy-app`, and Snappy calls itself Snappy everywhere.

All three formats are made by ship's `package-linux` with [nfpm](https://nfpm.goreleaser.com), from `packaging/linux/nfpm.yaml`, and hold the same files, laid out as they land under `/usr`:

```
usr/bin/snappy
usr/bin/snappy-app
usr/share/applications/io.github.farhadzaidi.Snappy.desktop
usr/share/metainfo/io.github.farhadzaidi.Snappy.metainfo.xml
usr/share/icons/hicolor/scalable/apps/io.github.farhadzaidi.Snappy.svg
usr/share/icons/hicolor/256x256/apps/io.github.farhadzaidi.Snappy.png
usr/share/licenses/snappy-app/LICENSE
usr/share/licenses/snappy-app/NOTICE
usr/share/licenses/snappy-app/THIRD-PARTY-NOTICES.md
```

- **The deb** depends on `libwebkit2gtk-4.1-0` and `libgtk-3-0`.
- **The rpm** requires `webkit2gtk4.1` and `gtk3`, as Fedora names them. nfpm adds no requirements of its own, so these two must bring every library the programs link.
- **The tarball** holds the tree in a folder named `snappy-app-{v}-linux-<arch>/`. To use it without a package manager, copy its `usr/` into `~/.local/`. `install.sh --tarball` does that, and when `~/.local/bin` isn't on the `PATH` it asks to add one line, marked `# Added by the Snappy installer`, to the startup file of the person's shell: `~/.bashrc` for bash, `${ZDOTDIR:-~}/.zshrc` for zsh, `~/.config/fish/conf.d/snappy.fish` for fish, and `~/.profile` for any other. The line adds the folder only when it isn't there yet, and isn't added twice. With `--no-modify-path`, or with no terminal to ask in, it prints the line instead. `snappy uninstall` takes out exactly that line with the copy (`crates/linux/src/shell_path.rs`), and `uninstall.sh` offers to when the copy is already gone.

The desktop entry starts `snappy`, which opens Snappy's window. No package starts Snappy at login; that's Snappy's own **Open at login** setting.

### macOS

The disk image holds `Snappy.app` and a link to `/Applications`. Both programs are universal binaries, joined with `lipo` by `tools/macos/bundle.sh`, which signs the app ad hoc; ship signs it again. How they're signed depends on which [secrets](#signing-the-macos-build) are set, and the macOS job's summary says which:

- **With the certificate and the API key**, the app is signed with the Developer ID Application identity, with the hardened runtime and a secure timestamp, then notarized and stapled. The disk image is then signed, notarized, and stapled too. It opens without a warning.
- **With the certificate only**, it's signed but not notarized. Gatekeeper still blocks it.
- **With neither**, it's signed ad hoc. macOS blocks it until the user allows it in System Settings → Privacy & Security, and asks for Accessibility again after every update, because an ad-hoc signature changes with each build.

The installer package holds the same app, stapled when it was notarized. It's the macOS counterpart of the Windows MSI:

- **Where it installs.** Always `/Applications/Snappy.app`, for every user, which takes an administrator's password. It refuses to install on a macOS older than the app's `LSMinimumSystemVersion`, and runs natively on Apple silicon, without asking for Rosetta.
- **Over an existing copy.** It replaces the copy in `/Applications`, whichever version that is, and leaves copies elsewhere alone: `packaging/macos/installer/component.plist` turns off bundle relocation, which would otherwise update a copy of Snappy wherever macOS last saw one, such as an unpacked download, and version checking, which would skip installing an older version without saying so.
- **A running Snappy** stops for a restart before the app is replaced, so windows hidden in other workspaces stay hidden, and starts again afterwards, without opening its window. The installer's `preinstall` and `postinstall` scripts do this, for each user whose Snappy was running.
- **The `snappy` command.** `postinstall` links `/usr/local/bin/snappy` to the installed app's `Contents/MacOS/snappy`, making `/usr/local/bin` first if it's missing, so a new terminal runs `snappy`. It replaces only a link into some Snappy app; anything else there stays, and the installer's log (`/var/log/install.log`) says so. `snappy uninstall` deletes the link with the app.
- **A fresh install** opens Snappy for the user at the screen once it's done, so its Accessibility prompt comes up right away. Installs with the `installer` command, as `install.sh` runs it, open nothing: `install.sh` opens Snappy itself unless given `--no-open`.
- **Its receipt**, `io.github.farhadzaidi.Snappy.pkg`, stays in `pkgutil --pkgs` until `snappy uninstall` forgets it with the app.
- **Signing.** With the [Developer ID Installer certificate](#the-developer-id-installer-certificate), it's signed, and with the API key also notarized and stapled. Without the certificate it's built unsigned, and macOS blocks it until the user allows it in System Settings → Privacy & Security, the way it does an ad-hoc disk image. The macOS job's summary says which.

## Signing the macOS build

The macOS build is signed and notarized when these repository secrets exist. ship's release workflow takes them by the same names: it imports the certificates into a keychain of the build's own, signs and notarizes the app before packaging it, then the disk image and the installer. Add each under the repository's **Settings → Secrets and variables → Actions → New repository secret**. All of them need a paid Apple Developer Program membership.

| Secret | What it holds |
|---|---|
| `MACOS_CERTIFICATE_P12` | The Developer ID Application certificate and its private key, as a `.p12` file, base64-encoded |
| `MACOS_CERTIFICATE_PASSWORD` | The password the `.p12` was exported with |
| `MACOS_INSTALLER_CERTIFICATE_P12` | The Developer ID Installer certificate and its private key, as a `.p12` file exported with the same password, base64-encoded |
| `APPLE_TEAM_ID` | The Apple Developer team's ID, ten characters, which picks that team's identity from the `.p12` |
| `APP_STORE_CONNECT_KEY_ID` | The App Store Connect API key's ID |
| `APP_STORE_CONNECT_ISSUER_ID` | The issuer ID shown above the API keys |
| `APP_STORE_CONNECT_KEY_P8` | The API key's `.p8` file, base64-encoded |

### The Developer ID Application certificate

Only the team's Account Holder can create one. On a Mac:

1. Open **Keychain Access** and choose **Keychain Access → Certificate Assistant → Request a Certificate From a Certificate Authority**. Enter your email address and name, choose **Saved to disk**, and save the `.certSigningRequest` file.
2. At [developer.apple.com/account](https://developer.apple.com/account), open **Certificates, IDs & Profiles → Certificates** and press **+**.
3. Choose **Developer ID Application**, then the **G2 Sub-CA** profile. Upload the request file and download the certificate.
4. Double-click the downloaded `.cer`. It joins your login keychain, paired with the private key the request made.
5. In Keychain Access, under **login → My Certificates**, find **Developer ID Application: *your name* (*team ID*)**. Right-click it, choose **Export**, pick **Personal Information Exchange (.p12)**, and set a strong password.
6. Encode the file and copy it:

   ```sh
   base64 -i DeveloperIDApplication.p12 | pbcopy
   ```

   Paste it as `MACOS_CERTIFICATE_P12`, and the password as `MACOS_CERTIFICATE_PASSWORD`.
7. The team ID is in parentheses in the certificate's name, and under **Membership details** on the account page. Save it as `APPLE_TEAM_ID`.

Keep the `.p12` and its password somewhere safe, such as a password manager, and delete other copies. The certificate lasts five years; renewing it means repeating these steps.

### The Developer ID Installer certificate

The installer package is signed with a second certificate, made the same way: follow the steps above, choosing **Developer ID Installer** in step 3. In step 5 it's listed as **Developer ID Installer: *your name* (*team ID*)**. Export it with the same password as the Application certificate, since `MACOS_CERTIFICATE_PASSWORD` unlocks both, then encode it and paste it as `MACOS_INSTALLER_CERTIFICATE_P12`:

```sh
base64 -i DeveloperIDInstaller.p12 | pbcopy
```

### The App Store Connect API key

Notarizing signs in to Apple with an API key, rather than an Apple ID and password.

1. At [appstoreconnect.apple.com](https://appstoreconnect.apple.com), open **Users and Access → Integrations → App Store Connect API**. The first time, the Account Holder must press **Request Access** and accept the terms.
2. Under **Team Keys**, press **+** (or **Generate API Key**). Name it, for example "Snappy notarization", give it **Developer** access, and press **Generate**.
3. Download the key, `AuthKey_<key ID>.p8`. Apple offers the download only once.
4. Save the **Key ID** from the key's row as `APP_STORE_CONNECT_KEY_ID`, and the **Issuer ID** above the table as `APP_STORE_CONNECT_ISSUER_ID`.
5. Encode the key and copy it, then paste it as `APP_STORE_CONNECT_KEY_P8`:

   ```sh
   base64 -i AuthKey_ABC123DEF4.p8 | pbcopy
   ```

To check the key before a release, ask Apple for the team's notarization history with it:

```sh
xcrun notarytool history --key AuthKey_ABC123DEF4.p8 --key-id ABC123DEF4 --issuer <issuer ID>
```

If a key leaks, revoke it on the same page and make a new one.

Users who first ran an ad-hoc build have to grant Accessibility once more after updating to a signed one, since macOS ties the permission to the signature.

## Checking a download

Anyone can check a file they downloaded against the release:

```sh
sha256sum --check --ignore-missing SHA256SUMS     # on macOS: shasum -a 256 --check --ignore-missing SHA256SUMS
gh attestation verify snappy-app_1.0.0_amd64.deb --repo farhadzaidi/snappy --signer-repo farhadzaidi/ship
```

The second command shows the file was built for this repository by ship's release workflow, from the tagged commit. ship's workflow signs it, so `--signer-repo` names ship.
