mod frame;
pub use frame::{Capture, Display};
#[cfg(any(windows, test))]
pub(crate) mod picker;
use crate::model::Command;
use anyhow::Result;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::cursor_location as mac_cursor_location;
#[cfg(target_os = "macos")]
pub(crate) fn mac_display_at_cursor() -> Result<u32> {
    macos::display_at_cursor()
}
#[cfg(target_os = "macos")]
pub(crate) fn mac_cursor_on_display(
    id: u32,
    width: u32,
    height: u32,
) -> Option<crate::model::Point> {
    macos::cursor_on_display(id, width, height)
}
#[cfg(target_os = "linux")]
pub mod wayland;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub(crate) use x11::physical_cursor as x11_cursor;

#[cfg(windows)]
pub(crate) use windows::{PickerDesktop, capture_picker_desktop, physical_cursor};
#[cfg(target_os = "windows")]
pub use windows::{RecordingDisplay, RecordingRegion};

#[cfg(windows)]
pub(crate) type Monitor = RecordingDisplay;
#[cfg(target_os = "macos")]
pub(crate) type Monitor = u32;
#[cfg(target_os = "linux")]
pub(crate) type Monitor = ();

#[cfg(target_os = "linux")]
pub fn is_wayland() -> bool {
    match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("wayland") => true,
        Ok("x11") => false,
        _ => std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()),
    }
}

/// Resolve the monitor while the command is being handled. Only pixel copying
/// waits for dismissal of a settings window or tray menu.
pub fn prepare(
    el: &winit::event_loop::ActiveEventLoop,
    command: Command,
    source: Option<Result<Monitor>>,
) -> impl FnOnce() -> Result<Option<Capture>> + Send + 'static {
    #[cfg(target_os = "windows")]
    {
        let _ = (el, command);
        let monitor = source.unwrap_or_else(RecordingDisplay::at_cursor);
        move || monitor?.capture().map(Some)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = source;
        let portal = is_wayland();
        let size = if portal && command == Command::Full {
            let mut monitors = el.available_monitors();
            match (monitors.next(), monitors.next()) {
                (Some(monitor), None) => Some(monitor.size().into()),
                _ => None,
            }
        } else {
            None
        };

        move || {
            if portal {
                wayland::capture(command, size)
            } else {
                x11::capture().map(Some)
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (el, command);
        let id = source.unwrap_or_else(mac_display_at_cursor);
        move || macos::capture_display(id?).map(Some)
    }
}
