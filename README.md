# Liveshot

**English** · [Русский](README.ru.md) &nbsp; / &nbsp; [Downloads](https://github.com/Vlad1slav1vanov/liveshot/releases) · [User guide](docs/usage.md) · [Development](docs/development.md) · [MIT](LICENSE)

Capture a screen or a selection and mark it up with arrows, rectangles, freehand strokes and text. On Windows and Mac, switch the same selection to a looping GIF or an MP4 with microphone and system audio.

![Liveshot editor with a selected area, an arrow and the Screenshot, GIF and Video controls](docs/capture-ui/editor.png)

The app interface is in Russian. The [English guide](docs/usage.md) pairs each instruction with the label you’ll see.

## Download

Open [GitHub Releases](https://github.com/Vlad1slav1vanov/liveshot/releases), including pre-releases. Choose **Portable** to run from an archive or **Installer** for a setup wizard. The ZIP names in v0.1.0 omit `-portable`. If no packages are listed yet, [build from source](#build-from-source).

| System | Portable | Installer |
|---|---|---|
| Windows x64 | `windows-x64-portable.zip` | `windows-x64-installer.exe` |
| Windows 11 ARM64 | `windows-arm64.zip` | — |
| macOS 14+ · Apple Silicon | `macos-arm64-portable.zip` | `macos-arm64-installer.pkg` |
| macOS 14+ · Intel | `macos-x64-portable.zip` | `macos-x64-installer.pkg` |
| Linux x64 | `linux-x64.tar.gz` | — |
| Linux ARM64 | `linux-arm64.tar.gz` | — |

On Windows, check **Settings → System → About → System type** to choose your processor. The Windows ARM64 ZIP is available starting with the first release that lists it under **Portable**.

Compare the package’s SHA-256 with `SHA256SUMS.txt` from the same release and check its publisher signing status in the release notes. See [installation and first launch](docs/usage.md#install-or-run-from-a-zip) and [Linux requirements](docs/usage.md#screenshots-on-linux).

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

## See Liveshot in action

**Capture a region, draw on it and save a PNG** · Windows, macOS and Linux

![Liveshot selects a region of a project board, marks a row with the pen and confirms the PNG was saved](docs/capture-ui/demo-screenshot.gif)

**Record a region as a GIF** · Windows and macOS

![Liveshot switches the selected region to GIF, records changes on the board and plays a preview on the result card](docs/capture-ui/demo-gif-recording.gif)

**Record and open an MP4** · Windows and macOS

![Liveshot records a region with cursor highlighting, stops the recording and opens the saved MP4](docs/capture-ui/demo-video-recording.gif)

## Build from source

The [development guide](docs/development.md) walks you through cloning the repository, installing tools, running Liveshot locally, and building packages for one platform or all platforms from WSL.

## Contribute

[Report an issue](https://github.com/Vlad1slav1vanov/liveshot/issues) with your OS, processor, Liveshot version and steps to reproduce. On Linux include X11 or Wayland. Before opening a pull request, run the [checks](docs/releasing.md) and update both language versions for user-facing changes.

Liveshot’s own code uses the [MIT license](LICENSE). Dependencies and artwork retain their [third-party notices](THIRD_PARTY_NOTICES.md).
