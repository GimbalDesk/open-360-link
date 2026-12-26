# Open 360 Link desktop updates

**App settings → About** offers manual release checks. Packaged apps can also check daily. Supported installations offer a confirmed update and restart, plus a separate **Automatically install updates on quit** option. Both automatic settings start off. The updater runs only when the app is in use or finishing an approved installation.

## Requests and retries

Starting with 1.5.1, the desktop app reads a small [release index](https://gimbaldesk.github.io/open-360-link/updates/latest.json) on GitHub Pages. The Pages build reads the GitHub Releases API once for the signed tag. Desktop clients make no requests to that API. The index describes available downloads and cannot authorize installation.

- **Automatic checks** reserve one attempt per 24 hours per user and installation channel before starting the request. All app windows share this reservation. It survives restarts and failed checks. An HTTP 304 still counts as a request.
- **Check for updates** requests a fresh index on demand. A second click within a minute reuses a recent result or waits for the cooldown. The checker respects a longer rate-limit delay in seconds up to 24 hours. Successful manual checks postpone the next automatic check. Reading cached data never refreshes its timestamp.
- **Install and restart** and approved installations on quit fetch a separate signed feed for the chosen version, then the package. Standalone installations try the versioned feed on Pages first. On a network failure they wait one second and try the original feed once. There is no mirror retry after an invalid signature, an unexpected version or a failed package download. The same standalone version has a one-minute cooldown between install attempts.
- **Download directly** opens the official file in the browser. The app builds this link from the validated version and local platform. If the index itself is unavailable, **All releases** opens the GitHub Releases page.

A 429 from an installation feed does not indicate how often the version check ran. On macOS, the feed check times out after 15 seconds per host. On Windows and Linux each feed request has a 12-second limit. Existing builds through 1.5.0 still use the original feed. If those builds cannot retrieve it, install a newer package manually once.

## Local build

The [native checker](../crates/open-360-link-gui/src/updates.rs) uses [system curl](../crates/open-360-link-gui/src/updates/net.rs) with a 10-second limit and a 512 KiB response cap. A missing or unavailable curl leaves a link to browse releases. [About](../crates/open-360-link-gui/src/updates/ui.rs) opens the validated tag only on request. Standalone Mac bundles built without Sparkle and portable builds without an installation manifest use manual installation.

For a local Mac build with the standalone marker, run these commands from the controller root with the workspace version. The output is separate from the installed app.

```sh
cargo build --locked --release -p open-360-link-gui
python3 scripts/ci/build-macos-app.py --prebuilt target/release/open-360-link-gui 1.5.1 --output "dist/updates/Open 360 Link.app"
```

To enable signed updates in this local build, append `--sparkle-archive "$OPEN360_SPARKLE_ARCHIVE" --sparkle-production` to the Python command. Set the archive path to the official Sparkle 2.11.1 tar.xz file. The build needs only the public key. It cannot install a standalone release until signed feeds have been published.

The [packager](../scripts/ci/build-macos-app.py) writes the marker for prebuilt apps before signing. [Windows and Linux packages](../scripts/ci/package-release.sh) carry it beside the executable. Bare source builds have manual checks only. The original Homebrew formula has no explicit marker. Its FFmpeg path file remains a lookup hint even when FFmpeg is absent. The app recognizes the default formula by its FFmpeg resource and exact versioned directory under `Cellar/open-360-link`. Versioned formulas, HEAD and unrecognized layouts keep manual checks. The [Homebrew workflow](../.github/workflows/homebrew.yaml) updates the tap independently when a stable release is published.

## Installing on Windows and Linux

The [packager](../scripts/ci/package-release.sh) ships the GUI, CLI, server, documentation and resources in one directory. [The inventory](../scripts/ci/portable-package.py) records the package version, platform and SHA-256 of every shipped file. Keep both `install-source` and `install-manifest.json` next to the executable. Versions through 1.4.1 require one manual upgrade. Running a loose binary from a source build does not enable self-installation.

The [shutdown checks](../crates/open-360-link-gui/src/updates/install.rs) apply to all desktop installers. A manual install requires confirmation. Installing on normal quit requires separate consent for this directory, daily checks, a matching result less than 24 hours old, and a version the user hasn't skipped or tried already. Turning daily checks off clears consent. Recording, saving, another GUI and an unfinished check can defer installation.

The [worker](../crates/open-360-link-gui/src/updates/worker.rs) waits for the GUI to exit. Windows runs a temporary copy from the app's configuration directory so it can move the original executable. Linux can run the existing executable during replacement. The worker does not elevate privileges. On Linux the installation directory and its parent must belong to the current user and must not be writable by the group or others.

1. The worker retrieves the versioned portable manifest from Pages or the [backup feed](https://raw.githubusercontent.com/GimbalDesk/open-360-link/update-feeds/portable.json) and checks its Ed25519 signature with the embedded public key. It requires the exact approved stable tag and the archive name for the running architecture. It constructs the download URL locally.
2. The [installer](../crates/open-360-link-gui/src/updates/portable.rs) checks the SHA-256 of the entire download before extraction. It unpacks only regular files in the expected release directory, with limits on file count and total size. It checks the new inventory and rechecks the old files before replacement. Extra files, edits, links and busy tools can block the update. Keep recordings outside the installation.
3. The app keeps its original path. Linux uses an atomic directory exchange. Windows moves the old folder to a sibling backup before moving the new one into place. A failed second move restores the backup. A short startup check runs the installed GUI without a window or camera and checks the version. Failure rolls back to the old folder. Manual installs reopen the app. Updates on quit leave it closed.
4. The next launch reports the outcome. After a successful update, remove the sibling backup ending in `.previous-vX.Y.Z` when you no longer need it. Existing backups are never overwritten. If Windows loses power between moves, restore the previous folder by renaming that backup to the original folder name while the app and tools are closed. To retry a failed update, check again and confirm manually.

The signed manifest authenticates updates within Open 360 Link. It does not provide Windows publisher identification. Keep using the official download page for the first installation.

## Installing on macOS

The [Mac handoff](../crates/open-360-link-gui/src/updates/mac.rs) checks the installation at launch and again on exit. **Install and restart** and **Update via Homebrew** show a confirmation before closing the GUI. A normal quit installs only with separate consent for that installation and leaves the app closed. The preference is scoped to the canonical standalone bundle or the Homebrew opt path. Turning daily checks off also clears consent.

Manual installation opens a progress panel. Homebrew shows the refresh, version check, installation and verification stages. Sparkle reports download and extraction progress. Installation on ordinary quit is silent. The next launch confirms success once after verifying the running version and installation location. A failure explains the next step in About. For example, a rejected Homebrew download reports a checksum mismatch. The same version cannot loop on each quit.

The app defers while capture is starting, recording, saving video or saving a screenshot. A second running copy blocks replacement. Automatic installation requires a validated result less than 24 hours old, no pending check and no skip for that version. To retry after a failure, check again and confirm the install manually.

**Homebrew formula.** About shows a newer stable release as available. The app must be the current stable, unpinned `gimbaldesk/tap/open-360-link` formula under `/opt/homebrew` or `/usr/local`. The app checks the receipt, active symlink, keg name and pin before proceeding. After the GUI exits, the worker refreshes Homebrew metadata, then checks the linked version, tap, pin and available version in `brew info --json=v2`. The upgrade proceeds only if Homebrew offers the approved version. Only `brew upgrade --formula gimbaldesk/tap/open-360-link` is requested. Homebrew can also upgrade dependencies. The worker verifies the resulting bundle and signature before reopening it. The formula uses Homebrew for installation.

**Homebrew cask.** The `open-360-link-app` cask installs the unmodified desktop DMG bundle in Applications and declares `auto_updates true`. The app uses the standalone Sparkle channel. The optional `open-360-link-tools` formula updates the CLI and server independently. [Migration guide](https://github.com/GimbalDesk/homebrew-tap#switch-from-the-original-formula).

**Standalone.** The [Sparkle helper](../crates/open-360-link-gui/src/updates/sparkle.m) runs after the GUI exits on macOS 12 or later. It requires a signed feed, the approved version, the architecture-specific GitHub DMG and archive validation before extraction. It refuses delta updates, packages and information-only entries. Apps running from a mounted image or App Translocation use manual installation. Existing releases require a one-time upgrade into a build that includes the updater.

## Signing desktop releases

The [checked-in public key](../scripts/ci/sparkle-public-key.txt) belongs to the Sparkle account `org.gimbaldesk.open-360-link.sparkle` in the signing Mac’s login Keychain. Keep this identity for subsequent releases. The [packager](../scripts/ci/package-release.sh) enables Sparkle only when the repository variable `OPEN360_SPARKLE_ENABLED` is exactly `true`. Homebrew formula upgrades are independent of this setting.

#### One-time setup in the GitHub web interface

The setup uses your GitHub browser session. The hosted runner uses its own short-lived workflow token. No personal token or local GitHub CLI login is needed.

1. In Keychain Access on the signing Mac, choose **login** and find **Private key for signing Sparkle updates**. Check the account is `org.gimbaldesk.open-360-link.sparkle` and the service is `https://sparkle-project.org`. **Copy Password** copies the private signing key. Keep every character including the final `=`. Save an independent encrypted backup. GitHub cannot show you a stored secret later.
2. Open [Settings → Environments](https://github.com/GimbalDesk/open-360-link/settings/environments) in **GimbalDesk/open-360-link** and select or create `sparkle-signing`. Under **Deployment branches and tags**, select **Selected branches and tags**. Add one **Branch** rule for `master` and one **Tag** rule for `v*`. Limit who can update master and create matching tags using repository rulesets. These patterns alone do not control who creates tags. Review workflows allowed to use the environment. Leave required reviewers and wait timers off for unattended signing.
3. On the same page, choose **Environment secrets → Add environment secret**. Use the name `OPEN360_SPARKLE_PRIVATE_KEY` and paste the full Keychain password into **Value**. Save it once and clear the clipboard and any clipboard history. Never include the private key in a variable, commit, log, screenshot or chat.
4. Open [Settings → Secrets and variables → Actions → Variables](https://github.com/GimbalDesk/open-360-link/settings/variables/actions). Choose **New repository variable**, enter `OPEN360_SPARKLE_ENABLED` with the value `true` in lowercase and save it. The build jobs read this variable outside the signing environment. Only the private key belongs under `sparkle-signing`.
5. Changes to the [signing workflow](../.github/workflows/sparkle.yaml), signing scripts or public key on `master` automatically check the setup. To repeat the check after changing GitHub settings, open [Actions → Publish signed desktop updates](https://github.com/GimbalDesk/open-360-link/actions/workflows/sparkle.yaml). Select **Run workflow**, choose `master`, leave the tag **empty** and start the run. **Verify signing setup without publishing** should succeed and **publish** should be skipped. This read-only check derives the public key from the secret, compares it with the app’s key and checks the enable flag. It needs no release, produces no signed files and makes no feed changes.
6. Build fresh assets from the reviewed commit with the setting enabled. The existing release process can reuse a previous master build or completed draft. Avoid reusing artifacts made before enabling Sparkle. Confirm both DMGs include the helper and expected key before publishing. Developer ID signing and Apple notarization remain separate from Sparkle. The current bundles are ad hoc signed.

The next stable release signs automatically. The workflow token needs write access to the `update-feeds` branch. A successful setup check verifies the credentials only. It does not test that write access or the release downloads.

#### What happens on a stable release

Publishing a stable release starts [Publish signed desktop updates](../.github/workflows/sparkle.yaml). The workflow uses the trusted scripts from master and checks that the tag belongs to its history. It verifies the seven published asset digests against the checksum manifest, downloads both DMGs and checks their bytes, code signatures, architecture, bundle version, public key and feed settings. Only the signing steps receive the private key during publication. They check the derived public key, sign and verify the Mac DMGs and feeds, and sign a separate message containing a portable update identifier, the release tag and the three portable archive hashes and filenames. The same protected signing environment and enable flag cover all three platforms.

The [publisher](../scripts/ci/publish-sparkle.py) writes both Mac feeds and `portable.json` in a single non-force push to `update-feeds`. Older apps and the fallback use the [Apple Silicon feed](https://raw.githubusercontent.com/GimbalDesk/open-360-link/update-feeds/arm64.xml) or the [Intel feed](https://raw.githubusercontent.com/GimbalDesk/open-360-link/update-feeds/x86_64.xml). These URLs are populated by the first successful signing run. The seven downloads and checksum file stay unchanged.

The [Pages workflow](../.github/workflows/pages.yaml) rebuilds the site after signing completes and on master pushes. It checks out a single snapshot of the feed branch, verifies the portable signature, matches the three feeds to the release metadata and publishes the index and original signed files together. For example, clients use the version in the index to construct the directory `updates/v1.5.1/`. The site includes only the current version. If a deployment fails, the previous site stays live. Retry **GitHub Pages** on master after correcting the cause.

If signing fails, the previous feeds remain available. Rerun [the workflow](https://github.com/GimbalDesk/open-360-link/actions/workflows/sparkle.yaml) on master with the latest published stable tag including its `v` prefix. Identical feeds are a no-op. The publisher rejects a downgrade or changed files for an already published version. Fix a bad release with a higher version. To pause future signing and embedding, set `OPEN360_SPARKLE_ENABLED=false`. This does not revoke published updates.

### Repeating the checks

- Run `cargo test --locked -p open-360-link-gui updates::` for the GUI, signed ZIP and tarball installations, and rollback scenarios. macOS also runs controlled Homebrew scenarios. The real Homebrew rehearsal used a separate prefix, cache, Cellar and file-only tap, with local 1.3.0 and 1.4.0 builds and simulated camera input. It covered a pin, an incorrect checksum, manual relaunch, installation on quit and confirmation on the next launch.
- Run `python3 -B scripts/ci/test-macos-updates.py "$OPEN360_SPARKLE_ARCHIVE"` on a Mac with command line tools, OpenSSL with Ed25519 support and a logged-in desktop. An ephemeral key signs a loopback feed and a disposable DMG. The test checks a mismatched release, invalid feed signature, damaged image and successful installation with and without restart. It leaves the real Keychain and installed app alone.
- Run `python3 -B -m unittest discover -s scripts/ci/tests` for the release automation. The publication scenario uses a local bare Git repository, fixture release metadata and file-only Git transport. It tests retry, rollback refusal, swapped feeds, changed downloads and advancing the desktop feeds together.
