mod panel;

use super::{App, Event};
use crate::{
    editor::CaptureMode,
    model::{Command, Display},
    recording::{Session, Stage},
    recording_stage::{Clock, Status},
    settings::Settings,
    video::{self, Target},
};
use anyhow::{Context, Result, ensure};
use panel::{Hud, Placement};
use std::{path::PathBuf, time::Instant};
use winit::{
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::WindowId,
};

#[cfg(windows)]
use crate::capture::RecordingRegion as GifRegion;
#[cfg(target_os = "macos")]
use crate::recording::MacRegion as GifRegion;

#[derive(Default)]
pub(super) enum Recording {
    #[default]
    Idle,
    Active(Box<Run>),
}

enum Source {
    Gif(GifRegion),
    Video(Target),
}

enum Worker {
    Gif(Session),
    Video(video::Session),
}

impl Worker {
    fn stop(&mut self) {
        match self {
            Self::Gif(s) => s.stop(),
            Self::Video(s) => s.stop(),
        }
    }

    fn join(self) {
        match self {
            Self::Gif(s) => s.join(),
            Self::Video(s) => s.join(),
        }
    }

    fn matches(&self, id: u64, gif: bool) -> bool {
        match self {
            Self::Gif(s) => gif && s.id == id,
            Self::Video(s) => !gif && s.id == id,
        }
    }
}

pub(super) struct Run {
    id: u64,
    gif: bool,
    clock: Clock,
    settings: Settings,
    pending: Option<Source>,
    worker: Option<Worker>,
    placement: Placement,
    hud: Hud,
}

impl Run {
    fn status(&self, now: Instant) -> Status {
        Status {
            id: self.id,
            is_gif: self.gif,
            stage: self.clock.stage,
            timer: self.clock.time(now),
            audio: (!self.gif).then_some(self.settings.audio),
        }
    }

    fn tick(
        &mut self,
        el: &ActiveEventLoop,
        proxy: &EventLoopProxy<Event>,
        now: Instant,
        tray: bool,
    ) -> Result<Option<Instant>> {
        let next = self.clock.advance(now);
        // Verify geometry before opening either source. During capture the
        // worker owns errors and finalization, even after a display disconnect.
        if self.pending.is_some() {
            self.placement.verify(el)?;
        }
        let status = self.status(now);
        let panel_next = self.hud.update(el, &self.placement, status, now);
        if matches!(self.clock.stage, Stage::Countdown(_)) {
            ensure!(
                self.hud.can_stop(),
                "Не удалось показать обратный отсчёт. Отключите отсчёт или повторите запуск."
            );
        } else if let Some(source) = self.pending.take() {
            ensure!(
                tray || self.hud.can_stop(),
                "Нет доступной панели для остановки записи. Выберите меньшую область."
            );
            let mut worker = match source {
                Source::Gif(region) => Worker::Gif(Session::spawn(
                    self.id,
                    region,
                    self.settings.show_cursor,
                    self.settings.directory.clone(),
                    proxy.clone(),
                )?),
                Source::Video(mut target) => {
                    target.fix_display_size(self.placement.size()?)?;
                    Worker::Video(video::Session::start(
                        self.id,
                        target,
                        &self.settings,
                        proxy.clone(),
                    )?)
                }
            };
            if matches!(self.clock.stage, Stage::Finishing { .. }) {
                worker.stop();
            }
            self.worker = Some(worker);
        }
        Ok(next.into_iter().chain(panel_next).min())
    }

    fn stop(&mut self, quit: bool) {
        if self.clock.stage.stop(quit)
            && let Some(worker) = &mut self.worker
        {
            worker.stop();
        }
    }
}

impl Recording {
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

