# Preparing a Liveshot release

## Build a local package

Use a Git checkout, Rust 1.100.0 with Cargo, rust-docs, Clippy and rustfmt, Python 3.11+ and the native build tools. Use the MSVC C++ build tools and Windows SDK on Windows or Xcode command line tools on macOS. On Debian 12 install `build-essential ca-certificates git pkg-config python3 binutils fontconfig fonts-dejavu-core libxkbcommon-dev libx11-dev libwayland-dev`. Run from the repository root. On Windows use `python` for `python3`.

Use the command for your platform to package the target shown by `rustc -vV`. Each command prints its packages under `dist/native-*/packages/`. See the [developer guide](development.md#checks-and-local-builds) for tool installation and first launch.

| Platform | Command | Packages |
|---|---|---|
| Windows x64 | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Portable ZIP and setup EXE |
| Windows ARM64 | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Portable ZIP |
| Debian 12 x64 or ARM64 | `./scripts/build-linux.sh` | tar.gz |
| macOS Intel or Apple Silicon | `./scripts/build-macos.sh` | Portable ZIP and DMG with the same `Liveshot.app` |

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/notices.py
python3 -m unittest discover -s scripts
python3 scripts/package.py
```

On Windows, if the startup shortcut test reports a different saved path, check `TMP` and `TEMP`. The shell can expand a short path such as `RUNNER~1` when saving a shortcut. Set both variables in the test session to the full path of a writable temporary directory and rerun the tests. CI uses `RUNNER_TEMP` for this step.

Running `scripts/package.py` directly without `--stage` keeps the full Rust triple in filenames under `dist`. To cross-build an existing GNU configuration, supply a suitable linker and Rust target, then run `python3 scripts/package.py --target x86_64-pc-windows-gnu`.

For the Windows x64 wizard, install [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/releases/tag/is-6_7_4). Put `ISCC.exe` on `PATH` or set `ISCC` to the full compiler path.

On Mac, `./scripts/build-macos.sh` signs the app locally with `codesign` and creates a read-only DMG using `hdiutil`. No Apple Developer account or signing secrets are needed. Expect paths ending in `-portable.zip` and `-installer.dmg` for the host architecture. Use the pair only when the command succeeds and both files exist.

## Verify the native release package

Use a new staging directory each time. This example runs on Debian x64. Replace the triple with the corresponding entry from `python3 scripts/targets.py` for other native hosts.

```sh
python3 scripts/package.py --stage dist/check
python3 scripts/verify_package.py x86_64-unknown-linux-gnu dist/check
```

On Windows x64 and macOS, pass `--with-installer` to both commands to build and check the pair. Use a Windows account without an existing Liveshot installation. The Windows verifier installs in a temporary directory, checks the Start Menu shortcut and uninstall entry, and uninstalls the test copy. On Linux, expect the tar.gz and `report-portable.json`.

On Apple silicon, use the commands below. On Intel, substitute `x86_64-apple-darwin`.

```sh
python3 scripts/package.py --stage dist/check --with-installer
python3 scripts/verify_package.py aarch64-apple-darwin dist/check --with-installer
```

Check that the verifier mounts the DMG read-only, checks the Applications link and bilingual README, copies the app to a temporary directory and ejects its own volume. It must leave the installed app untouched. Compare `report-portable.json` and `report-installer.json`. Their `payload_sha256` values must match. Each `sha256` must match its own final file. For a Developer ID pair, add `--require-notarized` to the verification command.

| Report field | Local ZIP | Local DMG | Developer ID ZIP | Developer ID DMG |
|---|---|---|---|---|
| `signing` | `ad-hoc` | `ad-hoc` | `developer-id-notarized` | `developer-id-notarized` |
| `app_signing` | `ad-hoc` | `ad-hoc` | `developer-id-application` | `developer-id-application` |
| `container_signing` | `not-applicable` | `unsigned` | `not-applicable` | `developer-id-application` |
| `notarized` | `false` | `false` | `true` | `true` |

On Windows 11 ARM64, stage with `python scripts/package.py --stage dist/check`, then run `python scripts/verify_package.py aarch64-pc-windows-msvc dist/check`. Expect `liveshot-<version>-windows-arm64.zip` and `report-portable.json`.

The verifier runs the unpacked or installed executable with `--help`. Use only trusted builds. It checks architecture, notices and resources and records the final file and executable hashes, package type, signing status, Git revision, tool versions and Linux library requirements. Use a clean checkout for release evidence so the revision identifies the sources that produced the package.

## Review licenses

Review the normal dependency graph and embedded resources whenever dependencies or artwork change. The tool reads crates.io archives from the Cargo cache, checks the hashes against Cargo.lock and combines notices for the release targets plus local Windows GNU and GNULLVM builds. Run `python3 scripts/notices.py --write` after reviewing changes, then inspect the diff and run the checks above. For a new license or missing notice, review the actual terms and add any required texts and sources before changing the checks.

Each package distributes the project license, Lucide and Feather notices, the third-party notices, the original option-ext source archive and Rust standard library notices. They live beside the EXE, under `Liveshot.app/Contents/Resources` or under `share/doc/liveshot`. The Windows installer also distributes the Inno Setup license. Include all resources before signing on macOS.

## Rehearse without publishing

The [0.1.0 rehearsal report](release-verification.md) records the tested revision, archive hashes, desktop checks and remaining device tests in Russian.

Use **Check Liveshot** on a pull request, a push to main or a manual run. These runs have read access and never create tags or releases. Each `package-<triple>` artifact contains the expected packages for that target and one JSON report per format. Check their commits against the run’s checkout SHA. The merge commit tested for a pull request may differ from its branch tip.

From WSL, run `./scripts/build-all.sh OWNER/REPO BRANCH` with an authenticated GitHub CLI account that can dispatch the workflow. It prints the selected commit and run URL, then verifies and saves that run’s bundle under `dist/release-preview/<run-id>/`. This bundle has the check builds, including locally signed macOS apps. The tagged workflow prepares the final `release-candidate` separately.

The `release-preview` artifact contains `notes.md`, `manifest.json`, `commit.txt` and an `assets` directory. The assets contain six portable archives, including the Windows ARM64 ZIP, one Windows setup EXE, two Mac DMGs and `SHA256SUMS.txt`. From the assets directory run `sha256sum --check SHA256SUMS.txt` on Linux or `shasum -a 256 -c SHA256SUMS.txt` on Mac. On Windows compare `Get-FileHash -Algorithm SHA256` for each file against the matching line.

To reproduce assembly locally, check out that exact commit, extract the native artifacts under `packages/package-<triple>/` and run `python3 scripts/release.py assemble packages bundle` with a fresh output directory. Review the notes and verify the checksums in `bundle/assets`.

## Choose the macOS release mode

Review `MACOS_DISTRIBUTION` in `.github/workflows/release.yml` at the commit to tag. The workflow passes the selected mode to tag validation, assembly and draft verification. An absent or unknown mode blocks the release.

**Without an Apple Developer account**, keep `ad-hoc`. The workflow uses both native package pairs from the same run and skips the signing job. The app is locally signed, the DMG is unsigned, and neither download is notarized. The release notes must explain the potential Gatekeeper prompt and link to [first launch on macOS](usage.md#first-launch-on-macos).

### Optional Developer ID signing

Select `developer-id-notarized` only with a protected GitHub environment named `release-signing` whose deployment rules allow the release tags `v*`. Configure these secrets for the same Apple Developer team before tagging.

| Secret | Value |
|---|---|
| `MACOS_CERTIFICATES_P12` | Single-line base64 of a PKCS#12 export containing the Developer ID Application identity and private key |
| `MACOS_CERTIFICATES_PASSWORD` | Password for the PKCS#12 export |
| `MACOS_APP_IDENTITY` | Exact certificate name starting with `Developer ID Application:` |
| `APPLE_NOTARY_KEY_P8` | Single-line base64 of the team API private key file |
| `APPLE_NOTARY_KEY_ID` | ID of the API key |
| `APPLE_NOTARY_ISSUER` | Issuer ID of the App Store Connect team |

The signing jobs use temporary keychains and sign both the app and the disk image with Developer ID Application. Verify Hardened Runtime and the audio input entitlement on the app, plus the signatures and notarization tickets for the app inside each ZIP and the DMG itself. If Apple rejects a submission, inspect the submission log. Missing keys, a failed signing job or invalid signatures or tickets must stop the release before draft creation. The workflow cannot fall back to local signing. [Apple distribution and notarization](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## Prepare a draft

1. Choose an unused numeric version, update Cargo.toml and the root package in Cargo.lock together, and add exactly one matching `## X.Y.Z` section with nonempty `### English` and `### Русский` sections in CHANGELOG.md. Record tested systems and pending live tests. The release script adds the **Portable** and **Installer** links and signing status.
2. Review the [macOS release mode](#choose-the-macos-release-mode) and a successful rehearsal for that revision. When the maintainer decides to prepare the release, create and push the matching tag at the reviewed commit. Keep release tags restricted to trusted maintainers.
3. **Prepare Liveshot draft** verifies the tag, repeats the native checks and assembles `release-candidate` in the selected mode. The draft job rechecks the tag, manifest, notes and checksums before uploading all ten attachments. The checksums cover the final bytes of each download.
4. Download the draft attachments and compare every digest with `release-candidate` from the same run. Complete the [desktop acceptance](#desktop-acceptance). Confirm one link per package under **Portable** or **Installer**, including a DMG for each Mac architecture. Check the signing status and first-launch instructions in both languages. The first release with the Windows installer can use unsigned EXEs. The guide explains SmartScreen.
5. After review, the maintainer publishes manually with **Pre-release** selected. Check the Releases link from each README and verify the package links as a visitor.

## Desktop acceptance

Use clean systems without development tools. Download the exact draft attachments through a browser and match their hashes to the candidate from the same run. Repeat acceptance if a file changes. Confirm capture, annotation, PNG export and supported recording functions. **Keep the release in draft if a required check fails or a result is missing.**

### macOS 14 and later

1. On both Apple silicon and Intel, test the DMG and ZIP independently. Start each test with Gatekeeper enabled, the internet download quarantine intact and no previous exception for Liveshot. Use a fresh system or restore a clean snapshot between formats.
2. Follow the [user guide](usage.md#first-launch-on-macos). Check the DMG opens in Finder and contains the app, the Applications link and a readable bilingual README. Drag the app into Applications and eject the DMG. For the ZIP, extract and move the app to Applications.
3. Open the installed app. Record any prompts and the exact action taken. For an expected unverified-developer warning on a trusted ad hoc build, use the per-app confirmation in Privacy & Security. Stop on damage, a malware warning, a policy block or any need to weaken system protection.
4. Verify the running path under `/Applications/Liveshot.app`, version and menu bar icon. Quit and reopen without the image. Grant screen and microphone permissions separately and check a screenshot and an MP4 with audible voice.
5. Test upgrading from a previous Portable ZIP and separately from a copy installed by the old PKG. For each starting point, change the save folder, shortcuts and recording settings, make a capture, then quit. Copy from the new DMG and choose Replace when prompted. Verify the installed path, version, settings and saved files after reopening. Record any renewed permission requests.

Copy this record for each architecture and scenario.

| Field | Result |
|---|---|
| macOS version, processor, browser, scenario (fresh DMG, fresh ZIP, ZIP upgrade or PKG upgrade) | |
| Tag, commit, asset name, SHA-256 and signing mode | |
| Gatekeeper prompts, actions and outcome | |
| Installed path, version, menu bar, first launch and relaunch | |
| Previous version, preserved settings and saved files on upgrade | |
| Screen capture, microphone permissions and MP4 playback | |

### Windows x64

1. Record OS version, architecture, tag revision, filename, SHA-256 and SmartScreen prompts under normal policy. Complete the wizard, open Liveshot from Start and check its path, version, tray icon and a screen capture.
2. Use the published v0.1.0 ZIP, change the save folder, shortcuts and recording settings, and save a capture. Quit the old copy, run the candidate installer and verify the values and files. If the portable copy uses start at login, update its shortcut from the installed app and confirm its target.
3. Repeat with an older installed build using the same installer identifiers. For the first release with installers, use a test build with a lower version. Confirm the new version starts from the same path and loads the profile.
4. Test the extra tasks in both installer languages. Check the desktop shortcut and startup both selected and cleared, the final launch checkbox, and the taskbar guide. Sign in again to check background launch, then disable startup in Windows and verify the installer shows and preserves that state on update. Test a conflicting desktop shortcut, a ZIP copy with startup enabled, and an unattended install. Uninstall through Settings and check removal of the Start Menu and installed copy’s startup shortcuts. The test profile, captures and unrelated shortcuts should remain. Record each result.

### Windows ARM64 portable

For the first Windows ARM64 release, download the ARM64 ZIP from the draft and match its SHA-256 to `release-candidate` from the same run. On a Windows 11 ARM64 device, extract the ZIP, start `liveshot.exe`, find the tray icon and test global shortcuts with another app focused. Capture the full display and a selected area, then open both saved PNGs. Play back a GIF with motion and an MP4 with distinct audible signals from the microphone and system output.

Record the device, Windows version, release version and revision, ZIP name and SHA-256, and the result of each check in [Windows verification](windows-verification.md). Match the recorded hash to the draft attachment before publishing. Repeat acceptance if the attachment hash changes.

## Recover a partial upload

Compare the existing draft to `release-candidate` from the original run. If an upload was partial, compare the hashes of the files already present and attach the missing files from that exact candidate. Download and recheck all attachments. A retry stops on the existing tag’s release. If a digest conflicts or the original candidate is unavailable, keep the draft unpublished and prepare a corrected version. Record corrections in the next changelog entry.
