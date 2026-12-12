use anyhow::{Context, Result};
use std::io;
use tiny_skia::IntRect;
use windows_sys::Win32::{
    Foundation::{HWND, SetLastError},
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SW_HIDE, SW_SHOWNOACTIVATE,
        SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW, ShowWindow,
        WDA_EXCLUDEFROMCAPTURE, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    platform::windows::{CornerPreference, WindowAttributesExtWindows},
    window::{Window, WindowAttributes},
};

pub(super) fn attributes(
    attrs: WindowAttributes,
    bounds: IntRect,
    _scale: f64,
) -> WindowAttributes {
    attrs
        .with_class_name("Liveshot.RecordingOverlay")
        .with_position(PhysicalPosition::new(bounds.x(), bounds.y()))
        .with_inner_size(PhysicalSize::new(bounds.width(), bounds.height()))
        .with_min_inner_size(PhysicalSize::new(1, 1))
        .with_skip_taskbar(true)
        .with_content_protected(true)
        .with_undecorated_shadow(false)
        .with_drag_and_drop(false)
        .with_corner_preference(CornerPreference::DoNotRound)
}

pub(super) struct Handle(HWND);

impl Handle {
    pub(super) fn new(window: &Window, interactive: bool) -> Result<Self> {
        let hwnd =
            crate::window::surface::hwnd(window).context("Окно управления записью недоступно")?;
        // The window is hidden and belongs to the event thread throughout setup.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let tool_style = (style & !(WS_EX_APPWINDOW as isize))
                | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
            SetLastError(0);
            if SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool_style) == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(0) {
                    return Err(error).context("Не удалось настроить фокус панели записи");
                }
            }
            // Winit uses a layered transparent style for windows that pass mouse input through.
            if !interactive
                && style & WS_EX_LAYERED as isize != 0
                && SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0
            {
                return Err(io::Error::last_os_error())
                    .context("Не удалось показать рамку записи поверх рабочего стола");
            }
            if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
                return Err(io::Error::last_os_error())
                    .context("Не удалось исключить окно управления из записи");
            }
        }
        Ok(Self(hwnd))
    }

    pub(super) fn show(&self, visible: bool) {
        // The owning Widget keeps the HWND alive.
        unsafe { ShowWindow(self.0, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
    }
}
