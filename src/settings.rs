use crate::model::Command;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub directory: Option<PathBuf>,
    pub area: String,
    pub full: String,
    #[cfg(windows)]
    pub gif: String,
}

#[derive(Clone, Copy)]
pub(crate) enum Shortcut {
    Area,
    Full,
    #[cfg(windows)]
    Gif,
}

// Register the existing screenshot assignments before the new GIF default.
pub(crate) const SHORTCUTS: &[Shortcut] = &[
    Shortcut::Area,
    Shortcut::Full,
    #[cfg(windows)]
    Shortcut::Gif,
];
pub(crate) const SHORTCUT_COUNT: usize = SHORTCUTS.len();

impl Shortcut {
    pub(crate) fn command(self) -> Command {
        match self {
            Self::Area => Command::Area,
            Self::Full => Command::Full,
            #[cfg(windows)]
            Self::Gif => Command::Gif,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Area => "Область",
            Self::Full => "Весь экран",
            #[cfg(windows)]
            Self::Gif => "Запись GIF",
        }
    }

    pub(crate) fn binding(self, settings: &Settings) -> &str {
        match self {
            Self::Area => &settings.area,
            Self::Full => &settings.full,
            #[cfg(windows)]
            Self::Gif => &settings.gif,
        }
    }

    pub(crate) fn set_binding(self, settings: &mut Settings, value: String) {
        let binding = match self {
            Self::Area => &mut settings.area,
            Self::Full => &mut settings.full,
            #[cfg(windows)]
            Self::Gif => &mut settings.gif,
        };
        *binding = value;
    }
}

impl Default for Settings {
    fn default() -> Self {
        let modifier = if cfg!(target_os = "macos") {
            "Command+Shift"
        } else {
            "Control+Alt"
        };

        Self {
            directory: None,
            area: format!("{modifier}+KeyA"),
            full: format!("{modifier}+KeyF"),
            #[cfg(windows)]
            gif: "Control+Alt+KeyG".into(),
        }
    }
}

impl Settings {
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
        self.directory.clone().or_else(Self::default_folder)
    }

    fn default_folder() -> Option<PathBuf> {
        dirs::picture_dir().map(|path| path.join("Liveshot"))
    }

    pub fn destination(configured: Option<PathBuf>) -> Result<PathBuf> {
        if let Some(dir) = configured {
            return Ok(dir);
        }

        let dir =
            Self::default_folder().context("Выберите папку для снимков в настройках Liveshot")?;
        std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
        Ok(dir)
    }
}
