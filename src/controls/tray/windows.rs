use super::ITEMS;
use crate::{app::Event, icons, model::Command};
use anyhow::{Context, Result, ensure};
use std::{
    cell::Cell,
    io,
    mem::size_of,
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

pub struct TrayIcon {
    window: HWND,
    menu: HMENU,
    light_icon: HICON,
    dark_icon: HICON,
    recording_icon: HICON,
    indicator: Cell<RecordingIndicator>,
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
            hIcon: if indicator == RecordingIndicator::Recording {
                self.recording_icon
            } else if system_uses_light_theme() {
                self.light_icon
            } else {
                self.dark_icon
            },
            ..Default::default()
        };
        let tooltip = match indicator {
            RecordingIndicator::Idle => "Liveshot",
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

            if id == GIF_MENU_ID as i32 {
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
    if msg == CLICK {
        match lp as u32 {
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
