use anyhow::{Result, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Area,
    Full,
    #[cfg(windows)]
    PickColor,
    #[cfg(any(windows, target_os = "macos"))]
    AreaEdit,
    #[cfg(any(windows, target_os = "macos"))]
    VideoArea,
    #[cfg(any(windows, target_os = "macos"))]
    Gif,
    #[cfg(any(windows, target_os = "macos"))]
    StopGif,
    #[cfg(any(windows, target_os = "macos"))]
    Video,
    #[cfg(any(windows, target_os = "macos"))]
    StopVideo,
    #[cfg(any(windows, target_os = "macos"))]
    ToggleAudio(super::AudioInput),
    #[cfg(any(windows, target_os = "macos"))]
    ToggleCursor,
    #[cfg(any(windows, target_os = "macos"))]
    ToggleHighlight,
    #[cfg(any(windows, target_os = "macos"))]
    ToggleClicks,
    #[cfg(any(windows, target_os = "macos"))]
    RetryClicks,
    #[cfg(any(windows, target_os = "macos"))]
    ShowResult,
    Settings,
    Quit,
}

impl Command {
    pub fn parse(arg: &str) -> Result<Self> {
        match arg {
            "area" => Ok(Self::Area),
            "full" => Ok(Self::Full),
            "settings" => Ok(Self::Settings),
            _ => bail!("Unknown command {arg}. Use liveshot [area|full|settings]."),
        }
    }
}

#[test]
fn cli_accepts_only_the_public_commands() {
    for (argument, command) in [
        ("area", Command::Area),
        ("full", Command::Full),
        ("settings", Command::Settings),
    ] {
        assert_eq!(Command::parse(argument).unwrap(), command);
    }
    assert!(Command::parse("gif").is_err());
}
