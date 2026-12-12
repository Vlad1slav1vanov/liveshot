use super::App;
use crate::{model::Command, video::Target};
use anyhow::Result;
use winit::event_loop::ActiveEventLoop;

impl App {
    pub(super) fn handle_video_command(
        &mut self,
        el: &ActiveEventLoop,
        cmd: Command,
        _from_menu: bool,
    ) -> bool {
        let Command::ToggleAudio(input) = cmd else {
            return false;
        };
        let result = self.settings.toggle_audio(input, &self.config);
        match result {
            Err(error) if self.active_recording.is_idle() => {
                self.notice(el, format!("{error:#}"));
            }
            // Opening the settings window here could put it into the file.
            Err(error) => self.notice = format!("{error:#}"),
            Ok(()) => {
                self.notice.clear();
                self.redraw();
            }
        }
        true
    }

    pub(super) fn video_menu(&mut self, el: &ActiveEventLoop, target: Result<Target>) {
        if !self.active_recording.is_idle() || self.busy || self.editor.is_some() {
            return;
        }
        if let Err(error) = target.and_then(|target| self.start_video(target)) {
            self.notice(el, format!("{error:#}"));
        }
    }
}
