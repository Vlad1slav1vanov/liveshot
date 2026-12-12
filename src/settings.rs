use crate::model::Command;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotAction {
    Edit,
    Copy,
    Save,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn dark(self, system: Option<winit::window::Theme>) -> bool {
        self == Self::Dark || self == Self::System && system == Some(winit::window::Theme::Dark)
    }
}

// Read each new preference in isolation. A newer build may have introduced
// another action or theme and the rest of that profile is still usable.
fn area_action<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ShotAction, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or(ShotAction::Edit))
}
fn full_action<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ShotAction, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or(ShotAction::Save))
}
fn theme<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Theme, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}
fn countdown<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(match serde_json::Value::deserialize(d)?.as_u64() {
        Some(n @ (3 | 5)) => n as u8,
        _ => 0,
    })
}
fn enabled<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_bool().unwrap_or(true))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub directory: Option<PathBuf>,
    #[serde(deserialize_with = "area_action")]
    pub area_action: ShotAction,
    #[serde(deserialize_with = "full_action")]
    pub full_action: ShotAction,
    #[serde(deserialize_with = "theme")]
    pub theme: Theme,
    #[serde(deserialize_with = "enabled")]
    pub notifications: bool,
    #[serde(deserialize_with = "countdown")]
    pub countdown: u8,
    #[serde(deserialize_with = "enabled")]
    pub show_cursor: bool,
    #[serde(deserialize_with = "enabled")]
    pub show_timer: bool,
    #[serde(deserialize_with = "enabled")]
    pub show_border: bool,
    pub area: String,
    pub full: String,
    #[cfg(any(windows, target_os = "macos"))]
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Shortcut {
    Area,
    Full,
    #[cfg(any(windows, target_os = "macos"))]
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
    #[cfg(target_os = "macos")]
    Shortcut::Gif,
];
pub(crate) const SHORTCUT_COUNT: usize = SHORTCUTS.len();

impl Shortcut {
    pub(crate) fn command(self) -> Command {
        match self {
            Self::Area => Command::Area,
            Self::Full => Command::Full,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Gif => Command::Gif,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => Command::Video,
            #[cfg(windows)]
            Self::Picker => Command::PickColor,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Area => "Снять область",
            Self::Full => "Снять весь экран",
            #[cfg(any(windows, target_os = "macos"))]
            Self::Gif => "Запись GIF",
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => "Запись видео",
            #[cfg(windows)]
            Self::Picker => "Пипетка",
        }
    }

    pub(crate) fn binding(self, settings: &Settings) -> &str {
        match self {
            Self::Area => &settings.area,
            Self::Full => &settings.full,
            #[cfg(any(windows, target_os = "macos"))]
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
            #[cfg(any(windows, target_os = "macos"))]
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
            area_action: ShotAction::Edit,
            full_action: ShotAction::Save,
            theme: Theme::System,
            notifications: true,
            countdown: 0,
            show_cursor: true,
            show_timer: true,
            show_border: true,
            area: format!("{modifier}+KeyA"),
            full: format!("{modifier}+KeyF"),
            #[cfg(any(windows, target_os = "macos"))]
            gif: format!("{modifier}+KeyG"),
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
    pub(crate) fn update(&mut self, path: &Path, change: impl FnOnce(&mut Self)) -> Result<()> {
        let mut next = self.clone();
        change(&mut next);
        next.write(path)
            .with_context(|| format!("Не удалось сохранить настройки в {}", path.display()))?;
        *self = next;
        Ok(())
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn toggle_audio(&mut self, input: AudioInput, path: &Path) -> Result<()> {
        self.update(path, |next| {
            let value = match input {
                AudioInput::Microphone => &mut next.audio.microphone,
                AudioInput::System => &mut next.audio.system,
            };
            *value = !*value;
        })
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
            Self::default_folder().context("Выберите папку сохранения в настройках Liveshot")?;
        std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
        Ok(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_preferences_are_independent_and_applied_only_after_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let defaults = Settings::load(&file).unwrap();
        assert_eq!(defaults.area_action, ShotAction::Edit);
        assert_eq!(defaults.full_action, ShotAction::Save);
        assert_eq!(defaults.countdown, 0);
        assert_eq!(defaults.theme, Theme::System);
        assert!(
            defaults.notifications
                && defaults.show_timer
                && defaults.show_border
                && defaults.show_cursor
        );
        for area in ["Command+Shift+KeyK", "Ctrl+Alt+F9"] {
            let old = serde_json::json!({
                "area": area, "directory":"Снимки и видео",
                "audio":{"system":false, "microphone":true},
                "area_action":"send","full_action":"copy","theme":"custom",
                "notifications":false, "countdown":10, "show_timer":"maybe"
            });
            std::fs::write(&file, old.to_string()).unwrap();
            let mut profile = Settings::load(&file).unwrap();
            assert_eq!(profile.area, area);
            assert_eq!(
                profile.directory.as_deref(),
                Some(Path::new("Снимки и видео"))
            );
            assert!(!profile.audio.system && profile.audio.microphone);
            assert_eq!(profile.area_action, ShotAction::Edit);
            assert_eq!(profile.full_action, ShotAction::Copy);
            assert!(!profile.notifications && profile.show_timer);
            assert_eq!(profile.theme, Theme::System);
            assert_eq!(profile.countdown, 0);
            profile
                .update(&file, |next| {
                    next.area_action = ShotAction::Save;
                    next.theme = Theme::Dark;
                    next.countdown = 5;
                    next.show_cursor = false;
                    next.show_border = false;
                })
                .unwrap();
            assert!(
                profile
                    .update(dir.path(), |next| next.theme = Theme::Light)
                    .is_err()
            );
            assert_eq!(profile.theme, Theme::Dark);
            assert_eq!(profile, Settings::load(&file).unwrap());
        }
    }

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
