#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod capture;
#[cfg(any(windows, test))]
mod color_picker;
mod controls;
mod editor;
mod fonts;
mod icons;
mod instance;
mod model;
#[cfg(target_os = "linux")]
mod portals;
#[cfg(any(windows, target_os = "macos", test))]
mod recording;
#[cfg(any(windows, target_os = "macos", test))]
mod recording_stage;
mod settings;
mod storage;
#[cfg(any(windows, target_os = "macos"))]
mod video;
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
    if arg.as_deref() == Some("--background") {
        return app::run(None, true);
    }
    let initial = arg.as_deref().map(Command::parse).transpose()?;
    app::run(initial, false)
}

fn main() {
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
