mod hotkeys;
mod tray;

pub(crate) use hotkeys::{BindingConflict, NativeKeys};
#[cfg(windows)]
pub(crate) use tray::RecordingIndicator;
pub(crate) use tray::{TrayIcon, tray};
#[cfg(windows)]
pub(crate) mod clipboard;
