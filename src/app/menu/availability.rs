use super::App;
use crate::model::Command;
#[cfg(any(windows, target_os = "macos"))]
use crate::recording::{Stage, Status};
use winit::event_loop::ActiveEventLoop;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Occupied {
    Free,
    Waiting,
    Selecting,
    Editing,
    Saving,
    Binding,
    #[cfg(windows)]
    Picker,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Availability {
    pub busy: Occupied,
    #[cfg(any(windows, target_os = "macos"))]
    pub status: Option<Status>,
    #[cfg(any(windows, target_os = "macos"))]
    pub safe_settings: bool,
    #[cfg(any(windows, target_os = "macos"))]
    pub result: Option<u64>,
}

impl Availability {
    #[cfg(target_os = "linux")]
    pub(super) fn allows(&self, command: Command, _from_menu: bool) -> bool {
        command == Command::Quit || self.busy == Occupied::Free
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn allows(&self, command: Command, from_menu: bool) -> bool {
        use Command::*;
        let free = self.busy == Occupied::Free && self.status.is_none();
        let recording = self.status.as_ref();
        match command {
            Quit => true,
            ShowResult => self.result.is_some(),
            Settings => {
                free || self.safe_settings && recording.is_some_and(|s| s.stage == Stage::Capturing)
            }
            ToggleAudio(_) => self.busy != Occupied::Binding,
            ToggleCursor => self.busy != Occupied::Binding && recording.is_none(),
            ToggleHighlight | ToggleClicks => {
                self.busy != Occupied::Binding
                    && recording.is_none_or(|s| s.stage == Stage::Capturing)
            }
            RetryClicks => recording.is_some_and(|s| s.stage == Stage::Capturing),
            StopGif | StopVideo | Gif | Video => match recording {
                Some(s) => {
                    !matches!(s.stage, Stage::Finishing { .. })
                        && crate::app::recording::stops(command, from_menu, s.is_gif)
                }
                None => free && matches!(command, Gif | Video),
            },
            _ => free,
        }
    }
}

impl App {
    pub(super) fn availability(&self, _el: &ActiveEventLoop) -> Availability {
        #[cfg(any(windows, target_os = "macos"))]
        let status = self.active_recording.status();
        let busy = if self.shortcut_edit.is_some() {
            Occupied::Binding
        } else if self.busy() && self.editor.is_some() {
            Occupied::Saving
        } else if self.busy() {
            Occupied::Waiting
        } else if let Some(editor) = &self.editor {
            if editor.rect.is_some() {
                Occupied::Editing
            } else {
                Occupied::Selecting
            }
        } else {
            Occupied::Free
        };
        #[cfg(windows)]
        let busy = if matches!(self.picker, crate::app::picker::Picker::Idle) {
            busy
        } else {
            Occupied::Picker
        };

        Availability {
            busy,
            #[cfg(any(windows, target_os = "macos"))]
            safe_settings: status.as_ref().is_some_and(|s| s.stage == Stage::Capturing)
                && self.settings_monitor(_el).is_some(),
            #[cfg(any(windows, target_os = "macos"))]
            status,
            #[cfg(any(windows, target_os = "macos"))]
            result: self.results.visible_id(),
        }
    }

    pub(in crate::app) fn command_available(
        &self,
        el: &ActiveEventLoop,
        cmd: Command,
        from_menu: bool,
    ) -> bool {
        let allowed = self.availability(el).allows(cmd, from_menu);
        #[cfg(any(windows, target_os = "macos"))]
        let can_focus = self.active_recording.is_idle();
        #[cfg(target_os = "linux")]
        let can_focus = true;
        if !allowed
            && can_focus
            && (self.busy() || self.editor.is_some())
            && let Some(ui) = &self.ui
        {
            ui.window.focus_window();
        }
        allowed
    }
}
