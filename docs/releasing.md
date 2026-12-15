# Preparing a Liveshot release

## Build a local package

Use a Git checkout, Rust 1.100.0 with Cargo, rust-docs, Clippy and rustfmt, Python 3.11+ and the native build tools. Use the MSVC C++ build tools and Windows SDK on Windows or Xcode command line tools on macOS. On Debian 12 install `build-essential ca-certificates git pkg-config python3 binutils fontconfig fonts-dejavu-core libxkbcommon-dev libx11-dev libwayland-dev`. Run from the repository root. On Windows use `python` for `python3`.

Use the command for your platform to package the target shown by `rustc -vV`. Each command prints its packages under `dist/native-*/packages/`. See the [developer guide](development.md#checks-and-local-builds) for tool installation and first launch.

| Platform | Command | Packages |
|---|---|---|
| Windows x64 | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Portable ZIP and setup EXE |
| Windows ARM64 | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Portable ZIP |
| Debian 12 x64 or ARM64 | `./scripts/build-linux.sh` | tar.gz |
| macOS Intel or Apple Silicon | `./scripts/build-macos.sh` | ZIP with `Liveshot.app` and setup PKG |

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/notices.py
python3 -m unittest discover -s scripts
python3 scripts/package.py
```

On Windows, if the startup shortcut test reports a different saved path, check `TMP` and `TEMP`. The shell can expand a short path such as `RUNNER~1` when saving a shortcut. Set both variables in the test session to the full path of a writable temporary directory and rerun the tests. CI uses `RUNNER_TEMP` for this step.

Local packages keep their full Rust triple in `dist`. To cross-build an existing GNU configuration, supply a suitable linker and Rust target, then run `python3 scripts/package.py --target x86_64-pc-windows-gnu`. A Mac is needed to package and sign a Mac app.

For the Windows x64 wizard, install [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/releases/tag/is-6_7_4). Put `ISCC.exe` on `PATH` or set `ISCC` to the full compiler path. Local Mac output uses ad hoc application signing. The public signed build follows the tagged release workflow.

## Verify the native release package

Use a new staging directory each time. This example runs on Debian x64. Replace the triple with the corresponding entry from `python3 scripts/targets.py` for other native hosts.

```sh
python3 scripts/package.py --stage dist/check
python3 scripts/verify_package.py x86_64-unknown-linux-gnu dist/check
```

On Windows x64 and macOS, pass `--with-installer` to both commands to build and check the pair. Use a Windows account without an existing Liveshot installation. The Windows verifier installs in a temporary directory, checks the Start Menu shortcut and uninstall entry, and uninstalls the test copy. The Mac verifier expands the `.pkg` without installing it. Both compare the executables in the two packages. On Linux, expect the tar.gz and `report-portable.json`.

On Windows 11 ARM64, stage with `python scripts/package.py --stage dist/check`, then run `python scripts/verify_package.py aarch64-pc-windows-msvc dist/check`. Expect `liveshot-<version>-windows-arm64.zip` and `report-portable.json`.

The verifier runs the unpacked or installed executable with `--help`. Use only trusted builds. It checks architecture, notices and resources and records the final file and executable hashes, package type, signing status, Git revision, tool versions and Linux library requirements. Use a clean checkout for release evidence so the revision identifies the sources that produced the package.

## Review licenses

Review the normal dependency graph and embedded resources whenever dependencies or artwork change. The tool reads crates.io archives from the Cargo cache, checks the hashes against Cargo.lock and combines notices for the release targets plus local Windows GNU and GNULLVM builds. Run `python3 scripts/notices.py --write` after reviewing changes, then inspect the diff and run the checks above. For a new license or missing notice, review the actual terms and add any required texts and sources before changing the checks.

Each package distributes the project license, Lucide and Feather notices, the third-party notices, the original option-ext source archive and Rust standard library notices. They live beside the EXE, under `Liveshot.app/Contents/Resources` or under `share/doc/liveshot`. The Windows installer also distributes the Inno Setup license. Include all resources before signing on macOS.

## Rehearse without publishing

The [0.1.0 rehearsal report](release-verification.md) records the tested revision, archive hashes, desktop checks and remaining device tests in Russian.

Use **Check Liveshot** on a pull request, a push to main or a manual run. These runs have read access and never create tags or releases. Each `package-<triple>` artifact contains the expected packages for that target and one JSON report per format. Check their commits against the run’s checkout SHA. The merge commit tested for a pull request may differ from its branch tip.

From WSL, run `./scripts/build-all.sh OWNER/REPO BRANCH` with an authenticated GitHub CLI account that can dispatch the workflow. It prints the selected commit and run URL, then verifies and saves that run’s bundle under `dist/release-preview/<run-id>/`. This bundle has the check builds, including locally signed macOS apps. The separate `release-candidate` workflow produces the final signed macOS assets for publication.

Download `release-preview` from the same run. It contains `notes.md`, `manifest.json`, `commit.txt` and an `assets` directory. The assets contain six portable archives, including the Windows ARM64 ZIP, three installers and `SHA256SUMS.txt`. From the assets directory run `sha256sum --check SHA256SUMS.txt` on Linux or `shasum -a 256 -c SHA256SUMS.txt` on Mac. On Windows compare `Get-FileHash -Algorithm SHA256` for each file against the matching line.

To reproduce assembly locally, check out that exact commit, extract the native artifacts under `packages/package-<triple>/` and run `python3 scripts/release.py assemble packages bundle` with a fresh output directory. Review the notes and verify the checksums in `bundle/assets`.

## Set up macOS release signing

Use a protected GitHub environment named `release-signing` whose deployment rules allow the release tags `v*`. Use certificates from the same Apple Developer team and a team App Store Connect API key authorized for the Apple notary service. Set these environment secrets before preparing a tagged release.

| Secret | Value |
|---|---|
| `MACOS_CERTIFICATES_P12` | Single-line base64 of a PKCS#12 export containing the Developer ID Application and Developer ID Installer identities with their private keys |
| `MACOS_CERTIFICATES_PASSWORD` | Password for the PKCS#12 export |
| `MACOS_APP_IDENTITY` | Exact certificate name starting with `Developer ID Application:` |
| `MACOS_INSTALLER_IDENTITY` | Exact certificate name starting with `Developer ID Installer:` |
| `APPLE_NOTARY_KEY_P8` | Single-line base64 of the team API private key file |
| `APPLE_NOTARY_KEY_ID` | ID of the API key |
| `APPLE_NOTARY_ISSUER` | Issuer ID of the App Store Connect team |

The signing jobs make a temporary keychain, sign the app with Hardened Runtime and the audio input entitlement, and attach notarization tickets to the app and `.pkg`. A signing job that fails before notarization reports the missing input or keychain operation. If Apple rejects a submission, check the submission log shown by the job. Verify the app signature and ticket inside each final ZIP and the package signature and ticket for each final `.pkg`. The jobs stop before draft creation when a required signature, entitlement or ticket is missing. [Apple distribution and notarization](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## Prepare a draft

1. Choose an unused numeric version, update Cargo.toml and the root package in Cargo.lock together, and add exactly one matching `## X.Y.Z` section with nonempty `### English` and `### Русский` sections in CHANGELOG.md. Record tested systems and pending live tests. The release script adds the **Portable** and **Installer** links and signing status.
2. Review a successful rehearsal for that revision. When the maintainer decides to prepare the release, create and push the matching tag at the reviewed commit. Keep release tags restricted to trusted maintainers.
3. **Prepare Liveshot draft** verifies the tag, repeats the native checks, signs the Mac packages and assembles `release-candidate`. The draft job verifies the tag again and uploads all ten attachments. The `release-candidate` checksums cover the final signed macOS files.
4. Download the draft attachments and compare every digest with `release-candidate` from the same run. Complete the [desktop acceptance](#desktop-acceptance) and confirm the notes link to the attached files under **Portable** and **Installer**. The first release with the Windows installer can use unsigned EXEs. The notes report each file’s status and the guide explains SmartScreen.
5. After review, the maintainer publishes manually with **Pre-release** selected. Check the Releases link from each README and verify the package links as a visitor.

## Desktop acceptance

Use clean systems without development tools. Cover Windows x64 and macOS 14+ on both Apple Silicon and Intel. For each tested package, record the OS version, architecture, tag revision, asset name, SHA-256, system prompts and results.

1. Download the candidate installer and match its hash. Complete the graphical wizard. Launch Liveshot from Start or Applications and verify the actual process path and version. Check the tray or menu bar and a screen capture. On each Mac, grant screen and microphone permissions as prompted and verify an MP4 with microphone input. On Windows, record SmartScreen’s result under the machine’s normal policy.
2. Use the published v0.1.0 ZIP, change the save folder, shortcuts and recording settings, and save a capture. Quit the old copy, run the candidate installer and verify the values and files. If the portable copy uses Windows start at login, update its shortcut from the installed app and confirm its target.
3. Repeat with an older installed build using the same installer identifiers. For the first release with installers, use a test build with a lower version. Confirm the new version starts from the same path and loads the profile. Check Windows removal in Settings, including the Start Menu and installed copy’s startup shortcut. The test profile and captures should still be present.
4. On Windows, test the extra tasks in both installer languages. Check the desktop shortcut and startup both selected and cleared, the final launch checkbox, and the taskbar guide. Sign in again to check background launch, then disable startup in Windows and verify the installer shows and preserves that state on update. Test a conflicting desktop shortcut, a ZIP copy with startup enabled, and an unattended install. Uninstall through Settings and recheck which shortcuts and files remain.
5. Compare the acceptance record against the final asset hashes and confirm the remaining release checks for capture, annotation, PNG export and supported recording functions. Keep the release in draft if a required result is missing.

### Windows ARM64 portable

For the first Windows ARM64 release, download the ARM64 ZIP from the draft and match its SHA-256 to `release-candidate` from the same run. On a Windows 11 ARM64 device, extract the ZIP, start `liveshot.exe`, find the tray icon and test global shortcuts with another app focused. Capture the full display and a selected area, then open both saved PNGs. Play back a GIF with motion and an MP4 with distinct audible signals from the microphone and system output.

Record the device, Windows version, release version and revision, ZIP name and SHA-256, and the result of each check in [Windows verification](windows-verification.md). Match the recorded hash to the draft attachment before publishing. Repeat acceptance if the attachment hash changes.

## Recover a partial upload

Compare the existing draft to `release-candidate` from the original run. If an upload was partial, compare the hashes of the files already present and attach the missing files from that exact candidate. Download and recheck all attachments. A retry stops on the existing tag’s release. If a digest conflicts or the original candidate is unavailable, keep the draft unpublished and prepare a corrected version. Record corrections in the next changelog entry.
