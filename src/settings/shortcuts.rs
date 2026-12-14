use super::Settings;
use crate::model::Command;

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
    #[cfg(any(windows, target_os = "macos"))]
    VideoArea,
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
    #[cfg(any(windows, target_os = "macos"))]
    Shortcut::VideoArea,
];
pub(crate) const SHORTCUT_COUNT: usize = SHORTCUTS.len();

impl Settings {
    pub(crate) fn shortcut_bindings(&self) -> impl Iterator<Item = (usize, &str)> {
        SHORTCUTS
            .iter()
            .enumerate()
            .filter_map(|(i, shortcut)| shortcut.binding(self).map(|value| (i, value)))
    }
}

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
            #[cfg(any(windows, target_os = "macos"))]
            Self::VideoArea => Command::VideoArea,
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
            #[cfg(any(windows, target_os = "macos"))]
            Self::VideoArea => "Записать область",
        }
    }

    pub(crate) fn binding(self, settings: &Settings) -> Option<&str> {
        let value = match self {
            Self::Area => &settings.area,
            Self::Full => &settings.full,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Gif => &settings.gif,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => &settings.video,
            #[cfg(windows)]
            Self::Picker => &settings.picker,
            #[cfg(any(windows, target_os = "macos"))]
            Self::VideoArea => return settings.video_area.as_deref(),
        };
        Some(value)
    }

    pub(crate) fn set_binding(self, settings: &mut Settings, value: String) {
        match self {
            Self::Area => settings.area = value,
            Self::Full => settings.full = value,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Gif => settings.gif = value,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Video => settings.video = value,
            #[cfg(windows)]
            Self::Picker => settings.picker = value,
            #[cfg(any(windows, target_os = "macos"))]
            Self::VideoArea => settings.video_area = Some(value),
        }
    }
}
