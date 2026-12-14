mod session;
#[cfg(test)]
mod tests;

use super::{App, Event};
use crate::{
    capture::Display,
    editor::CaptureMode,
    model::Command,
    recording::{
        Saved, SessionId, Stage, Status,
        mp4::{Cancelled, Target},
    },
    settings::ProfileChange,
    window::recording::{Highlight, Hud, HudAction, Placement},
};
use anyhow::Result;
use session::{Run, Source};
use std::time::Instant;
use winit::{event::WindowEvent, event_loop::ActiveEventLoop, window::WindowId};

#[derive(Default)]
pub(super) enum Recording {
    #[default]
    Idle,
    Active(Box<Run>),
}

impl Recording {
    pub(super) fn cursor(&self) -> Option<bool> {
        match self {
            Self::Idle => None,
            Self::Active(run) => Some(run.controls.cursor),
        }
    }

    pub(super) fn clicks_unavailable(&self) -> bool {
        matches!(self, Self::Active(run) if run.controls.unavailable)
    }

    pub(super) fn retry_clicks(&mut self) {
        if let Self::Active(run) = self
            && run.clock.stage == Stage::Capturing
            && run.controls.unavailable
        {
            run.controls.connect(Instant::now());
        }
    }

    pub(super) fn save_preference(
        &mut self,
        profile: &mut crate::settings::Settings,
        path: &std::path::Path,
        change: ProfileChange,
    ) -> Result<()> {
        let effect = matches!(
            change,
            ProfileChange::HighlightCursor | ProfileChange::ShowClicks
        );
        if effect && let Self::Active(run) = self {
            anyhow::ensure!(
                run.clock.stage == Stage::Capturing,
                "Дождитесь начала или завершения записи"
            );
        }
        // The atomic write is the commit point for both native menus and the
        // settings window. A failed write must never reach the worker.
        profile.update(path, |next| change.apply(next))?;
        if effect && let Self::Active(run) = self {
            run.controls.update(profile, Instant::now());
        }
        Ok(())
    }

    pub(super) fn preparing(&self) -> bool {
        matches!(self, Self::Active(run) if run.restore_on_error())
    }

    pub(super) fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    pub(super) fn status(&self) -> Option<Status> {
        match self {
            Self::Idle => None,
            Self::Active(run) => Some(run.status(Instant::now())),
        }
    }

    pub(super) fn monitor_id(&self) -> Option<usize> {
        match self {
            Self::Idle => None,
            Self::Active(run) => Some(run.placement.monitor_id()),
        }
    }

    /// Cancel the countdown synchronously. A running worker owns finalization,
    /// including the case where no frame has reached the UI yet.
    fn cancel_countdown(&mut self) -> bool {
        if matches!(self, Self::Active(run) if matches!(run.clock.stage, Stage::Countdown(_))) {
            self.finish();
            return true;
        }
        false
    }
}

impl App {
    pub(super) fn video_menu(&mut self, el: &ActiveEventLoop, target: Result<Target>) {
        if !self.active_recording.is_idle() || self.busy() || self.editor.is_some() {
            return;
        }
        if let Err(error) = target.and_then(|target| self.start_video(target)) {
            self.notice(el, format!("{error:#}"));
        }
    }
    pub(super) fn start_gif(&mut self) -> Result<()> {
        let Some(editor) = self.editor.as_ref() else {
            return Ok(());
        };
        let Some(rect) = editor.rect.filter(|_| {
            editor.mode == CaptureMode::Gif && !self.pressed && editor.selection_confirmed()
        }) else {
            return Ok(());
        };
        #[cfg(windows)]
        let (display, region) = match &editor.frame.display {
            Some(Display::Windows(display)) => (display.identity().0, display.region(rect)?),
            _ => anyhow::bail!("Исходный монитор записи недоступен"),
        };
        #[cfg(target_os = "macos")]
        let (display, region) = match editor.frame.display {
            Some(Display::Mac(display)) => (
                display as usize,
                crate::recording::gif::Region::new(&editor.frame, rect)?,
            ),
            _ => anyhow::bail!("Исходный монитор записи недоступен"),
        };
        self.begin_recording(Source::Gif(region), Placement::new(display, Some(rect)))
    }

    pub(super) fn start_video(&mut self, target: Target) -> Result<()> {
        let placement = Placement::new(target.monitor_id(), target.selection());
        self.begin_recording(Source::Video(target), placement)
    }

    fn begin_recording(&mut self, source: Source, placement: Placement) -> Result<()> {
        if self.busy() || !self.active_recording.is_idle() {
            return Ok(());
        }

        self.notice.clear();
        self.menu_state.profile_error.clear();
        if let Some(ui) = &self.ui {
            #[cfg(target_os = "macos")]
            {
                use winit::platform::macos::WindowExtMacOS;
                ui.window.set_simple_fullscreen(false);
            }
            ui.window.set_visible(false);
        }
        self.next_recording_id = self.next_recording_id.wrapping_add(1);
        self.active_recording = Recording::Active(Box::new(Run::new(
            self.next_recording_id,
            source,
            placement,
            &self.settings,
            Instant::now(),
        )));
        Ok(())
    }

