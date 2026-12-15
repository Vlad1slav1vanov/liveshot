#[cfg(any(windows, target_os = "macos"))]
use crate::model::AudioInput;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
fn disabled<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_bool()
        .unwrap_or(false))
}

#[cfg(any(windows, target_os = "macos", test))]
fn volume<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_u64()
        .filter(|n| (10..=100).contains(n) && n % 10 == 0)
        .map_or(100, |n| n as u8))
}

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AudioMix {
    pub cleanup: bool,
    pub microphone: u8,
    pub system: u8,
}

#[cfg(any(windows, target_os = "macos", test))]
impl Default for AudioMix {
    fn default() -> Self {
        Self {
            cleanup: true,
            microphone: 100,
            system: 100,
        }
    }
}

#[cfg(any(windows, target_os = "macos", test))]
impl Settings {
    pub(crate) fn audio_mix(&self) -> AudioMix {
        AudioMix {
            cleanup: self.mic_cleanup,
            microphone: self.mic_volume,
            system: self.system_volume,
        }
    }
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
    #[serde(deserialize_with = "disabled")]
    pub highlight_cursor: bool,
    #[serde(deserialize_with = "disabled")]
    pub show_clicks: bool,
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
    #[cfg(any(windows, target_os = "macos"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_area: Option<String>,
    #[cfg(any(windows, target_os = "macos", test))]
    pub audio: AudioSources,
    #[cfg(any(windows, target_os = "macos", test))]
    #[serde(deserialize_with = "enabled")]
    pub mic_cleanup: bool,
    #[cfg(any(windows, target_os = "macos", test))]
    #[serde(deserialize_with = "volume")]
    pub mic_volume: u8,
    #[cfg(any(windows, target_os = "macos", test))]
    #[serde(deserialize_with = "volume")]
    pub system_volume: u8,
}

#[cfg(any(windows, target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSources {
    pub microphone: bool,
    pub system: bool,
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
            highlight_cursor: false,
            show_clicks: false,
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
            #[cfg(any(windows, target_os = "macos"))]
            video_area: None,
            #[cfg(any(windows, target_os = "macos", test))]
            audio: AudioSources::default(),
            #[cfg(any(windows, target_os = "macos", test))]
            mic_cleanup: true,
            #[cfg(any(windows, target_os = "macos", test))]
            mic_volume: 100,
            #[cfg(any(windows, target_os = "macos", test))]
            system_volume: 100,
        }
    }
}
