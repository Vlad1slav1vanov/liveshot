use super::Sink;
use crate::controls::TrayIcon;
use std::{
    mem::size_of,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::POINT,
    System::SystemInformation::GetTickCount,
    UI::{
        Input::{
            GetRegisteredRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices,
        },
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetMessagePos, GetMessageTime, GetPhysicalCursorPos, GetWindowLongPtrW,
            GetWindowThreadProcessId, WS_EX_TRANSPARENT, WindowFromPoint,
        },
    },
};

pub(super) fn pointer() -> Option<(f64, f64)> {
    let mut p = POINT::default();
    (unsafe { GetPhysicalCursorPos(&mut p) } != 0).then(|| (f64::from(p.x), f64::from(p.y)))
}

// Winit has already registered a mouse and keyboard on its message window.
// Keep that single receiver, changing only mouse delivery while recording.
fn registration() -> Option<RAWINPUTDEVICE> {
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    let mut count = 0;
    if unsafe { GetRegisteredRawInputDevices(null_mut(), &mut count, size) } != 0 || count == 0 {
        return None;
    }
    let mut devices = vec![RAWINPUTDEVICE::default(); count as usize];
    let read = unsafe { GetRegisteredRawInputDevices(devices.as_mut_ptr(), &mut count, size) };
    devices.get(..read as usize)?.iter().copied().find(|r| {
        // HID_USAGE_PAGE_GENERIC, HID_USAGE_GENERIC_MOUSE
        r.usUsagePage == 1 && r.usUsage == 2 && !r.hwndTarget.is_null()
    })
}

fn register(device: &RAWINPUTDEVICE) -> bool {
    unsafe { RegisterRawInputDevices(device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

pub(super) struct Monitor {
    previous: RAWINPUTDEVICE,
    sink: Sink,
}

impl Monitor {
    pub(super) fn open(sink: Sink) -> Option<Self> {
        let previous = registration()?;
        let active = RAWINPUTDEVICE {
            dwFlags: previous.dwFlags | RIDEV_INPUTSINK,
            ..previous
        };
        register(&active).then(|| Self { previous, sink })
    }

    pub(super) fn available(&self) -> bool {
        registration().is_some_and(|r| {
            r.hwndTarget == self.previous.hwndTarget
                && r.dwFlags == self.previous.dwFlags | RIDEV_INPUTSINK
        })
    }

    pub(super) fn pressed(&self, tray: Option<&TrayIcon>) {
        // Use the message position, not the cursor position at the next frame.
        // The process is per-monitor DPI aware. Both signed halves may be negative.
        let packed = unsafe { GetMessagePos() };
        let point = POINT {
            x: i32::from(packed as i16),
            y: i32::from((packed >> 16) as i16),
        };
        let time = unsafe { GetMessageTime() as u32 };
        let age = unsafe { GetTickCount().wrapping_sub(time) };
        if tray.is_some_and(|icon| icon.contains(point, time)) || own_control(point) {
            return;
        }
        if let Some(at) = Instant::now().checked_sub(Duration::from_millis(age.into())) {
            self.sink
                .pressed((f64::from(point.x), f64::from(point.y)), at);
        }
    }
}

fn own_control(point: POINT) -> bool {
    let mut pid = 0;
    unsafe {
        let window = WindowFromPoint(point);
        GetWindowThreadProcessId(window, &mut pid);
        pid == std::process::id()
            && GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TRANSPARENT as isize == 0
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // Do not overwrite another component's newer registration.
        if let Some(current) = registration()
            && (current.hwndTarget != self.previous.hwndTarget
                || current.dwFlags != self.previous.dwFlags | RIDEV_INPUTSINK)
        {
            return;
        }
        if !register(&self.previous) && !register(&self.previous) {
            eprintln!(
                "Не удалось восстановить регистрацию мыши. {}",
                std::io::Error::last_os_error()
            );
        }
    }
}
