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
