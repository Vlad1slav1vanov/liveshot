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
    #[cfg(windows)]
    pub picker: String,
    #[cfg(any(windows, target_os = "macos", test))]
    pub video: String,
    #[cfg(any(windows, target_os = "macos", test))]
    pub audio: AudioSources,
}

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSources {
    pub microphone: bool,
    pub system: bool,
}

#[cfg(any(windows, target_os = "macos"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioInput {
    Microphone,
    System,
}

#[cfg(any(windows, target_os = "macos"))]
impl AudioSources {
    pub fn enabled(self, input: AudioInput) -> bool {
        match input {
            AudioInput::Microphone => self.microphone,
            AudioInput::System => self.system,
        }
    }
}

#[cfg(any(windows, target_os = "macos", test))]
impl Default for AudioSources {
    fn default() -> Self {
        Self {
            microphone: false,
            system: true,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Shortcut {
    Area,
    Full,
    #[cfg(windows)]
    Gif,
    #[cfg(any(windows, target_os = "macos"))]
    Video,
    #[cfg(windows)]
    Picker,
}

// Register existing assignments first when migrating an older profile.
pub(crate) const SHORTCUTS: &[Shortcut] = &[
    Shortcut::Area,
    Shortcut::Full,
    #[cfg(windows)]
    Shortcut::Gif,
    #[cfg(any(windows, target_os = "macos"))]
    Shortcut::Video,
    #[cfg(windows)]
    Shortcut::Picker,
];
pub(crate) const SHORTCUT_COUNT: usize = SHORTCUTS.len();

impl Shortcut {
    pub(crate) fn command(self) -> Command {
        match self {
            Self::Area => Command::Area,
            Self::Full => Command::Full,
            #[cfg(windows)]
            Self::Gif => Command::Gif,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => Command::Video,
            #[cfg(windows)]
            Self::Picker => Command::PickColor,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Area => "Область",
            Self::Full => "Весь экран",
            #[cfg(windows)]
            Self::Gif => "Запись GIF",
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => "Запись экрана",
            #[cfg(windows)]
            Self::Picker => "Пипетка",
        }
    }

    pub(crate) fn binding(self, settings: &Settings) -> &str {
        match self {
            Self::Area => &settings.area,
            Self::Full => &settings.full,
            #[cfg(windows)]
            Self::Gif => &settings.gif,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => &settings.video,
            #[cfg(windows)]
            Self::Picker => &settings.picker,
        }
    }

    pub(crate) fn set_binding(self, settings: &mut Settings, value: String) {
        let binding = match self {
            Self::Area => &mut settings.area,
            Self::Full => &mut settings.full,
            #[cfg(windows)]
            Self::Gif => &mut settings.gif,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => &mut settings.video,
            #[cfg(windows)]
            Self::Picker => &mut settings.picker,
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
            #[cfg(windows)]
            picker: "Control+Alt+KeyC".into(),
            #[cfg(any(windows, target_os = "macos", test))]
            video: format!("{modifier}+KeyR"),
            #[cfg(any(windows, target_os = "macos", test))]
            audio: AudioSources::default(),
        }
    }
}

impl Settings {
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn toggle_audio(&mut self, input: AudioInput, path: &Path) -> Result<()> {
        let mut next = self.clone();
        let value = match input {
            AudioInput::Microphone => &mut next.audio.microphone,
            AudioInput::System => &mut next.audio.system,
        };
        *value = !*value;
        next.write(path)
            .with_context(|| format!("Не удалось сохранить выбор звука в {}", path.display()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_profile_and_each_recording_mix_survive_reload() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{"directory":"C:/Clips","area":"Ctrl+Alt+F8","full":"Ctrl+Alt+F9"}"#,
        )
        .unwrap();
        let mut settings = Settings::load(&file).unwrap();
        assert_eq!(settings.directory.as_deref(), Some(Path::new("C:/Clips")));
        assert_eq!(
            (&*settings.area, &*settings.full),
            ("Ctrl+Alt+F8", "Ctrl+Alt+F9")
        );
        assert_eq!(
            settings.video,
            if cfg!(target_os = "macos") {
                "Command+Shift+KeyR"
            } else {
                "Control+Alt+KeyR"
            }
        );
        assert_eq!(
            settings.audio,
            AudioSources {
                microphone: false,
                system: true
            }
        );

        for microphone in [false, true] {
            for system in [false, true] {
                settings.audio = AudioSources { microphone, system };
                settings.write(&file).unwrap();
                assert_eq!(Settings::load(&file).unwrap().audio, settings.audio);
            }
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn failed_audio_preference_write_restores_both_sources_and_running_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut profile = Settings::default();
        let running = profile.audio;
        profile.toggle_audio(AudioInput::Microphone, &path).unwrap();
        assert!(Settings::load(&path).unwrap().audio.microphone);
        assert!(
            profile
                .toggle_audio(AudioInput::System, dir.path())
                .is_err()
        );
        assert_eq!(profile.audio, Settings::load(&path).unwrap().audio);
        assert!(profile.audio.system && profile.audio.microphone);
        assert_eq!(running, AudioSources::default());
    }
}
