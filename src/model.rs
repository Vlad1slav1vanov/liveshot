use anyhow::{Result, bail};
use tiny_skia::{IntRect, Pixmap};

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
    ToggleAudio(crate::settings::AudioInput),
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

pub enum Display {
    #[cfg(windows)]
    Windows(crate::capture::RecordingDisplay),
    #[cfg(not(target_os = "macos"))]
    Origin(i32, i32),
    #[cfg(target_os = "macos")]
    Mac(u32),
}

pub struct Capture {
    pub pixels: Pixmap,
    pub display: Option<Display>,
    pub selected: bool,
}

pub(crate) fn rgb_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

pub fn selection(a: Point, b: Point, width: u32, height: u32) -> Option<IntRect> {
    let edge = |n: f32, limit: u32| n.round().clamp(0., limit as f32) as i32;
    let (ax, bx) = (edge(a.x, width), edge(b.x, width));
    let (ay, by) = (edge(a.y, height), edge(b.y, height));
    IntRect::from_ltrb(ax.min(bx), ay.min(by), ax.max(bx), ay.max(by))
}
