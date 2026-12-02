#[cfg(not(windows))]
mod tray_icon;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub(crate) use tray_icon::{TrayIcon, tray};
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

fn icon_pixels() -> Vec<u8> {
    let mut rgba = vec![0; 32 * 32 * 4];
    for y in 4..28 {
        for x in 3..29 {
            let corner = !(11..=20).contains(&x) && !(11..=20).contains(&y);
            let edge = !(6..26).contains(&x) || !(7..25).contains(&y);
            let shutter = (x as i32 - 16).pow(2) + (y as i32 - 16).pow(2) <= 22;
            if corner && edge || shutter {
                let i = (y * 32 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[62, 171, 227, 255]);
            }
        }
    }
    rgba
}
