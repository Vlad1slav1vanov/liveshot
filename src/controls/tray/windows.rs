use super::ITEMS;
use crate::app::Event;
use anyhow::{Result, ensure};
use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};
use winit::event_loop::EventLoopProxy;

const CLICK: u32 = WM_APP + 1;
pub struct TrayIcon {
    window: HWND,
    menu: HMENU,
    icon: HICON,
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
            icon: null_mut(),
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

        let mut bgra = super::icon_pixels();
        let mut mask = [0xffu8; 128];

        for (index, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel.swap(0, 2);
            if pixel[3] != 0 {
                mask[index / 8] &= !(0x80 >> (index % 8));
            }
        }

        tray.icon = CreateIcon(null_mut(), 32, 32, 1, 32, mask.as_ptr(), bgra.as_ptr());
        ensure!(!tray.icon.is_null(), "Не удалось создать значок трея");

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

impl TrayIcon {
    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CLICK,
            hIcon: self.icon,
            ..Default::default()
        };
        for (c, slot) in "Liveshot".encode_utf16().zip(&mut data.szTip) {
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

            if let Some((command, _, _)) = id.checked_sub(1).and_then(|i| ITEMS.get(i as usize)) {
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
    if msg == CLICK && matches!(lp as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
        tray.show_menu();
        return 0;
    }

    if tray.taskbar_created != 0 && msg == tray.taskbar_created {
        unsafe { Shell_NotifyIconW(NIM_ADD, &tray.data()) };
        return 0;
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
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}