    pub(super) fn recording_tick(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let Recording::Active(run) = &mut self.active_recording else {
            return None;
        };
        let shortcut = if run.is_gif() {
            Command::Gif
        } else {
            Command::Video
        };
        run.hud.set_preferences(
            self.keys.as_ref().and_then(|k| k.active_label(shortcut)),
            self.settings.theme,
        );
        run.hud.set_highlight(Highlight {
            checked: self.settings.highlight_cursor,
            suspended: !run.controls.cursor,
        });
        match run.tick(el, &self.proxy, Instant::now(), self.tray.is_some()) {
            Ok(next) => next,
            Err(error) => {
                self.end_recording(el, Err(error));
                None
            }
        }
    }

    pub(super) fn recording_window_event(
        &mut self,
        el: &ActiveEventLoop,
        id: WindowId,
        event: &WindowEvent,
    ) -> bool {
        let Recording::Active(run) = &mut self.active_recording else {
            return false;
        };
        let Some(action) = run.hud.event(id, event) else {
            return false;
        };
        match action {
            HudAction::Stop => self.stop_recording(el, false),
            HudAction::ToggleHighlight
                if run.clock.stage == Stage::Capturing
                    && !run.is_gif()
                    && run.placement.has_region() =>
            {
                let result = self.active_recording.save_preference(
                    &mut self.settings,
                    &self.config,
                    ProfileChange::HighlightCursor,
                );
                if let Recording::Active(run) = &mut self.active_recording {
                    run.hud.set_highlight_error(result.is_err());
                }
                match result {
                    Ok(()) => {
                        self.menu_state.profile_error.clear();
                        self.notice.clear();
                        self.redraw();
                    }
                    Err(error) => eprintln!("{error:#}"),
                }
            }
            HudAction::Handled | HudAction::ToggleHighlight => {}
        }
        true
    }

    #[cfg(windows)]
    pub(super) fn recording_displays_changed(&mut self) {
        if let Recording::Active(run) = &mut self.active_recording {
            run.hud.invalidate_placement();
        }
    }

    pub(super) fn handle_recording_command(
        &mut self,
        el: &ActiveEventLoop,
        cmd: Command,
        from_menu: bool,
    ) -> bool {
        let Recording::Active(run) = &self.active_recording else {
            return matches!(cmd, Command::StopGif | Command::StopVideo);
        };
        if cmd == Command::Settings && run.clock.stage == Stage::Capturing {
            return false;
        }
        if stops(cmd, from_menu, run.is_gif()) {
            self.stop_recording(el, cmd == Command::Quit);
        }
        true
    }

    fn stop_recording(&mut self, el: &ActiveEventLoop, quit: bool) {
        if self.active_recording.cancel_countdown() {
            if quit {
                el.exit()
            } else {
                self.restore_selection()
            }
        } else if let Recording::Active(run) = &mut self.active_recording {
            run.stop(quit);
        }
    }

    fn restore_selection(&mut self) {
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

    pub(super) fn recording_started(&mut self, id: SessionId, at: Instant) {
        if let Recording::Active(run) = &mut self.active_recording
            && run.accept(id, at)
        {
            let notice = std::mem::take(&mut self.notice);
            self.close();
            self.notice = notice;
        }
    }

    pub(super) fn recording_finished(
        &mut self,
        el: &ActiveEventLoop,
        id: SessionId,
        result: Result<Saved>,
    ) {
        if self.active_recording.owns(id) {
            self.end_recording(el, result);
        }
    }

    fn end_recording(&mut self, el: &ActiveEventLoop, result: Result<Saved>) {
        let Recording::Active(run) = &self.active_recording else {
            return;
        };
        let restore = run.restore_on_error();
        let quit = self.active_recording.finish();
        self.release_recording_preferences();
        self.notice.clear();
        match result {
            Ok(saved) => self.saved_recording(saved),
            Err(error) => {
                if restore && !quit {
                    self.restore_selection();
                }
                let cancelled = error.is::<Cancelled>();
                if !(cancelled && quit) {
                    let message = if cancelled {
                        "Запись видео не началась. Подготовка отменена.".into()
                    } else {
                        format!("{error:#}")
                    };
                    let mut dialog = rfd::MessageDialog::new()
                        .set_title("Liveshot")
                        .set_description(&message)
                        .set_level(if cancelled {
                            rfd::MessageLevel::Info
                        } else {
                            rfd::MessageLevel::Error
                        });
                    if let Some(ui) = &self.ui {
                        dialog = dialog.set_parent(ui.window.as_ref());
                    }
                    dialog.show();
                    self.redraw();
                }
            }
        }
        if quit {
            el.exit()
        }
    }
}

pub(super) fn stops(cmd: Command, from_menu: bool, gif: bool) -> bool {
    cmd == Command::Quit
        || match (cmd, from_menu) {
            (Command::StopGif, _) | (Command::Gif, false) => gif,
            (Command::StopVideo, _) | (Command::Video, false) => !gif,
            _ => false,
        }
}
