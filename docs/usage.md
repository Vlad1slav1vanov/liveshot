# Liveshot user guide

[Русский](usage.ru.md) · [Project home](../README.md)

Liveshot’s controls are in Russian. The labels in parentheses below match the app. For Linux, see [Screenshots on Linux](#screenshots-on-linux). The following sections cover Windows and macOS.

## Before you start

Download the package and `SHA256SUMS.txt` from the same [release](https://github.com/Vlad1slav1vanov/liveshot/releases). Compare the full hash next to your filename with the output of `Get-FileHash -Algorithm SHA256 <file>` in PowerShell, `shasum -a 256 <file>` on Mac or `sha256sum <file>` on Linux. Replace `<file>` with the path to the downloaded package. Stop if the values differ.

Check the signing status for your download in the release notes. On Mac, see [first launch on macOS](#first-launch-on-macos). For an unsigned Windows EXE, [SmartScreen](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) may show a warning or block it under your device policy. Allow desktop microphone access if recording your voice. Windows N needs the Media Feature Pack for MP4.

## Install or run from a ZIP

On Windows, check **Settings → System → About → System type** and choose the matching archive under **Portable**.

- **Windows x64** — `windows-x64-portable.zip`. Version 0.1.0 uses ZIP names without `-portable`.
- **Windows 11 ARM64** — `windows-arm64.zip`. Choose a release that lists this file.

If you previously used the x64 setup wizard, [follow the migration steps](#switch-to-windows-portable). For a fresh start, [verify the ZIP](#before-you-start), extract it to a permanent folder and open `liveshot.exe` there. Look for Liveshot in the system tray. Portable uses your existing Windows user profile and adds no Start menu or Installed apps entry.

**Desktop shortcut.** In Settings → General → Application (Настройки → Общие → Приложение), choose Create desktop shortcut (Создать ярлык на рабочем столе). The button creates `Liveshot.lnk` for the running copy. Pressing it again leaves the link intact. If the name is taken, check the existing file or shortcut target before renaming or removing it yourself. Retry after the name is free. [Start at login](#start-at-login) is a separate setting.

**Offline licenses.** Open `LICENSES.txt` beside the EXE. You can read the notices and access the bundled source archive in `ThirdPartyLicenses.zip` without a network connection. Liveshot runs without extracting this inner ZIP.

### Switch to Windows Portable

The x64 wizard shipped with earlier releases, including 0.2.0 and 0.2.1. Keep the installed copy intact until you have checked the new one.

1. Finish any capture and choose Quit (Выход) from the tray menu. Closing Settings leaves Liveshot running.
2. Extract the verified ZIP to **a different permanent folder**. The old uninstaller needs its own EXE. Open the new `liveshot.exe` and check your save folder, hotkeys, recording settings and previous captures.
3. If the installed copy starts at login, choose Update (Обновить) under **Настройки → Общие → Автозапуск** to switch startup to Portable. If Windows disabled startup, it stays disabled.
4. Quit Liveshot. To remove the old installation, use **Windows Settings → Apps → Installed apps → Liveshot → Uninstall**. Reopen Portable, check start at login and create your desktop shortcut. If you already removed the old copy, you can enable start at login directly.

**Update or move Portable.** Quit from the tray and replace only the files supplied in the ZIP. Keep the same EXE path so your shortcuts still work. When switching from an earlier ZIP with separate notices, extracting to an empty folder avoids leftover files. After a move, run the new EXE, check the target of the old desktop link, free its name and create the shortcut again. Update the startup link separately if needed.

**Remove Portable.** If this copy starts at login, turn that setting off. Quit, remove its desktop shortcut and delete only the files listed in its ZIP. Keep your settings, screenshots, recordings and any other files in the folder.

### First launch on macOS

1. On macOS 14 or later, check **Apple menu → About This Mac**. Choose `macos-arm64-installer.dmg` for Apple silicon or `macos-x64-installer.dmg` for Intel. For Portable or **v0.2.0**, use `macos-arm64-portable.zip` or `macos-x64-portable.zip`, respectively. The v0.2.0 PKG is unsigned.
2. [Verify the download](#before-you-start). Open the DMG in Finder or extract the ZIP. If updating from a ZIP, PKG or DMG, finish any recording and quit Liveshot from the menu bar (Выход).
3. Drag `Liveshot.app` to **Applications**. Choose **Replace** if updating. Your settings, screenshots and recordings carry over. Eject the disk image if mounted, then open Liveshot from Applications.

Ad hoc builds are signed locally without Developer ID or Apple notarization. Gatekeeper may block the first launch. **Stop** if the checksum differs, macOS reports damage or malware, or your administrator blocks the app.

If macOS cannot verify the developer, proceed only if you trust the source and verified the download. Dismiss the warning, then go to **System Settings → Privacy & Security**. Click **Open Anyway** next to Liveshot and confirm. This [creates an exception for Liveshot](https://support.apple.com/en-us/guide/mac-help/mh40616/mac). The button is available for about an hour after the attempt.

Look for Liveshot in the menu bar. In **Privacy & Security**, separately allow screen and system audio recording for capture and microphone access for voice. Restart Liveshot if prompted. macOS may ask again after an update.

### Pin Liveshot to the taskbar

Right-click `liveshot.exe` in the folder you intend to keep and choose **Pin to taskbar**. If needed, open **Show more options** first. For an older installation created by the wizard, right-click Liveshot in Start. After [switching to Portable](#switch-to-windows-portable), pin the new copy.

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

- Windows uses a separate Startup shortcut. If the EXE moved, quit the previous copy, launch the new one and choose Update (Обновить) in this row. If Windows disabled startup, check **Settings → Apps → Startup**. Turning off start at login removes the Startup link and leaves the desktop shortcut intact. A second launch contacts the running instance. Shortcuts and scripts can use `liveshot.exe area`, `liveshot.exe full` and `liveshot.exe settings`.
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
