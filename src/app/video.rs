use super::{App, recording::Recording};
use crate::{
    model::Command,
    video::{Cancelled, Saved, Session, Target},
};
use anyhow::Result;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use winit::event_loop::ActiveEventLoop;

impl App {
    pub(super) fn handle_video_command(
        &mut self,
        el: &ActiveEventLoop,
        cmd: Command,
        from_menu: bool,
    ) -> bool {
        if let Command::ToggleAudio(input) = cmd {
            let result = self.settings.toggle_audio(input, &self.config);
            if let Some(tray) = &self.tray {
                tray.set_audio(self.settings.audio);
            }
            if let Err(e) = result {
                self.notice(el, format!("{e:#}"));
            } else {
                self.redraw();
            }
            return true;
        }
        let Recording::Mp4 { session } = &mut self.active_recording else {
            return cmd == Command::StopVideo;
        };
        if stops_video(cmd, from_menu) {
            session.stop(cmd == Command::Quit);
            #[cfg(windows)]
            if let Some(tray) = &self.tray {
                tray.set_video_stage(Some(&session.stage));
            }
        } else if cmd == Command::Settings && !self.busy {
            self.show_settings(el);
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

    pub(super) fn start_video(&mut self, target: Target) -> Result<()> {
        if !self.active_recording.is_idle() {
            return Ok(());
        }
        if let Some(ui) = &self.ui {
            #[cfg(target_os = "macos")]
            {
                use winit::platform::macos::WindowExtMacOS;
                ui.window.set_simple_fullscreen(false);
            }
            ui.window.set_visible(false);
        }
        self.next_recording_id = self.next_recording_id.wrapping_add(1);
        match Session::start(
            self.next_recording_id,
            target,
            &self.settings,
            self.proxy.clone(),
        ) {
            Ok(session) => {
                #[cfg(windows)]
                if let Some(tray) = &self.tray {
                    tray.set_video_stage(Some(&session.stage));
                }
                self.active_recording = Recording::Mp4 { session };
                self.busy = true;
                Ok(())
            }
            Err(error) => {
                self.restore_video_window();
                Err(error)
            }
        }
    }

    fn restore_video_window(&mut self) {
        if let Some(ui) = &self.ui {
            ui.window.set_visible(true);
            #[cfg(target_os = "macos")]
            if self
                .editor
                .as_ref()
                .is_some_and(|editor| !editor.frame.selected)
            {
                use winit::platform::macos::WindowExtMacOS;
                ui.window.set_simple_fullscreen(true);
            }
            ui.window.focus_window();
            ui.window.request_redraw();
        }
    }

    pub(super) fn video_started(&mut self, id: u64) {
        if self.busy && self.active_recording.video_started(id) {
            #[cfg(windows)]
            if let Some(tray) = &self.tray
                && let Recording::Mp4 { session } = &self.active_recording
            {
                tray.set_video_stage(Some(&session.stage));
            }
            self.close();
            self.busy = false;
        }
    }

    pub(super) fn open_video_folder(&mut self, el: &ActiveEventLoop, folder: &std::path::Path) {
        #[cfg(windows)]
        let program = "explorer.exe";
        #[cfg(target_os = "macos")]
        let program = "/usr/bin/open";
        if let Err(error) = std::process::Command::new(program).arg(folder).spawn() {
            self.notice(el, error.to_string());
        }
    }

    pub(super) fn video_finished(&mut self, el: &ActiveEventLoop, id: u64, result: Result<Saved>) {
        let Some(session) = self.active_recording.take_video(id) else {
            return;
        };
        let quit = session.stage.exit_requested();
        session.join();
        self.busy = false;
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            tray.set_video_stage(None);
        }
        match result {
            Ok(saved) => {
                let notified = self.tray.as_ref().is_some_and(|tray| {
                    tray.notify_saved(&saved.path, saved.interrupted.as_deref())
                });
                if !notified && (!quit || saved.interrupted.is_some()) {
                    let message = if let Some(reason) = saved.interrupted {
                        format!("{reason}\nСохранён фрагмент: {}", saved.path.display())
                    } else {
                        format!("Запись сохранена: {}", saved.path.display())
                    };
                    #[cfg(windows)]
                    let message = format!("{message}\nОткрыть папку?");
                    let response = MessageDialog::new()
                        .set_title("Liveshot")
                        .set_description(message)
                        .set_buttons(MessageButtons::OkCancelCustom(
                            "Открыть папку".into(),
                            "Закрыть".into(),
                        ))
                        .show();
                    if let Some(folder) = saved.path.parent()
                        && (response == MessageDialogResult::Custom("Открыть папку".into())
                            || response == MessageDialogResult::Ok)
                    {
                        self.open_video_folder(el, folder);
                    }
                }
            }
            Err(error) => {
                if !quit {
                    self.restore_video_window();
                }
                if !error.is::<Cancelled>() {
                    let message = format!("{error:#}");
                    self.notice = message.clone();
                    let mut dialog = MessageDialog::new()
                        .set_title("Liveshot")
                        .set_level(MessageLevel::Error)
                        .set_description(message);
                    if let Some(ui) = &self.ui {
                        dialog = dialog.set_parent(ui.window.as_ref());
                    }
                    dialog.show();
                    self.redraw();
                }
            }
        }
        if quit {
            el.exit();
        }
    }
}

fn stops_video(command: Command, from_menu: bool) -> bool {
    command == Command::Quit
        || command == Command::StopVideo
        || command == Command::Video && !from_menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_stops_on_its_hotkey_stop_button_and_quit() {
        assert!(stops_video(Command::Video, false));
        assert!(!stops_video(Command::Video, true));
        for from_menu in [false, true] {
            assert!(stops_video(Command::StopVideo, from_menu));
            assert!(stops_video(Command::Quit, from_menu));
            for command in [
                Command::Area,
                Command::Full,
                Command::Settings,
                #[cfg(windows)]
                Command::Gif,
                Command::StopGif,
            ] {
                assert!(!stops_video(command, from_menu));
            }
        }
    }
}
