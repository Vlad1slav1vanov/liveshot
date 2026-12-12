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
pub(crate) use windows::tray;
#[cfg(windows)]
pub(crate) type TrayIcon = Box<windows::TrayIcon>;

use crate::model::Command;

/// Native callbacks deliver tray events only. The application owns the event loop.
pub(crate) enum TrayEvent {
    #[cfg(any(windows, target_os = "macos"))]
    Action(Request),
    #[cfg(windows)]
    DisplaysChanged,
    #[cfg(target_os = "linux")]
    Menu(Command),
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) struct Request {
    pub command: Command,
    pub revision: u64,
    pub display: anyhow::Result<crate::capture::Monitor>,
}

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub label: String,
    pub action: Option<Command>,
    pub checked: Option<bool>,
    pub enabled: bool,
}

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct View {
    pub revision: u64,
    pub rows: Vec<Row>,
    pub title: String,
    pub recording: bool,
    pub active: bool,
}

#[cfg(target_os = "linux")]
const ITEMS: [(Command, &str, &str); 4] = [
    (Command::Area, "area", "Снять область"),
    (Command::Full, "full", "Снять весь экран"),
    (Command::Settings, "settings", "Настройки…"),
    (Command::Quit, "quit", "Выход"),
];
