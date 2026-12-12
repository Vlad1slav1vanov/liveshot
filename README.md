# Liveshot

**English** · [Русский](README.ru.md) &nbsp; / &nbsp; [Downloads](https://github.com/Vlad1slav1vanov/liveshot/releases) · [User guide](docs/usage.md) · [MIT](LICENSE)

Capture a screen or a selection and mark it up with arrows, rectangles, freehand strokes and text. On Windows and Mac, switch the same selection to a looping GIF or an MP4 with microphone and system audio.

![Liveshot editor with a selected area, an arrow and the Screenshot, GIF and Video controls](docs/capture-ui/editor.png)

The app interface is in Russian. The [English guide](docs/usage.md) pairs each instruction with the label you’ll see.

## Download

Open [GitHub Releases](https://github.com/Vlad1slav1vanov/liveshot/releases), including pre-releases. Choose the file ending shown below under **Assets**. If no packages are listed yet, [build from source](#build-from-source).

| System | File ending | After extraction |
|---|---|---|
| Windows x64 | `windows-x64.zip` | Run `liveshot.exe` |
| macOS 14+ · Apple Silicon | `macos-arm64.zip` | Open `Liveshot.app` |
| macOS 14+ · Intel | `macos-x64.zip` | Open `Liveshot.app` |
| Linux x64 | `linux-x64.tar.gz` | Run `./bin/liveshot settings` |
| Linux ARM64 | `linux-arm64.tar.gz` | Run `./bin/liveshot settings` |

Compare the archive’s SHA-256 with `SHA256SUMS.txt` from the same release. The initial Windows build has no publisher signature. macOS builds are signed locally and have no Apple notarization. Your OS may warn or block startup. See [first launch and permissions](docs/usage.md#before-you-start) and [Linux requirements](docs/usage.md#screenshots-on-linux).

## Quick start

1. Press **Ctrl+Alt+A** on Windows or X11, or **⇧⌘A** on Mac. On Wayland, use the desktop shortcut portal or choose **Снять область** in the tray.
2. Drag a rectangle. Choose a tool and draw on the image. Use **Ctrl+Z** or **⌘Z** to undo.
3. Choose **Сохранить** to save a PNG. On Windows and Mac, choose **Копировать** to copy, **GIF** for animation or **Видео** for video.

| Feature | Windows | macOS | Linux |
|---|:---:|:---:|:---:|
| Screenshots, annotation and PNG export | Yes | Yes | Yes |
| Global shortcuts | Yes | Yes | X11 / Wayland portal |
| Copy an image to the clipboard | Yes | Yes | — |
| GIF and MP4 recording, cursor and click effects | Yes | Yes | — |
| MP4 microphone and system audio | Yes | Yes | — |
| HEX color picker | Yes | — | — |

## Build from source

Install [Rust](https://rustup.rs/) with Cargo and rust-docs, native build tools and Python 3.11+ for packaging. See [platform prerequisites and checks](docs/releasing.md#build-a-local-package).

```sh
cargo build --release --locked
python3 scripts/package.py
```

On Windows use `python` for `python3`. Find local archives in `dist`.

## Contribute

[Report an issue](https://github.com/Vlad1slav1vanov/liveshot/issues) with your OS, processor, Liveshot version and steps to reproduce. On Linux include X11 or Wayland. Before opening a pull request, run the [checks](docs/releasing.md) and update both language versions for user-facing changes.

Liveshot’s own code uses the [MIT license](LICENSE). Dependencies and artwork retain their [third-party notices](THIRD_PARTY_NOTICES.md).
