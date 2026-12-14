use super::{Action, CaptureMode, Group};
#[cfg(any(windows, target_os = "macos"))]
use super::{AudioInput, Command, EditAction};

#[derive(Clone, Copy)]
pub(super) struct Item {
    pub(super) action: Action,
    pub(super) label: &'static str,
    pub(super) width: f32,
    pub(super) group: Group,
}

impl Item {
    const fn output(action: Action, label: &'static str, width: f32) -> Self {
        Self {
            action,
            label,
            width,
            group: Group::Output,
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    const fn mode(mode: CaptureMode, label: &'static str, width: f32) -> Self {
        Self {
            action: Action::Edit(EditAction::Mode(mode)),
            label,
            width,
            group: Group::Modes,
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
const fn modes(widths: [f32; 3]) -> [Item; 3] {
    [
        Item::mode(CaptureMode::Snapshot, "Снимок", widths[0]),
        Item::mode(CaptureMode::Gif, "GIF", widths[1]),
        Item::mode(CaptureMode::Video, "Видео", widths[2]),
    ]
}

#[cfg(any(windows, target_os = "macos"))]
const fn audio(compact: bool) -> [Item; 2] {
    [
        Item::output(
            Action::Command(Command::ToggleAudio(AudioInput::Microphone)),
            if compact { "" } else { "Микрофон" },
            if compact { 40. } else { 122. },
        ),
        Item::output(
            Action::Command(Command::ToggleAudio(AudioInput::System)),
            if compact {
                ""
            } else {
                "Системный звук"
            },
            if compact { 40. } else { 162. },
        ),
    ]
}

pub(super) struct Commands {
    pub modes: &'static [Item],
    pub audio: &'static [Item],
    pub highlight: Option<Item>,
    pub actions: &'static [Item],
}

pub(super) fn commands(mode: CaptureMode, _selected: bool, _compact: bool) -> Commands {
    #[cfg(any(windows, target_os = "macos"))]
    let modes = {
        const SELECTED: [Item; 3] = modes([104., 96., 104.]);
        const INITIAL: [Item; 3] = modes([86., 50., 76.]);
        if _selected { &SELECTED } else { &INITIAL }
    };
    #[cfg(target_os = "linux")]
    let modes = &[];

    match mode {
        CaptureMode::Snapshot => {
            const ACTIONS: &[Item] = &[
                #[cfg(any(windows, target_os = "macos"))]
                Item::output(Action::Copy, "Копировать", 136.),
                Item::output(Action::Save, "Сохранить", 128.),
                Item::output(Action::Close, "", 36.),
            ];
            Commands {
                modes,
                audio: &[],
                highlight: None,
                actions: ACTIONS,
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        CaptureMode::Gif => {
            const fn icon(action: Action) -> Item {
                Item {
                    action,
                    label: "",
                    width: 40.,
                    group: Group::GifSetup,
                }
            }
            const ACTIONS: &[Item] = &[icon(Action::StartRecording), icon(Action::Close)];
            Commands {
                modes,
                audio: &[],
                highlight: None,
                actions: ACTIONS,
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        CaptureMode::Video => {
            const AUDIO: [Item; 2] = audio(false);
            const ICONS: [Item; 2] = audio(true);
            const ACTIONS: &[Item] = &[
                Item::output(Action::RecordVideo, "Начать запись", 152.),
                Item::output(Action::Close, "Отмена", 90.),
            ];
            Commands {
                modes,
                audio: if _compact { &ICONS } else { &AUDIO },
                highlight: _selected.then_some(Item::output(
                    Action::Command(Command::ToggleHighlight),
                    "Подсвечивать курсор",
                    196.,
                )),
                actions: ACTIONS,
            }
        }
    }
}
