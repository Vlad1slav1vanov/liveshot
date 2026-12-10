#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{TrayIcon, tray};
#[cfg(target_os = "linux")]
mod tray_icon;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use tray_icon::{TrayIcon, tray};
#[cfg(windows)]
pub(crate) use windows::RecordingIndicator;
#[cfg(windows)]
pub(crate) use windows::tray;
#[cfg(windows)]
pub(crate) type TrayIcon = Box<windows::TrayIcon>;

use crate::model::Command;

const ITEMS: [(Command, &str, &str); 4] = [
    (Command::Area, "area", "Снять область"),
    (Command::Full, "full", "Снять весь экран"),
    (Command::Settings, "settings", "Настройки…"),
    (Command::Quit, "quit", "Выход"),
];
