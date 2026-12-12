use crate::{
    app::{
        Event,
        menu::{Request, State},
    },
    capture::RecordingDisplay,
    icons,
    model::Command,
};
use anyhow::{Context, Result, ensure};
use std::{
    cell::RefCell,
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
pub struct TrayIcon {
    window: HWND,
    state: RefCell<State>,
    light_icon: HICON,
    dark_icon: HICON,
    recording_icon: HICON,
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
            state: RefCell::default(),
            light_icon: null_mut(),
            dark_icon: null_mut(),
            recording_icon: null_mut(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            proxy,
        });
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
    pub fn copy_image(&self, image: &tiny_skia::Pixmap) -> Result<()> {
        crate::controls::clipboard::copy_image(self.window, image)
    }

    pub fn update(&self, state: &State) {
        self.state.replace(state.clone());
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.data());
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let state = self.state.borrow();
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CLICK,
            hIcon: if state.recording {
                self.recording_icon
            } else if system_uses_light_theme() {
                self.light_icon
            } else {
                self.dark_icon
            },
            ..Default::default()
        };
        let tooltip = if state.active {
            format!("Liveshot · {}", state.title)
        } else {
            "Liveshot".to_owned()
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

            // The shell runs its own message loop here. Keep no RefCell borrow
            // across TrackPopupMenu, and dispatch against the original revision.
            let state = self.state.borrow().clone();
            let display = RecordingDisplay::at_cursor();
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (index, row) in state.rows.iter().enumerate() {
                let mut flags = if row.label.is_empty() {
                    MF_SEPARATOR
                } else {
                    MF_STRING
                };
                if !row.enabled {
                    flags |= MF_GRAYED;
                }
                if row.checked == Some(true) {
                    flags |= MF_CHECKED;
                }
                let label: Vec<_> = row
                    .label
                    .replace('&', "&&")
                    .encode_utf16()
                    .chain([0])
                    .collect();
                if AppendMenuW(menu, flags, index + 1, label.as_ptr()) == 0 {
                    DestroyMenu(menu);
                    return;
                }
            }
            SetForegroundWindow(self.window);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.window,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.window, WM_NULL, 0, 0);
            if id > 0
                && let Some(row) = state.rows.get(id as usize - 1)
                && row.enabled
                && let Some(command) = row.action
            {
                let _ = self.proxy.send_event(Event::MenuAction(Request {
                    command,
                    revision: state.revision,
                    display,
                }));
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
            WM_LBUTTONUP => {
                let (active, revision) = {
                    let state = tray.state.borrow();
                    (state.active, state.revision)
                };
                if active {
                    tray.show_menu()
                } else {
                    let _ = tray.proxy.send_event(Event::MenuAction(Request {
                        command: Command::Area,
                        revision,
                        display: RecordingDisplay::at_cursor(),
                    }));
                }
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

            for icon in [self.light_icon, self.dark_icon, self.recording_icon] {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
    }
}