    fn owns(&self, id: u64, gif: bool) -> bool {
        matches!(self, Self::Active(run) if run.worker.as_ref().is_some_and(|w| w.matches(id, gif)))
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

    fn finish(&mut self) -> bool {
        let Self::Active(mut run) = std::mem::take(self) else {
            return false;
        };
        run.hud.hide();
        if let Some(worker) = run.worker.take() {
            worker.join();
        }
        run.clock.stage.exit_requested()
    }
}

impl App {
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
            Some(Display::Mac(display)) => (display as usize, GifRegion::new(&editor.frame, rect)?),
            _ => anyhow::bail!("Исходный монитор записи недоступен"),
        };
        self.begin_recording(Source::Gif(region), Placement::new(display, Some(rect)))
    }

    pub(super) fn start_video(&mut self, target: Target) -> Result<()> {
        let placement = Placement::new(target.monitor_id(), target.selection());
        self.begin_recording(Source::Video(target), placement)
    }

    fn begin_recording(&mut self, source: Source, placement: Placement) -> Result<()> {
        if self.busy || !self.active_recording.is_idle() {
            return Ok(());
        }
        let gif = matches!(source, Source::Gif(_));
        self.notice.clear();
        if let Some(ui) = &self.ui {
            #[cfg(target_os = "macos")]
            {
                use winit::platform::macos::WindowExtMacOS;
                ui.window.set_simple_fullscreen(false);
            }
            ui.window.set_visible(false);
        }
        self.next_recording_id = self.next_recording_id.wrapping_add(1);
        self.active_recording = Recording::Active(Box::new(Run {
            id: self.next_recording_id,
            gif,
            pending: Some(source),
            worker: None,
            placement,
            hud: Hud::new(self.settings.show_border),
            clock: Clock::new(
                Instant::now(),
                self.settings.countdown,
                self.settings.show_timer,
            ),
            settings: self.settings.clone(),
        }));
        self.busy = true;
        Ok(())
    }

    pub(super) fn recording_tick(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let Recording::Active(run) = &mut self.active_recording else {
            return None;
        };
        let shortcut = if run.gif {
            Command::Gif
        } else {
            Command::Video
        };
        run.hud.set_preferences(
            self.keys.as_ref().and_then(|k| k.active_label(shortcut)),
            self.settings.theme,
        );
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
        let Some(stop) = run.hud.event(id, event) else {
            return false;
        };
        if stop {
            self.stop_recording(el, false);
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
        if stops(cmd, from_menu, run.gif) {
            self.stop_recording(el, cmd == Command::Quit);
        }
        true
    }

    fn stop_recording(&mut self, el: &ActiveEventLoop, quit: bool) {
        if self.active_recording.cancel_countdown() {
            self.busy = false;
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

    pub(super) fn gif_started(&mut self, id: u64, at: Instant) {
        self.recording_started(id, true, at);
    }
    pub(super) fn video_started(&mut self, id: u64, at: Instant) {
        self.recording_started(id, false, at);
    }

    fn recording_started(&mut self, id: u64, gif: bool, at: Instant) {
        if self.busy
            && self.active_recording.owns(id, gif)
            && let Recording::Active(run) = &mut self.active_recording
        {
            run.clock.first_frame(at);
            let notice = std::mem::take(&mut self.notice);
            self.close();
            self.notice = notice;
            self.busy = false;
        }
    }

    pub(super) fn gif_finished(&mut self, el: &ActiveEventLoop, id: u64, result: Result<PathBuf>) {
        if self.active_recording.owns(id, true) {
            self.end_recording(
                el,
                result
                    .context("Не удалось записать GIF")
                    .map(|path| video::Saved {
                        path,
                        interrupted: None,
                        preview: None,
                    }),
            );
        }
    }

    pub(super) fn video_finished(
        &mut self,
        el: &ActiveEventLoop,
        id: u64,
        result: Result<video::Saved>,
    ) {
        if self.active_recording.owns(id, false) {
            self.end_recording(el, result);
        }
    }

    fn end_recording(&mut self, el: &ActiveEventLoop, result: Result<video::Saved>) {
        let Recording::Active(run) = &self.active_recording else {
            return;
        };
        let gif = run.gif;
        let quit = self.active_recording.finish();
        self.release_recording_preferences();
        self.notice.clear();
        self.busy = false;
        match result {
            Ok(saved) => self.saved_recording(saved.path, gif, saved.interrupted, saved.preview),
            Err(error) => {
                if !quit {
                    self.restore_selection();
                }
                let cancelled = error.is::<video::Cancelled>();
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

fn stops(cmd: Command, from_menu: bool, gif: bool) -> bool {
    cmd == Command::Quit
        || match (cmd, from_menu) {
            (Command::StopGif, _) | (Command::Gif, false) => gif,
            (Command::StopVideo, _) | (Command::Video, false) => !gif,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AudioSources;
    use std::{sync::mpsc, time::Duration};

    fn playing(gif: bool, id: u64) -> (Recording, mpsc::Receiver<bool>) {
        let (sender, events) = mpsc::channel();
        let observe = move |commands: mpsc::Receiver<Instant>| {
            commands.recv().unwrap();
            sender.send(commands.recv().is_err()).unwrap();
        };
        let worker = if gif {
            Worker::Gif(Session::spawn_worker(id, observe).unwrap())
        } else {
            Worker::Video(video::Session::spawn(id, observe).unwrap())
        };
        let run = Run {
            id,
            gif,
            clock: Clock::new(Instant::now(), 0, true),
            settings: Settings::default(),
            pending: None,
            worker: Some(worker),
            hud: Hud::new(true),
            placement: Placement::new(1, None),
        };
        (Recording::Active(Box::new(run)), events)
    }

    #[test]
    fn countdown_cancel_hotkey_and_quit_drop_the_pending_run_before_launch() {
        let start = Instant::now();
        for gif in [false, true] {
            let key = if gif { Command::Gif } else { Command::Video };
            let button = if gif {
                Command::StopGif
            } else {
                Command::StopVideo
            };
            for delay in [3, 5] {
                for (command, menu) in [(button, true), (key, false), (Command::Quit, true)] {
                    let mut run = Run {
                        id: 21,
                        gif,
                        clock: Clock::new(start, delay, true),
                        settings: Settings::default(),
                        pending: None,
                        worker: None,
                        hud: Hud::new(true),
                        placement: Placement::new(2, None),
                    };
                    let deadline = start + Duration::from_secs(delay.into());
                    assert_eq!(
                        run.clock.advance(deadline - Duration::from_millis(1)),
                        Some(deadline)
                    );
                    let mut active = Recording::Active(Box::new(run));
                    assert_eq!(active.monitor_id(), Some(2));
                    assert!(stops(command, menu, gif));
                    assert!(active.cancel_countdown());
                    assert!(!active.cancel_countdown());
                    assert!(active.is_idle());
                    assert!(!active.owns(21, gif));
                    assert_eq!(active.monitor_id(), None);
                }
            }
        }
    }

    #[test]
    fn late_or_wrong_format_events_do_not_finish_another_session() {
        for gif in [false, true] {
            let (mut active, commands) = playing(gif, 11);
            assert!(!active.cancel_countdown());
            assert!(!active.owns(10, gif));
            assert!(!active.owns(11, !gif));
            assert!(active.owns(11, gif));
            let Recording::Active(run) = &mut active else {
                unreachable!()
            };
            run.stop(false);
            assert!(!active.finish());
            assert!(commands.recv().unwrap());
            assert!(active.is_idle());
            assert!(!active.owns(11, gif));
            assert!(active.status().is_none());
        }
    }

    #[test]
    fn stop_and_quit_share_one_completion_even_before_first_frame() {
        for gif in [false, true] {
            for quit_first in [true, false] {
                let (mut active, commands) = playing(gif, 8);
                let Recording::Active(run) = &mut active else {
                    unreachable!()
                };
                run.stop(quit_first);
                run.stop(!quit_first);
                run.clock.first_frame(Instant::now());
                assert_eq!(
                    run.clock.stage,
                    Stage::Finishing {
                        exit_requested: true
                    }
                );
                assert!(run.clock.advance(Instant::now()).is_none());
                assert!(active.finish());
                assert!(commands.recv().unwrap());
                assert!(active.is_idle());
            }
        }
    }

    #[test]
    fn only_a_matching_stop_button_hotkey_or_quit_can_stop() {
        use Command::*;
        for gif in [true, false] {
            for from_menu in [true, false] {
                for cmd in [
                    Area,
                    Full,
                    VideoArea,
                    Settings,
                    ToggleAudio(crate::settings::AudioInput::Microphone),
                ] {
                    assert!(!stops(cmd, from_menu, gif));
                }
                assert!(stops(Quit, from_menu, gif));
                assert_eq!(stops(StopGif, from_menu, gif), gif);
                assert_eq!(stops(StopVideo, from_menu, gif), !gif);
                assert_eq!(stops(Gif, from_menu, gif), gif && !from_menu);
                assert_eq!(stops(Video, from_menu, gif), !gif && !from_menu);
            }
        }
    }

    #[test]
    fn status_tracks_first_frame_and_frozen_audio_not_next_preferences() {
        let first = Instant::now() + Duration::from_secs(2);
        for gif in [false, true] {
            let (mut active, commands) = playing(gif, 8);
            let Recording::Active(run) = &mut active else {
                unreachable!()
            };
            assert_eq!(run.status(first).timer, None);
            run.clock.first_frame(first);
            let mut profile = Settings::default();
            for microphone in [true, false] {
                for system in [true, false] {
                    let original = AudioSources { microphone, system };
                    profile.audio = original;
                    run.settings = profile.clone();
                    profile.audio.system = !system;
                    let status = run.status(first + Duration::from_secs(65));
                    assert_eq!(status.audio, (!gif).then_some(original));
                    assert_eq!(status.timer.as_deref(), Some("01:05"));
                }
            }
            run.stop(false);
            assert!(!active.finish());
            assert!(commands.recv().unwrap());
        }
    }
}
