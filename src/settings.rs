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

    pub fn hotkeys(&self) -> [&str; 2] {
        [&self.area, &self.full]
    }
}
