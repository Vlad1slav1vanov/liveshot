# Liveshot user guide

[Русский](usage.ru.md) · [Project home](../README.md)

Liveshot’s controls are in Russian. The labels in parentheses below match the app. For Linux, see [Screenshots on Linux](#screenshots-on-linux). The following sections cover Windows and macOS.

## Before you start

Download the package and `SHA256SUMS.txt` from the same [release](https://github.com/Vlad1slav1vanov/liveshot/releases). Compare the full hash next to your filename with the output of `Get-FileHash -Algorithm SHA256 <file>` in PowerShell, `shasum -a 256 <file>` on Mac or `sha256sum <file>` on Linux. Replace `<file>` with the path to the downloaded package. Stop if the values differ.

Check the signing status for your download in the release notes. On Mac, see [first launch on macOS](#first-launch-on-macos). For an unsigned Windows EXE, [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) may show a warning or block it under your device policy. Allow desktop microphone access if recording your voice. Windows N needs the Media Feature Pack for MP4.

## Install or run from a ZIP

On Windows, open **Settings → System → About** and check **System type**. Choose the files for your processor.

- **Windows x64.** Run the `windows-x64-installer.exe` wizard and open Liveshot from Start. To run without installing, extract `windows-x64-portable.zip` and open `liveshot.exe`. To uninstall, close Liveshot and go to Settings → Apps → Installed apps → Liveshot → Uninstall.
- **Windows 11 ARM64.** Choose a release that lists `windows-arm64.zip` under **Portable**. Extract the ZIP and open `liveshot.exe`.

Version 0.1.0 uses ZIP names without `-portable`. To update or switch from a ZIP on Windows x64, finish any capture, quit Liveshot and run the new installer. Your settings and saved captures carry over. If Windows start at login still points to an extracted copy, open the installed copy and choose Update (Обновить) under Settings → General → Start at login.

### First launch on macOS

1. On macOS 14 or later, check **Apple menu → About This Mac**. Choose `macos-arm64-installer.dmg` for Apple silicon or `macos-x64-installer.dmg` for Intel. For Portable or **v0.2.0**, use `macos-arm64-portable.zip` or `macos-x64-portable.zip`, respectively. The v0.2.0 PKG is unsigned.
2. [Verify the download](#before-you-start). Open the DMG in Finder or extract the ZIP. If updating from a ZIP, PKG or DMG, finish any recording and quit Liveshot from the menu bar (Выход).
3. Drag `Liveshot.app` to **Applications**. Choose **Replace** if updating. Your settings, screenshots and recordings carry over. Eject the disk image if mounted, then open Liveshot from Applications.

Ad hoc builds are signed locally without Developer ID or Apple notarization. Gatekeeper may block the first launch. **Stop** if the checksum differs, macOS reports damage or malware, or your administrator blocks the app.

If macOS cannot verify the developer, proceed only if you trust the source and verified the download. Dismiss the warning, then go to **System Settings → Privacy & Security**. Click **Open Anyway** next to Liveshot and confirm. This [creates an exception for Liveshot](https://support.apple.com/en-us/guide/mac-help/mh40616/mac). The button is available for about an hour after the attempt.

Look for Liveshot in the menu bar. In **Privacy & Security**, separately allow screen and system audio recording for capture and microphone access for voice. Restart Liveshot if prompted. macOS may ask again after an update.

### Pin Liveshot to the taskbar

The Windows x64 wizard adds Liveshot to Start. Under **Select Additional Tasks**, you can add a desktop shortcut or start Liveshot in the background when you sign in. The final page lets you launch Liveshot right away.

To keep Liveshot on the taskbar, search for it in Start, right-click the result, and choose **Pin to taskbar**. If Windows has disabled startup or the Startup shortcut still points to a copy from a ZIP, open **Настройки → Общие → Автозапуск** in the installed app and follow its status message.

## Quick start

Look for a black cat in a white frame on a turquoise background. A red dot appears with the first recorded frame and disappears when saving begins.

On Windows, left-click the tray icon to select an area or right-click for the menu. While recording, either click opens the recording controls. Check the hidden icons if you cannot see the cat. On Mac, use the menu bar icon. Closing settings leaves Liveshot running. Choose Quit (Выход) to stop it.

[See the editor, settings and recording controls](verification.md#виды-интерфейса)

| Action | Windows | macOS |
|---|---|---|
| Capture area (Снять область) | Ctrl + Alt + A | ⇧⌘A |
| Capture full screen (Снять весь экран) | Ctrl + Alt + F | ⇧⌘F |
| Select an area for GIF or stop GIF | Ctrl + Alt + G | ⇧⌘G |
| Select an area for MP4 (Записать область) | Unassigned | Unassigned |
| Record a monitor or stop any MP4 | Ctrl + Alt + R | ⇧⌘R |
| Color picker (Пипетка) | Ctrl + Alt + C | Unavailable |
| Copy selection | Ctrl + C | ⌘C |
| Save selection | Ctrl + S | ⌘S |
| Undo | Ctrl + Z | ⌘Z |
| Cancel input or close a panel or editor | Esc | Esc |

These are the defaults. The menu shows current assignments. A shortcut targets the monitor under the pointer. On Mac, a menu command uses the screen containing the menu. Allow screen and system audio recording in macOS Privacy & Security. To record your voice, also grant microphone access.

## Select once for a screenshot, GIF or video

1. Choose Capture area (Снять область) and drag a rectangle. On Windows and macOS, you can start anywhere, including at the top of the screen. The size is in original pixels. Drag any of the eight handles to resize, or select Move (Переместить) to reposition it.
2. Once you finish selecting, the editor shows Screenshot (Снимок), GIF and Video (Видео) beside the selection. The active mode is bold on a filled background. Its actions appear below the buttons, or above them when space is tight. The buttons stay in place when you switch modes.
3. For a screenshot, choose Copy (Копировать) or Save (Сохранить) to pick a PNG filename. Cancelling the dialog keeps your edits.
4. To record that area, select GIF and the red circle, or Video and Start recording (Начать запись). In Video you can toggle microphone and system audio separately. A crossed-out icon means off. Use the cross, Cancel (Отмена) or Esc to cancel. Switching back to Screenshot before starting restores your annotations and undo history. Annotations stay out of recordings.

When you start in GIF or Video, the mode buttons appear before you select an area. Switching to Screenshot at this point hides them. To return to recording, select an area or press Esc and start again with the recording command.

**Annotate.** Choose the arrow, rectangle, pen or text tool. Click it again to deselect. Hold Shift while drawing with the pen to make a straight line. Press Enter to finish a caption. The color square opens a palette, gradient and HEX field such as `#2D7FF9`. Widths of 2, 3, 5 or 8 pixels apply to subsequent strokes.

**Use the keyboard.** Tab and Shift+Tab move between the canvas, tools, modes and actions. Use arrows, Enter and Space inside a group. Enter on an empty canvas selects the entire screen. Arrow keys move a finished selection one pixel. Hold Shift to move the right or bottom edge, or Alt (Option on Mac) for left or top. Keyboard adjustment cancels the automatic action for that selection.

## Settings (Настройки)

Changes take effect immediately. If saving fails, the previous value stays active and the row shows the reason.

**General (Общие).** Area capture opens the editor by default. Full screen saves a PNG. Set each to Open editor (Открыть редактор), Copy (Копировать) or Save (Сохранить).

If you set area capture to Copy or Save, choosing Capture area (Снять область) shows the action beside the pointer. The hint disappears when you press the mouse button. Liveshot copies or saves the selection when you release it. To edit once, choose Capture and annotate area (Снять и разметить область). The hint says “Select an area” (Выберите область) and the editor opens after selection. If copying or saving fails, retry from the editor.

The default folder is `Liveshot` under Pictures, typically `%USERPROFILE%\Pictures\Liveshot` or `~/Pictures/Liveshot`. Click the path to see it, Change (Изменить…) to pick another folder or Open (Открыть) to browse it. Automatic saves use a free name. Copying alone creates no file. General also controls notifications, start at login and the system, light or dark theme.

**Recording (Запись).** Choose Microphone (Микрофон) and System sound (Системный звук) for the next MP4. Only system sound starts enabled. Countdown is off by default, with 3 and 5 second options. The border, timer and cursor are on by default.

Under GIF and video (GIF и видео), Highlight cursor (Подсвечивать курсор) adds a translucent yellow circle. Show clicks (Показывать клики) adds fading rings for primary and secondary clicks. Both start off and only affect recorded frames. Turning off Record cursor (Записывать курсор) suspends both effects and remembers your choices.

**Shortcuts (Сочетания клавиш).** Click a binding and press the desired keys. Manual input (Ввести вручную) accepts names such as `Ctrl+Shift+Y`. Enter confirms, Esc cancels and Reset (Сбросить) restores one default. If a shortcut conflicts, use the menu or reassign it. Existing bindings survive upgrades.

Choose Записать область to assign a separate shortcut for selecting an MP4 area. The shortcut is initially unassigned. Resetting that row releases its keys and makes it unassigned again.

### Start at login

Start at login (Автозапуск) is off by default. Turn it on in General to run in the background for your account. Signing in does not start capture.

- Windows uses a shortcut to the current EXE. After moving it or switching to the installed copy, launch the new copy and update the shortcut in settings. Check Apps → Startup in Windows if disabled. Turning off the setting removes Liveshot’s shortcut. A second launch contacts the running instance. Shortcuts and scripts can use `liveshot.exe area`, `liveshot.exe full` and `liveshot.exe settings`.
- On Mac, approve the app in System Settings → General → Login Items & Extensions. After moving it, launch it again and toggle the setting if necessary. Turning it off unregisters the app.

## Color picker on Windows

Press Ctrl+Alt+C or choose Color picker (Пипетка) to freeze all displays. The magnifier shows the pixel and its `#RRGGBB` value. Left-click to copy the code as text. Esc cancels. A conflicting shortcut can be changed in Settings → Shortcuts → Пипетка.

## Record and stop

Before recording a GIF or MP4, open the Liveshot menu from the Windows system tray or macOS menu bar. Under GIF and video (GIF и видео), check or clear Record cursor (Записывать курсор) next to the cursor effects. The menu and Settings → Recording share the same saved choice. Liveshot uses it when you confirm a recording.

| Output | Start | Stop without a shortcut |
|---|---|---|
| Silent looping GIF | Записать GIF, select an area, click the red circle | Square Stop button or Остановить GIF |
| Area MP4 | Choose Записать область or press its assigned shortcut, select an area, then click Начать запись | Стоп or Остановить видео |
| Monitor MP4 | Записать весь экран | Остановить видео |

During countdown, press Cancel, Esc or the shortcut for stopping that format. For either MP4 mode, use the monitor recording shortcut (Запись видео). The countdown adds no frames or audio. Cancellation restores the selection. You can stop during preparation. The timer starts on the first frame. If starting fails, address the reported issue and retry with the same area.

The timer and Stop normally sit outside the area or on another display. If necessary, GIF controls can sit inside the area and stay out of the recording. For full-screen MP4 on one monitor, stop via the menu or shortcut. On Mac the menu bar shows the format and optional timer. On Windows hover over the tray icon. System menus can appear in full-screen video, so use the shortcut for a clean ending. Quit waits for recording to finish.

**Change effects while recording.** Turn on Show clicks in the menu halfway through a GIF. Rings appear from the next frame and earlier frames stay unchanged. The setting carries over to MP4 and survives a restart. You can also use settings on a free second monitor. If the OS blocks mouse events, restore access and choose Retry (Повторить подключение) in the menu. The recording continues.

For an area MP4, confirm the selection in Video mode and set Highlight cursor (Подсвечивать курсор) next to the audio options. The choice applies from the first frame when the pointer is inside the area, and the menu and settings show the saved choice. The Record area menu item and its assigned shortcut open the same mode.

While recording the area, use the highlight button next to the timer. The button stays on the panel when the timer is hidden. If there is no room for the panel outside the capture area, use the system menu. The effect changes from the next frame, and with cursor recording off, the choice is saved for future recordings.

To make your voice easier to hear over music, open Settings → Recording → Audio for the next video (Звук следующего видео). Use the minus and plus buttons to set microphone and system audio levels independently from 10% to 100%. Microphone cleanup (Очистка микрофона) is on by default and reduces low-frequency breath noise and background noise between phrases. Turn it off to record the original microphone sound at the chosen level. Levels and cleanup are fixed before the countdown.

The panel shows the current MP4 audio sources. Changing audio sources or cursor visibility in Settings during capture affects the next recording. MP4 uses H.264 at a target 30 fps. Enabled sources share one AAC track. With both off, the file has video only. Windows N needs the Media Feature Pack. If Windows cannot capture MP4 without the pointer, turn on Record cursor and retry. This setting does not hide the desktop pointer.

## Find the result

The result card shows the name, dimensions and recording duration where applicable. Choose Open (Открыть), Open folder (Открыть папку) or Copy (Копировать) for PNG. Copy-only actions show a brief confirmation. Close (Закрыть) keeps the saved file.

A regular card disappears after five idle seconds. Hover to keep it open or choose Show result (Показать результат) in the menu, then use Tab, Shift+Tab, Enter or Esc. A new capture dismisses the previous card. Saved fragment (Сохранён фрагмент) means part of an interrupted recording is available. Errors and warnings remain enabled when notifications are off.

## Screenshots on Linux

Use the x64 or ARM64 tarball for your system. The build baseline is Debian 12 with glibc. Extract it, open the extracted directory and run `./bin/liveshot settings`. For the application menu, install the archive’s `bin` and `share` trees under `~/.local` and include `~/.local/bin` in your desktop session’s PATH. The launcher runs `liveshot settings`.

Use a graphical session with D-Bus, fontconfig, a font with Cyrillic glyphs (e.g. DejaVu Sans), the X11 or Wayland client libraries and a desktop portal with a file chooser. Tray visibility depends on the desktop’s StatusNotifier support. From the extracted directory you can also run `./bin/liveshot area` or `./bin/liveshot full`. Choose a save folder in settings if Pictures is unavailable.

- **X11.** Use Ctrl+Alt+A for an area or Ctrl+Alt+F for a full screenshot. Drag a rectangle, select the arrow, rectangle, pen or text tool, then choose Save (Сохранить) to export a PNG.
- **Wayland.** Install `xdg-desktop-portal` and a backend for your desktop. Approve capture when prompted. If access is required, request it using the capture button in settings. The Screenshot portal can supply an already selected area. When selecting a monitor through ScreenCast, Liveshot uses PipeWire and GStreamer with `gst-launch-1.0`, `pipewiresrc`, `videoconvert` and `pngenc`. On Debian these come from `gstreamer1.0-tools`, `gstreamer1.0-pipewire`, `gstreamer1.0-plugins-base` and `gstreamer1.0-plugins-good`. Shortcut availability and assignments depend on the GlobalShortcuts portal.

The Linux menu offers screenshots, settings and quit. GIF, MP4, clipboard image export and the color picker are unavailable.

## Build and verification

Follow the [development guide](development.md) to run Liveshot from source or build packages. Read the [Windows](windows-verification.md) and [macOS and Linux](verification.md) reports in Russian for results by revision.
