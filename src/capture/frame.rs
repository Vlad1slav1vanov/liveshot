use tiny_skia::Pixmap;
pub enum Display {
    #[cfg(windows)]
    Windows(super::RecordingDisplay),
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
