# Package managers

This page is for the maintainer keeping Snappy's Homebrew cask up to date. It covers the token it needs, how the workflow runs, the one-time setup, and what to do when something fails.

Homebrew is the only package manager Snappy publishes to. Windows and Linux users download the packages from the GitHub release.

When you publish a release on GitHub, the **Publish to Homebrew** workflow (`.github/workflows/publish-homebrew.yml`) updates the cask `snappy` in `farhadzaidi/homebrew-tap`. It calls [ship](https://github.com/farhadzaidi/ship)'s `publish-homebrew.yml`, which renders the cask from `packaging/homebrew/snappy.rb.template` and the release's `SHA256SUMS`, checks it with `brew style` and `brew audit`, and pushes it with the `TAP_TOKEN` secret. Without the secret, it still renders and checks the cask, then skips publishing, with a notice that names the missing secret.

## The publishing token

A fine-grained personal access token that can write to the tap and nothing else.

1. On GitHub, go to Settings → Developer settings → Personal access tokens → Fine-grained tokens → Generate new token:
   - **Token name:** homebrew-tap publishing (one token serves every project that publishes to the tap)
   - **Expiration:** up to a year. Note the date; publishing stops when it expires.
   - **Repository access:** Only select repositories → `farhadzaidi/homebrew-tap`
   - **Permissions:** Repository permissions → Contents → Read and write

2. Save it as a secret of the Snappy repository:

   ```sh
   gh secret set TAP_TOKEN --repo farhadzaidi/snappy
   ```

When it expires, make a new one the same way and set the secret again.

## How it runs

- **Publishing a release** runs it. Publishing a draft counts; creating a draft doesn't.
- **Prereleases** are skipped: the cask only gets stable versions like `1.2.3`.
- **By hand**, from the Actions tab (Publish to Homebrew → Run workflow) or the command line. It takes a tag and a dry-run switch, which is on unless you turn it off:

  ```sh
  gh workflow run publish-homebrew.yml --repo farhadzaidi/snappy -f tag=v0.1.0 -f dry_run=true
  ```

  A dry run renders the cask, checks it, and prints it in the log, but pushes nothing.

  Running again with `dry_run=false` publishes. That's how you retry a run that failed, or catch up after adding the secret. If the tap already has the version, there's nothing to change and nothing is pushed.

The release has to be published for the workflow to see it. To look at the cask while the release is still a draft, render it yourself.

GitHub runs the workflow file as it is in the tagged commit, so a tag made before this workflow existed doesn't run it on publish. Run it by hand for that tag instead.

### Rendering locally

The cask is made from its template in `packaging/homebrew/` by ship's `render-template` script, which runs locally too, from a checkout of ship. `@VERSION@` becomes the version and `@SHA256_MACOS_DMG@` the disk image's checksum:

```sh
gh release download v0.1.0 --repo farhadzaidi/snappy --pattern SHA256SUMS --dir target/release-files
TEMPLATE=packaging/homebrew/snappy.rb.template OUTPUT=target/packages/snappy.rb VERSION=0.1.0 \
  SUMS=target/release-files/SHA256SUMS CHECKSUMS='SHA256_MACOS_DMG=Snappy-{version}-macos-universal.dmg' \
  ../ship/actions/render-template/render.sh
```

That writes `target/packages/snappy.rb`.

## Homebrew

Homebrew installs Mac apps as **casks**. Snappy's cask lives in a tap, a repository of your own that Homebrew reads, so it needs no one's approval. Each release, the workflow writes the new version and the disk image's checksum into `Casks/snappy.rb` there and pushes it. The cask installs from the disk image, not the installer package: Homebrew copies the app itself, and needs no administrator's password or installer receipt to do it.

The cask also says what to clean up: uninstalling quits Snappy, as upgrading and reinstalling do too, and Homebrew opens it again after an upgrade. `--zap` trashes its settings, state, logs, and what macOS and the app's web view keep for it. It leaves Snappy's Accessibility entry either way. [When an installer removes Snappy](../daemon-and-app.md#when-an-installer-removes-snappy) has more.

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

`brew upgrade` picks up new versions. `brew uninstall --cask snappy` quits Snappy and removes the app, leaving its files; `--zap` trashes those too. `snappy uninstall`, which the uninstall script runs, is the complete uninstall: it does Snappy's own cleanup first, such as turning off Open at login and taking Snappy off the Accessibility list, then runs `brew uninstall --cask snappy` itself.

Homebrew doesn't get around Gatekeeper. If the disk image isn't signed and notarized, macOS blocks Snappy the first time it opens, whichever way it was installed.

## When something fails

- **The token expired.** Make a new one [the same way](#the-publishing-token), set the secret again, and run the workflow by hand for the release with `dry_run=false`.
- **The cask needs a change.** Edit the template in `packaging/` and check it with a local render or a dry run. The next release carries it. To fix the current release, run the workflow by hand.
