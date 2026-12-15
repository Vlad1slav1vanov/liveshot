#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod capture;
mod controls;
mod editor;
mod graphics;
mod instance;
mod model;
mod platform;
#[cfg(any(windows, target_os = "macos", test))]
mod recording;
mod settings;
mod storage;
mod window;

use anyhow::{Result, bail};
use model::Command;

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let arg = args.next();

    if args.next().is_some() {
        bail!("Usage: liveshot [area|full|settings]");
    }

    if matches!(arg.as_deref(), Some("--help" | "-h")) {
        println!("Usage: liveshot [area|full|settings]");
        return Ok(());
    }

    #[cfg(windows)]
    match arg.as_deref() {
        Some("--background") => return app::run(None, true),
        Some("--remove-installed-autostart") => {
            return platform::startup::remove_installed_autostart();
        }
        _ => {}
    }
    let initial = arg.as_deref().map(Command::parse).transpose()?;
    app::run(initial, false)
}

fn main() {
    #[cfg(windows)]
    if let Some(code) = platform::startup::installer_shortcut_command() {
        std::process::exit(code);
    }

    if let Err(e) = run() {
        eprintln!("Liveshot: {e:#}");
        #[cfg(target_os = "windows")]
        rfd::MessageDialog::new()
            .set_title("Liveshot")
            .set_description(format!("{e:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }
}
