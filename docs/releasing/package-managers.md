# Package managers

This page is for the maintainer keeping Snappy's Homebrew cask up to date. It covers the token it needs, how the workflow runs, the one-time setup, and what to do when something fails.

Homebrew is the only package manager Snappy publishes to. Windows and Linux users download the packages from the GitHub release.

When you publish a release on GitHub, the **Publish packages** workflow (`.github/workflows/publish-packages.yml`) updates the cask `snappy` in `farhadzaidi/homebrew-tap`. It pushes with the `PACKAGE_PUBLISHING_TOKEN` secret. Without the secret, it still renders and checks the cask, then skips publishing, with a notice that names the missing secret.

## The publishing token

A fine-grained personal access token that can write to the tap and nothing else.

1. On GitHub, go to Settings → Developer settings → Personal access tokens → Fine-grained tokens → Generate new token:
   - **Token name:** Snappy releases
   - **Expiration:** up to a year. Note the date; publishing stops when it expires.
   - **Repository access:** Only select repositories → `farhadzaidi/homebrew-tap`
   - **Permissions:** Repository permissions → Contents → Read and write

2. Save it as a secret of the Snappy repository:

   ```sh
   gh secret set PACKAGE_PUBLISHING_TOKEN --repo farhadzaidi/snappy
   ```

When it expires, make a new one the same way and set the secret again.

## How it runs

- **Publishing a release** runs it. Publishing a draft counts; creating a draft doesn't.
- **Prereleases** are skipped: the cask only gets stable versions like `1.2.3`.
- **By hand**, from the Actions tab (Publish packages → Run workflow) or the command line. It takes a tag and a dry-run switch, which is on unless you turn it off:

  ```sh
  gh workflow run publish-packages.yml --repo farhadzaidi/snappy -f tag=v0.1.0 -f dry_run=true
  ```

  A dry run renders the cask, checks it, and prints it in the log, but pushes nothing.

  Running again with `dry_run=false` publishes. That's how you retry a run that failed, or catch up after adding the secret. If the tap already has the version, there's nothing to change and nothing is pushed.

The release has to be published for the workflow to see it. To look at the cask while the release is still a draft, render it yourself.

GitHub runs the workflow file as it is in the tagged commit, so a tag made before this workflow existed doesn't run it on publish. Run it by hand for that tag instead.

### Rendering locally

The cask is made from its template in `packaging/homebrew/` by one script, which the workflow runs too:

```sh
gh release download v0.1.0 --repo farhadzaidi/snappy --pattern SHA256SUMS --dir target/release-files
tools/release/render-packages.sh 0.1.0 target/release-files/SHA256SUMS target/packages
```

That writes `target/packages/homebrew/Casks/snappy.rb`.

## Homebrew

Homebrew installs Mac apps as **casks**. Snappy's cask lives in a tap, a repository of your own that Homebrew reads, so it needs no one's approval. Each release, the workflow writes the new version and the disk image's checksum into `Casks/snappy.rb` there and pushes it. The cask installs from the disk image, not the installer package: Homebrew copies the app itself, and needs no administrator's password or installer receipt to do it.

The cask leaves cleaning up to Snappy: `brew uninstall` runs Snappy's own `snappy uninstall --keep-program --yes` from the app before removing it, which quits Snappy, undoes its changes, and deletes its files except the settings, and `--zap` then deletes the settings folder too. Homebrew runs a cask's uninstall steps on upgrades and reinstalls as well, so the cask's script runs Snappy's uninstall only when Homebrew's command is `uninstall`, read from the command line of the `brew` process that started it; for upgrades the cask's `quit` stops Snappy and Homebrew opens it again afterwards. [Uninstalling](../daemon-and-app.md#when-an-installer-removes-snappy) has more.

### Setup

1. Create the tap. It must be public, named `homebrew-tap`, and have at least one commit:

   ```sh
   gh repo create farhadzaidi/homebrew-tap --public --add-readme --description "Homebrew tap for Snappy"
   ```

2. Set up [the publishing token](#the-publishing-token), if it isn't already.

### Installing

```sh
brew install --cask farhadzaidi/tap/snappy
```

`brew upgrade` picks up new versions. `brew uninstall --cask snappy` removes Snappy, its changes, and its files, keeping the settings; `--zap` deletes those too. `snappy uninstall`, which the uninstall script runs, asks once, deletes the settings when given `--delete-settings`, and runs `brew uninstall --cask snappy`, leaving the rest of the cleanup to the cask's script.

Homebrew doesn't get around Gatekeeper. If the disk image isn't signed and notarized, macOS blocks Snappy the first time it opens, whichever way it was installed.

## When something fails

- **The token expired.** Make a new one [the same way](#the-publishing-token), set the secret again, and run the workflow by hand for the release with `dry_run=false`.
- **The cask needs a change.** Edit the template in `packaging/` and check it with a local render or a dry run. The next release carries it. To fix the current release, run the workflow by hand.
