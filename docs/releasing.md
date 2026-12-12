# Preparing a Liveshot release

## Build a local package

Use a Git checkout, Rust 1.100.0 with Cargo, rust-docs, Clippy and rustfmt, Python 3.11+ and the native build tools. Use the MSVC C++ build tools and Windows SDK on Windows or Xcode command line tools on macOS. On Debian 12 install `build-essential ca-certificates git pkg-config python3 binutils fontconfig fonts-dejavu-core libxkbcommon-dev libx11-dev libwayland-dev`. Run from the repository root. On Windows use `python` for `python3`.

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

## Verify the native release package

Use a new staging directory each time. This example runs on Debian x64. Replace the triple with the corresponding entry from `python3 scripts/targets.py` for other native hosts.

```sh
python3 scripts/package.py --stage dist/check
python3 scripts/verify_package.py x86_64-unknown-linux-gnu dist/check
```

For version 0.1.0 expect `liveshot-0.1.0-linux-x64.tar.gz` and `report.json`. The verifier runs the unpacked executable with `--help`. Use only trusted builds. It checks architecture, notices and resources and records the archive digest, HEAD, tool versions and Linux library requirements. Use a clean checkout for release evidence. Local uncommitted changes are not represented by HEAD.

## Review licenses

Review the normal dependency graph and embedded resources whenever dependencies or artwork change. The tool reads crates.io archives from the Cargo cache, checks the hashes against Cargo.lock and combines notices for the release targets plus local Windows GNU and GNULLVM builds. Run `python3 scripts/notices.py --write` after reviewing changes, then inspect the diff and run the checks above. For a new license or missing notice, review the actual terms and add any required texts and sources before changing the checks.

Each archive distributes the project license, Lucide and Feather notices, the third-party notices, the original option-ext source archive and Rust standard library notices. They live beside the EXE, under `Liveshot.app/Contents/Resources` or under `share/doc/liveshot`. Include all resources before signing on macOS.

## Rehearse without publishing

The [0.1.0 rehearsal report](release-verification.md) records the tested revision, archive hashes, desktop checks and remaining device tests in Russian.

Use **Check Liveshot** on a pull request, a push to main or a manual run. These runs have read access and never create tags or releases. All five jobs check their own package. Look at each `package-<triple>` artifact for its archive and JSON report, including Linux shared libraries and the highest required glibc symbol version. Check the commit against the run’s checkout SHA. The merge commit tested for a pull request may differ from its branch tip.

Download `release-preview` from the same run. It contains `notes.md`, `commit.txt` and an `assets` directory with five archives and `SHA256SUMS.txt`. From that directory run `sha256sum --check SHA256SUMS.txt` on Linux or `shasum -a 256 -c SHA256SUMS.txt` on Mac. On Windows compare `Get-FileHash -Algorithm SHA256` for each file against the matching line. One changed file, missing job or wrong revision blocks the release.

To reproduce assembly locally, check out that exact commit, extract each of the five artifacts under `packages/package-<triple>/` and run `python3 scripts/release.py assemble packages bundle` with a fresh output directory. Review the notes and verify the checksums in `bundle/assets`. The rehearsal does not require write credentials.

## Prepare a draft

1. Choose an unused numeric version, update Cargo.toml and the root package in Cargo.lock together, and add exactly one matching `## X.Y.Z` section with nonempty `### English` and `### Русский` sections in CHANGELOG.md. Check links to the new tag, signing limitations, tested systems and pending live tests.
2. Review a successful rehearsal for that revision. When the maintainer decides to release, create and push the matching tag at the reviewed commit. For example, for version 0.1.0 at HEAD use `git tag v0.1.0` followed by `git push origin refs/tags/v0.1.0`. Keep release tags restricted to trusted maintainers.
3. **Prepare Liveshot draft** checks the tag and repeats the matrix against its exact commit. Only the draft job can write a release. It verifies the tag again, refuses an existing draft or public release and uploads six assets without replacing existing files. The preliminary status is a GitHub flag. Leave the app version numeric for macOS.
4. Download the draft attachments. Compare every digest with the same run’s preview. Check launch, screenshot, annotation and PNG export on every system, including X11 and Wayland. Check GIF, MP4, audio, clicks and stop controls on Windows and macOS with a separate test profile and test content. Record the OS, processor, revision and any untested cases. Running `--help` alone does not test capture permissions or audio.
5. Keep the release in draft until review is complete. The maintainer publishes manually with **Pre-release** selected. After publication check the Releases link from each README as a visitor.

## Recover a partial upload

Compare the existing draft to the original run’s `release-preview`. If an upload failed after the Windows ZIP arrived, compare its hash first, then attach only the missing files from that same preview. Download and recheck all six attachments. A retry will stop on the existing tag’s release. If a digest conflicts or the original preview is unavailable, keep the draft unpublished and prepare a corrected version. Preserve published assets and tags. Record corrections in the next changelog entry.
