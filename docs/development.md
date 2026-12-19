# Developing Liveshot

[Русский](development.ru.md) · [README](../README.md)

## Install the tools

### Windows

In PowerShell, install Git, Rust, and Python. Python is used for documentation checks and packaging. If you do not have `winget`, use the official [Git](https://git-scm.com/install/windows), [Rust](https://rustup.rs/), and [Python](https://www.python.org/downloads/windows/) installers.

```powershell
winget install --id Git.Git --exact
winget install --id Rustlang.Rustup --exact
winget install --id Python.Python.3.12 --exact
```

Install the [Microsoft C++ Build Tools](https://learn.microsoft.com/en-us/cpp/overview/acquire-msvc) with the **Desktop development with C++** workload and a Windows SDK. On Windows ARM64, select the ARM64 MSVC components and the native ARM64 Rust toolchain. To build the Windows x64 setup EXE, install [Inno Setup 6.7.4](https://github.com/jrsoftware/issrc/releases/tag/is-6_7_4) and add the folder containing `ISCC.exe` to PATH or set `$env:ISCC` to its full path.

Open a new PowerShell after installation. If MSVC is missing from the shell, use **Developer PowerShell for Visual Studio**.

### Debian 12 or Ubuntu

Run these commands in a Linux terminal. Install Rust with [rustup](https://rustup.rs/). In WSL, use the terminal of your Linux distribution.

```sh
sudo apt update
sudo apt install build-essential ca-certificates curl git pkg-config python3 binutils fontconfig fonts-dejavu-core libxkbcommon-dev libx11-dev libwayland-dev
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh
. "$HOME/.cargo/env"
```

The interface needs a graphical X11 or Wayland session and D-Bus. On a minimal X11 setup, run `sudo apt install libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0` before starting Liveshot. On Wayland, install `xdg-desktop-portal` and the backend for your desktop. Capturing through ScreenCast can require PipeWire and GStreamer plugins. [Linux capabilities and runtime packages](usage.md#screenshots-on-linux)

### macOS

From Terminal, run `xcode-select --install`, then install [Rust](https://rustup.rs/) and [Python 3.11 or newer](https://www.python.org/downloads/macos/). Check that `python3 --version` shows at least 3.11 before packaging. To test recording, give Liveshot screen recording and microphone permissions in System Settings. [First launch on macOS](usage.md#first-launch-on-macos)

## Clone and run

Run these commands from the directory where you want the source checkout. The Rust version matches CI.

```sh
git --version
git clone https://github.com/Vlad1slav1vanov/liveshot.git
cd liveshot
rustup toolchain install 1.100.0 --profile minimal --component rustfmt,clippy,rust-docs
rustup override set 1.100.0
rustc -vV
cargo --version
cargo run --locked -- settings
```

On Windows, check Python with `python --version` or `py -3 --version`. On Linux and macOS, use `python3 --version`. Liveshot opens its settings window. Find its menu in the Windows notification area, in the macOS menu bar, or in your Linux tray if the desktop supports StatusNotifier. If another copy is already running, quit it from its menu first. To test a screen region on X11, press Ctrl+Alt+A. On Wayland, choose **Снять область** and confirm the portal prompt.

## Checks and local builds

Run from the repository root.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -m unittest discover -s scripts
cargo build --release --locked
```

In Windows PowerShell, replace `python3` with `python` or `py -3`. The last command builds `target/release/liveshot.exe` on Windows or `target/release/liveshot` on Linux and macOS.

| Target | Command from the repository root | Files |
|---|---|---|
| Windows x64, PowerShell | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Portable ZIP and setup EXE |
| Windows 11 ARM64, PowerShell | `powershell -NoProfile -File .\scripts\build-windows.ps1` | Native ZIP containing the EXE |
| Linux x64 or ARM64, Bash | `./scripts/build-linux.sh` | tar.gz |
| macOS Intel or Apple Silicon, Terminal | `./scripts/build-macos.sh` | Portable ZIP and DMG containing the same `Liveshot.app` |

Each command builds the target shown on the `host` line of `rustc -vV` and prints the output paths in `dist/native-*/packages/`. Use Debian 12 for Linux release compatibility.

On Mac, the script signs the app locally (ad hoc) and creates the disk image with the built-in `hdiutil`. You can build and distribute both packages without an Apple Developer account. Gatekeeper may prompt on first launch. See [package verification](releasing.md#verify-the-native-release-package) and [release modes](releasing.md#choose-the-macos-release-mode).

You can open PowerShell from WSL with `powershell.exe`. From PowerShell, change to a checkout on the Windows file system and run the Windows command above. Keep your checkout on the Linux file system when building Linux packages in WSL. [Windows and WSL interop](https://learn.microsoft.com/en-us/windows/dev-environment/wsl-interop)

## Build every platform from WSL

Install the [GitHub CLI](https://cli.github.com/) inside WSL and run `gh auth login`. Your account needs permission to start **Check Liveshot** in the selected repository. You can use your own fork with Actions enabled. Choose a branch you have already pushed to GitHub.

```sh
./scripts/build-all.sh Vlad1slav1vanov/liveshot main
```

The script prints the selected GitHub commit and a link to its run. On success, `dist/release-preview/<ID>/assets/` contains nine verified packages (six portable archives, one Windows setup EXE and two Mac DMGs) and `SHA256SUMS.txt`. If the branch still produces PKGs, a DMG is missing or a checksum fails, the script reports an error and keeps earlier downloads. This check creates no tag or release. [Prepare a public release](releasing.md#prepare-a-draft)
