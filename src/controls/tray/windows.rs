use super::{Request, TrayEvent, View};
use crate::{capture::RecordingDisplay, graphics::icons, model::Command};
use anyhow::{Context, Result, bail, ensure};
use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const CLICK: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;

pub struct TrayIcon {
    window: HWND,
    state: RefCell<View>,
    menu_open: Cell<bool>,
    menu_closed: Cell<Option<u32>>,
    idle_icon: HICON,
    recording_icon: HICON,
    taskbar_created: u32,
    emit: Box<dyn Fn(TrayEvent)>,
}

// The subclass references the boxed state for the lifetime of the hidden HWND.
// Both the callback and its removal run on the event-loop thread.
pub fn tray(emit: impl Fn(TrayEvent) + 'static) -> Result<Box<TrayIcon>> {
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
            menu_open: Cell::new(false),
            menu_closed: Cell::new(None),
            idle_icon: null_mut(),
            recording_icon: null_mut(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            emit: Box::new(emit),
        });
        tray.idle_icon = load_icon(icons::APP)?;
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

impl TrayIcon {
    pub(crate) fn contains(&self, point: POINT, time: u32) -> bool {
        // A button event may be delivered after the modal menu has closed.
        if self.menu_open.get()
            || self
                .menu_closed
                .get()
                .is_some_and(|end| end.wrapping_sub(time) < 1000)
        {
            return true;
        }
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.window,
            uID: ICON_ID,
            ..Default::default()
        };
        let mut bounds = RECT::default();
        (unsafe { Shell_NotifyIconGetRect(&id, &mut bounds) } == 0)
            && (bounds.left..bounds.right).contains(&point.x)
            && (bounds.top..bounds.bottom).contains(&point.y)
    }

    pub fn copy_image(&self, image: &tiny_skia::Pixmap) -> Result<()> {
        crate::controls::clipboard::copy_image(self.window, image)
    }

    pub fn update(&self, state: &View) -> Result<()> {
        let previous = self.state.replace(state.clone());
        let mut data = self.data();
        if previous.recording == state.recording {
            data.uFlags = NIF_TIP;
        }
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) } == 0 {
            self.state.replace(previous);
            bail!("Не удалось обновить значок трея");
        }
        Ok(())
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let state = self.state.borrow();
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CLICK,
            hIcon: if state.recording {
                self.recording_icon
            } else {
                self.idle_icon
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
            let was_open = self.menu_open.replace(true);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.window,
                null(),
            );
            self.menu_open.set(was_open);
            self.menu_closed.set(Some(GetMessageTime() as u32));
            DestroyMenu(menu);
            PostMessageW(self.window, WM_NULL, 0, 0);
            if id > 0
                && let Some(row) = state.rows.get(id as usize - 1)
                && row.enabled
                && let Some(command) = row.action
            {
                (self.emit)(TrayEvent::Action(Request {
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
        (tray.emit)(TrayEvent::DisplaysChanged);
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
                    (tray.emit)(TrayEvent::Action(Request {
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

    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            RemoveWindowSubclass(self.window, Some(window_proc), 1);
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            DestroyWindow(self.window);

            for icon in [self.idle_icon, self.recording_icon] {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
    }
}
