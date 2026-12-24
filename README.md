# Liveshot

**English** · [Русский](README.ru.md) &nbsp; / &nbsp; [Downloads](https://github.com/Vlad1slav1vanov/liveshot/releases) · [User guide](docs/usage.md) · [Development](docs/development.md) · [MIT](LICENSE)

Capture a screen or a selection and mark it up with arrows, rectangles, freehand strokes and text. On Windows and Mac, switch the same selection to a looping GIF or an MP4 with microphone and system audio.

![Liveshot editor with a selected area, an arrow and the Screenshot, GIF and Video controls](docs/capture-ui/editor.png)

The app interface is in Russian. The [English guide](docs/usage.md) pairs each instruction with the label you’ll see.

## Download

Open [GitHub Releases](https://github.com/Vlad1slav1vanov/liveshot/releases), including pre-releases. Choose **Portable** for an archive or **Installer** for a Mac disk image. The ZIP names in v0.1.0 omit `-portable`. If no packages are listed yet, [build from source](#build-from-source).

| System | Portable | Installer |
|---|---|---|
| Windows x64 | `windows-x64-portable.zip` | — |
| Windows 11 ARM64 | `windows-arm64.zip` | — |
| macOS 14+ · Apple Silicon | `macos-arm64-portable.zip` | `macos-arm64-installer.dmg` |
| macOS 14+ · Intel | `macos-x64-portable.zip` | `macos-x64-installer.dmg` |
| Linux x64 | `linux-x64.tar.gz` | — |
| Linux ARM64 | `linux-arm64.tar.gz` | — |

Compare the package’s SHA-256 with `SHA256SUMS.txt` from the same release and check its publisher signing status in the release notes. See [installation and first launch](docs/usage.md#install-or-run-from-a-zip) and [Linux requirements](docs/usage.md#screenshots-on-linux).

**On Windows**, check **Settings → System → About → System type**. If you used the setup wizard in an earlier release, [switch to Windows Portable](docs/usage.md#switch-to-windows-portable). For a fresh start, extract the ZIP for your processor to a permanent folder and open `liveshot.exe`.

**On Mac**, open the DMG (for v0.2.0, extract the Portable ZIP), drag `Liveshot.app` to **Applications** and eject the image if mounted. Open the copy in Applications. Gatekeeper may flag ad hoc builds because they lack Developer ID and Apple notarization. See [first launch on macOS](docs/usage.md#first-launch-on-macos) for confirmation and screen recording permissions.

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

The [development guide](docs/development.md) walks you through cloning the repository, installing tools, running Liveshot locally, and building packages for one platform or all platforms from WSL.

## Contribute

[Report an issue](https://github.com/Vlad1slav1vanov/liveshot/issues) with your OS, processor, Liveshot version and steps to reproduce. On Linux include X11 or Wayland. Before opening a pull request, run the [checks](docs/releasing.md) and update both language versions for user-facing changes.

Liveshot’s own code uses the [MIT license](LICENSE). Dependencies and artwork retain their [third-party notices](THIRD_PARTY_NOTICES.md).
