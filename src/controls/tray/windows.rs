use super::ITEMS;
use crate::{app::Event, icons, model::Command};
use crate::{
    recording_stage::Stage,
    settings::{AudioInput, AudioSources},
    video::Target,
};
use anyhow::{Context, Result, ensure};
use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};
use winit::event_loop::EventLoopProxy;

const CLICK: u32 = WM_APP + 1;
const GIF_MENU_ID: u32 = ITEMS.len() as u32 + 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecordingIndicator {
    Idle,
    Recording,
    Saving,
}

const VIDEO_MENU_ID: u32 = GIF_MENU_ID + 1;
const MIC_MENU_ID: u32 = GIF_MENU_ID + 2;
const SYSTEM_MENU_ID: u32 = GIF_MENU_ID + 3;
const PICKER_MENU_ID: u32 = GIF_MENU_ID + 4;

pub struct TrayIcon {
    window: HWND,
    menu: HMENU,
    light_icon: HICON,
    dark_icon: HICON,
    recording_icon: HICON,
    indicator: Cell<RecordingIndicator>,
    video: Cell<Option<Stage>>,
    notification_folder: RefCell<Option<PathBuf>>,
    taskbar_created: u32,
    proxy: EventLoopProxy<Event>,
}

// The subclass references the boxed state for the lifetime of the hidden HWND.
// Both the callback and its removal run on the event-loop thread.
pub fn tray(proxy: EventLoopProxy<Event>) -> Result<Box<TrayIcon>> {
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Liveshot.Tray"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        ensure!(!window.is_null(), "Не удалось создать окно трея");

        let mut tray = Box::new(TrayIcon {
            window,
            menu: CreatePopupMenu(),
            light_icon: null_mut(),
            dark_icon: null_mut(),
            recording_icon: null_mut(),
            indicator: Cell::new(RecordingIndicator::Idle),
            video: Cell::new(None),
            notification_folder: RefCell::default(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            proxy,
        });
        ensure!(!tray.menu.is_null(), "Не удалось создать меню трея");

        for (index, (_, _, label)) in ITEMS.iter().enumerate() {
            let label: Vec<_> = label.encode_utf16().chain([0]).collect();
            if AppendMenuW(tray.menu, MF_STRING, index + 1, label.as_ptr()) == 0 {
                return Err(io::Error::last_os_error().into());
            }
        }
        if InsertMenuW(
            tray.menu,
            2,
            MF_BYPOSITION | MF_STRING,
            GIF_MENU_ID as usize,
            w!("Записать GIF"),
        ) == 0
        {
            return Err(io::Error::last_os_error()).context("Не удалось добавить команду GIF");
        }

        for (position, id, label) in [
            (3, VIDEO_MENU_ID, w!("Записать весь экран")),
            (4, MIC_MENU_ID, w!("Микрофон")),
            (5, SYSTEM_MENU_ID, w!("Системный звук")),
            (6, PICKER_MENU_ID, w!("Пипетка")),
        ] {
            if InsertMenuW(
                tray.menu,
                position,
                MF_BYPOSITION | MF_STRING,
                id as usize,
                label,
            ) == 0
            {
                return Err(io::Error::last_os_error())
                    .context("Не удалось добавить команду в меню трея");
            }
        }

        tray.light_icon = load_icon(icons::TRAY_LIGHT)?;
        tray.dark_icon = load_icon(icons::TRAY_DARK)?;
        tray.recording_icon = load_icon(icons::TRAY_RECORDING)?;

        let state = std::ptr::from_ref(tray.as_ref()) as usize;
        ensure!(
            SetWindowSubclass(window, Some(window_proc), 1, state) != 0,
            "Не удалось подключить меню"
        );
        ensure!(
            Shell_NotifyIconW(NIM_ADD, &tray.data()) != 0,
            "Область уведомлений недоступна"
        );
        Ok(tray)
    }
}

fn load_icon(resource: u16) -> Result<HICON> {
    let icon = unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            resource as usize as *const u16,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
    };
    if icon.is_null() {
        return Err(io::Error::last_os_error()).context("Не удалось загрузить значок трея");
    }
    Ok(icon)
}

fn system_uses_light_theme() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            std::ptr::from_mut(&mut value).cast(),
            &mut size,
        )
    };
    result != ERROR_SUCCESS || value != 0
}

impl TrayIcon {
    pub fn notify_saved(&self, path: &Path, interrupted: Option<&str>) -> bool {
        let Some(folder) = path.parent() else {
            return false;
        };
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = if interrupted.is_some() {
            NIIF_WARNING
        } else {
            NIIF_INFO
        };
        let title = if interrupted.is_some() {
            "Фрагмент записи сохранён"
        } else {
            "Запись сохранена"
        };
        for (c, slot) in title.encode_utf16().zip(&mut data.szInfoTitle) {
            *slot = c;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let text = if let Some(reason) = interrupted {
            format!("Открыть папку · {name}\n{reason}")
        } else {
            format!("Открыть папку · {name}")
        };
        for (c, slot) in text
            .encode_utf16()
            .take(data.szInfo.len() - 1)
            .zip(&mut data.szInfo)
        {
            *slot = c;
        }
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
            return false;
        }
        self.notification_folder.replace(Some(folder.to_owned()));
        true
    }

    pub fn set_audio(&self, audio: AudioSources) {
        for (id, checked) in [
            (MIC_MENU_ID, audio.microphone),
            (SYSTEM_MENU_ID, audio.system),
        ] {
            unsafe {
                CheckMenuItem(
                    self.menu,
                    id,
                    MF_BYCOMMAND | if checked { MF_CHECKED } else { MF_UNCHECKED },
                );
            }
        }
    }

