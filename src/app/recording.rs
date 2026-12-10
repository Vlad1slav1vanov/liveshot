use super::{App, Event};
use crate::{
    capture::{self, RecordingDisplay},
    controls::RecordingIndicator,
    editor::Editor,
    model::{Capture, Command},
    recording::{Session, Stage},
};
use anyhow::{Context, Result};
use std::path::PathBuf;
use winit::event_loop::ActiveEventLoop;

pub(super) enum Recording {
    Idle,
    Selecting(RecordingDisplay),
    Active { session: Session, stage: Stage },
}

impl App {
    pub(super) fn handle_recording_command(&mut self, command: Command, from_menu: bool) -> bool {
        let Recording::Active { session, stage } = &mut self.gif else {
            return command == Command::StopGif;
        };

        if stops_gif(command, from_menu) && stage.stop(command == Command::Quit) {
            session.stop();
            self.update_recording_indicator(RecordingIndicator::Saving);
        }
        true
    }

    pub(super) fn select_gif(&mut self, el: &ActiveEventLoop, from_menu: bool) {
        let take_snapshot = capture::prepare_recording();
        let dismiss = self.ui.is_some() || from_menu;
        self.close();
        self.busy = true;

        let proxy = self.proxy.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("liveshot-gif-selection".into())
            .spawn(move || {
                if dismiss {
                    std::thread::sleep(std::time::Duration::from_millis(70));
                }
                let _ = proxy.send_event(Event::GifSelection(take_snapshot()));
            })
        {
            self.busy = false;
            self.notice(el, format!("Не удалось открыть выбор области GIF. {error}"));
        }
    }

    pub(super) fn gif_selection(
        &mut self,
        el: &ActiveEventLoop,
        result: Result<(Capture, RecordingDisplay)>,
    ) {
        self.busy = false;
        match result.and_then(|(frame, display)| {
            let mut editor = Editor::new(frame);
            editor.gif_selection = true;
            self.open_editor(el, editor, None)?;
            Ok(display)
        }) {
            Ok(display) => self.gif = Recording::Selecting(display),
            Err(error) => self.notice(el, format!("{error:#}")),
        }
    }

    pub(super) fn start_gif(&mut self) -> Result<()> {
        let Recording::Selecting(display) = &self.gif else {
            return Ok(());
        };
        let Some(rect) = self.editor.as_ref().and_then(|editor| {
            editor
                .rect
                .filter(|_| !self.pressed && editor.selection_confirmed())
        }) else {
            return Ok(());
        };
        let region = display.region(rect)?;

        let ui = self.ui.as_ref().context("Окно выбора области закрыто")?;
        ui.window.set_visible(false);
        self.close();

        self.next_recording_id = self.next_recording_id.wrapping_add(1);
        let session = Session::spawn(
            self.next_recording_id,
            region,
            self.settings.directory.clone(),
            self.proxy.clone(),
        )?;
        self.gif = Recording::Active {
            session,
            stage: Stage::default(),
        };
        self.update_recording_indicator(RecordingIndicator::Recording);
        Ok(())
    }

    pub(super) fn gif_started(&mut self, id: u64) {
        if let Recording::Active { session, stage } = &mut self.gif
            && session.id == id
        {
            stage.started();
        }
    }

    pub(super) fn gif_finished(&mut self, el: &ActiveEventLoop, id: u64, result: Result<PathBuf>) {
        if !matches!(&self.gif, Recording::Active { session, .. } if session.id == id) {
            return;
        }
        let Recording::Active { session, stage } =
            std::mem::replace(&mut self.gif, Recording::Idle)
        else {
            return;
        };
        session.join();
        self.update_recording_indicator(RecordingIndicator::Idle);

        if let Err(error) = result {
            let message = format!("Не удалось записать GIF. {error:#}");
            eprintln!("{message}");
            rfd::MessageDialog::new()
                .set_title("Liveshot")
                .set_description(&message)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        if stage.exit_requested() {
            el.exit();
        }
    }

    fn update_recording_indicator(&self, indicator: RecordingIndicator) {
        if let Some(tray) = &self.tray {
            tray.set_recording_indicator(indicator);
        }
    }
}

fn stops_gif(command: Command, from_menu: bool) -> bool {
    matches!(command, Command::StopGif | Command::Quit) || command == Command::Gif && !from_menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_recording_controls_or_quit_can_stop_a_gif() {
        assert!(stops_gif(Command::Gif, false));
        assert!(stops_gif(Command::StopGif, true));
        assert!(stops_gif(Command::Quit, true));
        assert!(!stops_gif(Command::Gif, true));
        for command in [
            Command::Area,
            Command::Full,
            Command::Settings,
            Command::PickColor,
        ] {
            assert!(!stops_gif(command, false));
        }
    }
}
