use super::{Action, CaptureMode, Editor, Group};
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
    fn output(action: Action, label: &'static str, width: f32) -> Self {
        Self {
            action,
            label,
            width,
            group: Group::Output,
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn mode(mode: CaptureMode, label: &'static str, width: f32) -> Self {
        Self {
            action: Action::Edit(EditAction::Mode(mode)),
            label,
            width,
            group: Group::Modes,
        }
    }
}

pub(super) fn commands(editor: &Editor, _compact: bool) -> Vec<Item> {
    let mut items = Vec::with_capacity(7);
    #[cfg(any(windows, target_os = "macos"))]
    items.extend([
        Item::mode(CaptureMode::Snapshot, "Снимок", 86.),
        Item::mode(CaptureMode::Gif, "GIF", 50.),
        Item::mode(CaptureMode::Video, "Видео", 76.),
    ]);
    match editor.mode {
        CaptureMode::Snapshot => {
            #[cfg(any(windows, target_os = "macos"))]
            items.push(Item::output(Action::Copy, "Копировать", 136.));
            items.push(Item::output(Action::Save, "Сохранить", 128.));
            items.push(Item::output(Action::Close, "", 36.));
        }
        #[cfg(any(windows, target_os = "macos"))]
        CaptureMode::Gif => {
            items.extend([Action::StartRecording, Action::Close].map(|action| Item {
                action,
                label: "",
                width: 40.,
                group: Group::GifSetup,
            }));
        }
        #[cfg(any(windows, target_os = "macos"))]
        CaptureMode::Video => {
            for (input, name, width) in [
                (AudioInput::Microphone, "Микрофон", 122.),
                (AudioInput::System, "Системный звук", 162.),
            ] {
                items.push(Item::output(
                    Action::Command(Command::ToggleAudio(input)),
                    if _compact { "" } else { name },
                    if _compact { 40. } else { width },
                ));
            }
            items.push(Item::output(Action::RecordVideo, "Начать запись", 152.));
            items.push(Item::output(Action::Close, "Отмена", 90.));
        }
    }
    items
}