    pub fn set_video_stage(&self, stage: Option<&Stage>) {
        self.video.set(stage.copied());
        let label: Vec<_> = Stage::menu_label(stage).encode_utf16().chain([0]).collect();
        let flags = if matches!(stage, Some(Stage::Finishing { .. })) {
            MF_GRAYED
        } else {
            MF_ENABLED
        };
        unsafe {
            ModifyMenuW(
                self.menu,
                VIDEO_MENU_ID,
                MF_BYCOMMAND | MF_STRING | flags,
                VIDEO_MENU_ID as usize,
                label.as_ptr(),
            );
            EnableMenuItem(
                self.menu,
                GIF_MENU_ID,
                MF_BYCOMMAND
                    | if stage.is_some() {
                        MF_GRAYED
                    } else {
                        MF_ENABLED
                    },
            );
            Shell_NotifyIconW(NIM_MODIFY, &self.data());
        }
    }

    pub fn set_recording_indicator(&self, indicator: RecordingIndicator) {
        if self.indicator.replace(indicator) == indicator {
            return;
        }
        let (label, flags) = match indicator {
            RecordingIndicator::Idle => (w!("Записать GIF"), MF_ENABLED),
            RecordingIndicator::Recording => (w!("Остановить GIF"), MF_ENABLED),
            RecordingIndicator::Saving => (w!("Сохранение GIF…"), MF_GRAYED),
        };
        unsafe {
            EnableMenuItem(
                self.menu,
                VIDEO_MENU_ID,
                MF_BYCOMMAND
                    | if indicator == RecordingIndicator::Idle {
                        MF_ENABLED
                    } else {
                        MF_GRAYED
                    },
            );
            ModifyMenuW(
                self.menu,
                GIF_MENU_ID,
                MF_BYCOMMAND | MF_STRING | flags,
                GIF_MENU_ID as usize,
                label,
            );
            Shell_NotifyIconW(NIM_MODIFY, &self.data());
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let indicator = self.indicator.get();
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CLICK,
            hIcon: if indicator == RecordingIndicator::Recording
                || self.video.get() == Some(Stage::Capturing)
            {
                self.recording_icon
            } else if system_uses_light_theme() {
                self.light_icon
            } else {
                self.dark_icon
            },
            ..Default::default()
        };
        let tooltip = match indicator {
            RecordingIndicator::Idle => Stage::tooltip(self.video.get().as_ref()),
            RecordingIndicator::Recording => "Liveshot · Запись GIF",
            RecordingIndicator::Saving => "Liveshot · Сохранение GIF",
        };
        for (c, slot) in tooltip.encode_utf16().zip(&mut data.szTip) {
            *slot = c;
        }
        data
    }

    fn show_menu(&self) {
        unsafe {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor) == 0 {
                return;
            }

            let target = Target::at_cursor();
            let video = self.video.get();
            SetForegroundWindow(self.window);
            let indicator = self.indicator.get();
            let id = TrackPopupMenu(
                self.menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.window,
                null(),
            );
            PostMessageW(self.window, WM_NULL, 0, 0);

            if id == VIDEO_MENU_ID as i32 && self.video.get() == video {
                let event = if video.is_none() {
                    Event::VideoMenu(target)
                } else {
                    Event::Menu(Command::StopVideo)
                };
                let _ = self.proxy.send_event(event);
            } else if id == MIC_MENU_ID as i32 || id == SYSTEM_MENU_ID as i32 {
                let input = if id == MIC_MENU_ID as i32 {
                    AudioInput::Microphone
                } else {
                    AudioInput::System
                };
                let _ = self
                    .proxy
                    .send_event(Event::Menu(Command::ToggleAudio(input)));
            } else if id == PICKER_MENU_ID as i32 {
                let _ = self.proxy.send_event(Event::Menu(Command::PickColor));
            } else if id == GIF_MENU_ID as i32 {
                if self.indicator.get() != indicator {
                    return;
                }
                let command = match indicator {
                    RecordingIndicator::Idle => Command::Gif,
                    RecordingIndicator::Recording => Command::StopGif,
                    RecordingIndicator::Saving => return,
                };
                let _ = self.proxy.send_event(Event::Menu(command));
            } else if let Some((command, _, _)) =
                id.checked_sub(1).and_then(|i| ITEMS.get(i as usize))
            {
                let _ = self.proxy.send_event(Event::Menu(*command));
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    state: usize,
) -> LRESULT {
    let tray = unsafe { &*(state as *const TrayIcon) };
    if msg == WM_DISPLAYCHANGE {
        let _ = tray.proxy.send_event(Event::DisplaysChanged);
    }
    if msg == CLICK {
        match lp as u32 {
            NIN_BALLOONUSERCLICK => {
                if let Some(folder) = tray.notification_folder.take() {
                    let _ = tray.proxy.send_event(Event::OpenVideoFolder(folder));
                }
                return 0;
            }
            WM_LBUTTONUP => {
                let _ = tray.proxy.send_event(Event::Command(Command::Area));
                return 0;
            }
            WM_RBUTTONUP => {
                tray.show_menu();
                return 0;
            }
            _ => {}
        }
    }

    if tray.taskbar_created != 0 && msg == tray.taskbar_created {
        unsafe { Shell_NotifyIconW(NIM_ADD, &tray.data()) };
        return 0;
    }

    if matches!(msg, WM_SETTINGCHANGE | WM_THEMECHANGED) {
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &tray.data()) };
    }

    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            RemoveWindowSubclass(self.window, Some(window_proc), 1);
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            DestroyWindow(self.window);

            if !self.menu.is_null() {
                DestroyMenu(self.menu);
            }
            for icon in [self.light_icon, self.dark_icon, self.recording_icon] {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
    }
}
