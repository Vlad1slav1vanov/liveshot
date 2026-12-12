use anyhow::Result;
use winit::window::Window;
#[cfg(target_os = "macos")]
pub(super) fn position(window: &Window) -> Result<()> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    unsafe extern "C" {
        fn ls_position_card(view: *mut std::ffi::c_void);
    }
    if let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() {
        // AppKit owns this view. The window is alive and still hidden.
        unsafe { ls_position_card(handle.ns_view.as_ptr()) };
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn position(window: &Window) -> Result<()> {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        UI::WindowsAndMessaging::GetCursorPos,
    };
    use winit::{
        dpi::PhysicalPosition,
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
    };
    if let RawWindowHandle::Win32(raw) = window.window_handle()?.as_raw() {
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
        };
        // Older versions of the shell simply retain rectangular corners.
        unsafe {
            let preference = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                raw.hwnd.get() as *mut _,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_ref(&preference).cast(),
                std::mem::size_of_val(&preference) as u32,
            );
        }
    }
    let mut point = POINT::default();
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetCursorPos(&mut point);
        if GetMonitorInfoW(
            MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY),
            &mut monitor,
        ) != 0
        {
            let rect = monitor.rcWork;
            let size = window.outer_size();
            let margin = (16. * window.scale_factor()) as i32;
            window.set_outer_position(PhysicalPosition::new(
                (rect.right - size.width as i32 - margin).max(rect.left),
                (rect.bottom - size.height as i32 - margin).max(rect.top),
            ));
        }
    }
    Ok(())
}
