mod hotkeys;
mod tray;

pub(crate) use hotkeys::{BindingConflict, NativeKeys};
pub(crate) use tray::{TrayIcon, tray};
#[cfg(windows)]
pub(crate) mod clipboard;
#[cfg(target_os = "macos")]
#[path = "pasteboard.rs"]
pub(crate) mod clipboard;
