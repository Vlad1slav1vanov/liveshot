use std::{path::PathBuf, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Gif,
    Mp4,
}

/// Only published files reach the caller. Metadata survives preview failure.
#[derive(Debug)]
pub(crate) struct Saved {
    pub path: PathBuf,
    pub format: Format,
    pub size: (u32, u32),
    pub duration: Duration,
    pub interrupted: Option<String>,
    pub preview: Option<tiny_skia::Pixmap>,
}
