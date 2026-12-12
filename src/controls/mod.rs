mod hotkeys;
pub(crate) mod tray;

pub(crate) use hotkeys::{BindingConflict, NativeKeys};
pub(crate) use tray::{TrayIcon, tray};
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod clipboard;
