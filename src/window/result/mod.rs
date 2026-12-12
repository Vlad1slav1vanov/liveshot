mod input;
mod position;
mod view;
use super::WindowUi;
use crate::settings::Theme;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tiny_skia::Pixmap;

#[derive(Default)]
pub(crate) struct Thumbnails {
    pub(crate) frames: Vec<(Pixmap, Duration)>,
    pub(crate) duration: Option<Duration>,
    pub(crate) size: Option<(u32, u32)>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Kind {
    Png,
    Gif,
    Mp4,
    Clipboard,
}

pub(crate) struct Outcome {
    pub(crate) path: Option<PathBuf>,
    pub(crate) kind: Kind,
    pub(crate) warning: Option<String>,
    pub(crate) images: Thumbnails,
}

impl Outcome {
    pub(crate) fn title(&self) -> &'static str {
        match self.kind {
            _ if self.warning.is_some() => "Сохранён фрагмент",
            Kind::Png => "Снимок сохранён",
            Kind::Gif => "GIF сохранён",
            Kind::Mp4 => "Видео сохранено",
            Kind::Clipboard => "Снимок скопирован",
        }
    }

    pub(crate) fn details(&self) -> String {
        let mut text = match self.kind {
            Kind::Png => "PNG".to_string(),
            Kind::Gif => "GIF".to_string(),
            Kind::Mp4 => "MP4".to_string(),
            Kind::Clipboard => return "Изображение в буфере обмена".into(),
        };
        if let Some((w, h)) = self.images.size {
            text.push_str(&format!("   ·   {w} × {h}"));
        }
        if let Some(duration) = self.images.duration {
            let time = duration.as_secs();
            let hours = if time >= 3600 {
                format!("{:02}:", time / 3600)
            } else {
                String::new()
            };
            text.push_str(&format!(
                "   ·   {hours}{:02}:{:02}",
                time / 60 % 60,
                time % 60
            ));
        }
        text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Open,
    Folder,
    Copy,
    Close,
}
impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Открыть",
            Self::Folder => "Открыть папку",
            Self::Copy => "Копировать",
            Self::Close => "Закрыть",
        }
    }
}

pub(crate) struct Card {
    pub(crate) outcome: Outcome,
    pub(crate) ui: WindowUi,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) hover: bool,
    pub(crate) focus: bool,
    backwards: bool,
    highlighted: Option<Action>,
    pressed: Option<Action>,
    selected: Action,
    pub(crate) idle: Option<Instant>,
    pub(crate) message: Option<String>,
    pub(crate) frame: usize,
    pub(crate) advance: Option<Instant>,
}

impl Drop for Card {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.ui.window.set_visible(false);
    }
}
