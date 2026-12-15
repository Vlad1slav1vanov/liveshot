use super::{Settings, Theme};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
#[cfg(any(windows, target_os = "macos"))]
use {super::ShotAction, crate::model::AudioInput};

/// Only changes that can be committed atomically to the profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileChange {
    Notifications,
    Theme(Theme),
    #[cfg(any(windows, target_os = "macos"))]
    Audio(AudioInput),
    #[cfg(any(windows, target_os = "macos"))]
    MicCleanup,
    #[cfg(any(windows, target_os = "macos"))]
    Volume(AudioInput, bool),
    #[cfg(any(windows, target_os = "macos"))]
    Area(ShotAction),
    #[cfg(any(windows, target_os = "macos"))]
    Full(ShotAction),
    #[cfg(any(windows, target_os = "macos"))]
    Countdown(u8),
    #[cfg(any(windows, target_os = "macos"))]
    Timer,
    #[cfg(any(windows, target_os = "macos"))]
    Border,
    #[cfg(any(windows, target_os = "macos"))]
    Cursor,
    #[cfg(any(windows, target_os = "macos"))]
    HighlightCursor,
    #[cfg(any(windows, target_os = "macos"))]
    ShowClicks,
}

impl ProfileChange {
    pub(crate) fn apply(self, profile: &mut Settings) {
        match self {
            Self::Notifications => profile.notifications = !profile.notifications,
            Self::Theme(theme) => profile.theme = theme,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Audio(input) => {
                let value = match input {
                    AudioInput::Microphone => &mut profile.audio.microphone,
                    AudioInput::System => &mut profile.audio.system,
                };
                *value = !*value;
            }
            #[cfg(any(windows, target_os = "macos"))]
            Self::MicCleanup => profile.mic_cleanup = !profile.mic_cleanup,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Volume(input, increase) => {
                let value = match input {
                    AudioInput::Microphone => &mut profile.mic_volume,
                    AudioInput::System => &mut profile.system_volume,
                };
                *value = if increase {
                    value.saturating_add(10).min(100)
                } else {
                    value.saturating_sub(10).max(10)
                };
            }
            #[cfg(any(windows, target_os = "macos"))]
            Self::Area(action) => profile.area_action = action,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Full(action) => profile.full_action = action,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Countdown(seconds) => profile.countdown = seconds,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Timer => profile.show_timer = !profile.show_timer,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Border => profile.show_border = !profile.show_border,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Cursor => profile.show_cursor = !profile.show_cursor,
            #[cfg(any(windows, target_os = "macos"))]
            Self::HighlightCursor => profile.highlight_cursor = !profile.highlight_cursor,
            #[cfg(any(windows, target_os = "macos"))]
            Self::ShowClicks => profile.show_clicks = !profile.show_clicks,
        }
    }
}

impl Settings {
    pub(crate) fn update(&mut self, path: &Path, change: impl FnOnce(&mut Self)) -> Result<()> {
        let mut next = self.clone();
        change(&mut next);
        next.write(path)
            .with_context(|| format!("Не удалось сохранить настройки в {}", path.display()))?;
        *self = next;
        Ok(())
    }

    pub fn location() -> Result<PathBuf> {
        Ok(dirs::config_dir()
            .context("User settings folder is unavailable")?
            .join("liveshot/settings.json"))
    }

    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).context("Invalid Liveshot settings")?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Missing settings directory")?;
        std::fs::create_dir_all(dir)?;

        let mut f = NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(f.as_file_mut(), self)?;
        f.persist(path)?;
        Ok(())
    }

    pub fn folder(&self) -> Option<PathBuf> {
        self.directory
            .clone()
            .or_else(|| Self::default_folder(dirs::picture_dir().as_deref()))
    }

    fn default_folder(pictures: Option<&Path>) -> Option<PathBuf> {
        pictures.map(|path| path.join("Liveshot"))
    }

    pub fn destination(configured: Option<PathBuf>) -> Result<PathBuf> {
        Self::destination_with_default(configured, || {
            Self::default_folder(dirs::picture_dir().as_deref())
        })
    }

    pub(crate) fn save_dialog_folder(&self, pictures: Option<PathBuf>) -> Option<PathBuf> {
        let destination = Self::destination_with_default(self.directory.clone(), || {
            Self::default_folder(pictures.as_deref())
        });
        destination
            .ok()
            .filter(|path| path.is_dir())
            .or_else(|| pictures.filter(|path| path.is_dir()))
    }

    fn destination_with_default(
        configured: Option<PathBuf>,
        default_folder: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<PathBuf> {
        if let Some(dir) = configured {
            return Ok(dir);
        }

        let dir = default_folder().context("Выберите папку сохранения в настройках Liveshot")?;
        std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
        Ok(dir)
    }
}
