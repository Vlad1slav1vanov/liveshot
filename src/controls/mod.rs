mod hotkeys;
mod tray;

pub(crate) use hotkeys::NativeKeys;
pub(crate) use tray::{TrayIcon, tray};
#[cfg(windows)]
pub(crate) mod clipboard;
