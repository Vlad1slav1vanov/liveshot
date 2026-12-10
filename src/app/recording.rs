use super::{App, Event};
#[cfg(windows)]
use crate::{controls::RecordingIndicator, model::Display};
use crate::{
    editor::Editor,
    model::{Capture, Command},
    recording::{Session, Stage},
    window::live_recording::LiveRecording,
};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tiny_skia::IntRect;
use winit::{event::WindowEvent, event_loop::ActiveEventLoop, window::WindowId};

#[derive(Default)]
pub(super) enum Recording {
    #[default]
    Idle,
    Gif {
        session: Session,
        stage: Stage,
        overlay: Option<Box<LiveRecording>>,
        first_frame: Option<Instant>,
    },
    Mp4 {
        session: crate::video::Session,
    },
}

impl Recording {
    pub(super) fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn gif_stage(&self) -> Option<Stage> {
        match self {
            Self::Gif { stage, .. } => Some(*stage),
            _ => None,
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn video_stage(&self) -> Option<Stage> {
        match self {
            Self::Mp4 { session } => Some(session.stage),
            _ => None,
        }
    }

    pub(super) fn gif_started(&mut self, id: u64, started_at: Instant) {
        if let Self::Gif {
            session,
            stage,
            first_frame,
            ..
        } = self
            && session.id == id
            && *stage == Stage::Starting
        {
            stage.started();
            *first_frame = Some(started_at);
        }
    }

    pub(super) fn update_gif_timer(&mut self, now: Instant) -> Option<Instant> {
        let Self::Gif {
            first_frame: Some(first_frame),
            overlay,
            stage: Stage::Capturing,
            ..
        } = self
        else {
            return None;
        };
        let elapsed = now.saturating_duration_since(*first_frame);
        if let Some(overlay) = overlay {
            overlay.set_elapsed(Some(elapsed));
        }
        Some(*first_frame + Duration::from_secs(elapsed.as_secs() + 1))
    }

    pub(super) fn video_started(&mut self, id: u64) -> bool {
        if let Self::Mp4 { session } = self
            && session.id == id
        {
            session.stage.started();
            return true;
        }
        false
    }

    fn stop_gif(&mut self, quit: bool) -> bool {
        let Self::Gif {
            session,
            stage,
            overlay,
            ..
        } = self
        else {
            return false;
        };
        if !stage.stop(quit) {
            return false;
        }
        session.stop();
        *overlay = None;
        true
    }

    fn take_gif(&mut self, id: u64) -> Option<(Session, Stage)> {
        if !matches!(self, Self::Gif { session, .. } if session.id == id) {
            return None;
        }
        match std::mem::take(self) {
            Self::Gif { session, stage, .. } => Some((session, stage)),
            _ => None,
        }
    }

    pub(super) fn take_video(&mut self, id: u64) -> Option<crate::video::Session> {
        if !matches!(self, Self::Mp4 { session } if session.id == id) {
            return None;
        }
        match std::mem::take(self) {
            Self::Mp4 { session } => Some(session),
            _ => None,
        }
    }
}

impl App {
    pub(super) fn gif_overlay_event(&mut self, id: WindowId, event: &WindowEvent) -> Result<bool> {
        let Recording::Gif {
            overlay: Some(overlay),
            ..
        } = &mut self.active_recording
        else {
            return Ok(false);
        };
        match overlay.window_event(id, event)? {
            Some(stop) => {
                if stop {
                    self.handle_recording_command(Command::StopGif, false);
                }
                Ok(true)
            }
            None => Ok(false),
        }
    }

    pub(super) fn handle_recording_command(&mut self, command: Command, from_menu: bool) -> bool {
        if !matches!(self.active_recording, Recording::Gif { .. }) {
            return command == Command::StopGif;
        }

        if stops_gif(command, from_menu) && self.active_recording.stop_gif(command == Command::Quit)
        {
            #[cfg(windows)]
            self.update_recording_indicator(RecordingIndicator::Saving);
        }
        true
    }

    #[cfg(target_os = "macos")]
    pub(super) fn gif_menu(&mut self, el: &ActiveEventLoop, display: u32) {
        if self.busy || self.editor.is_some() || !self.active_recording.is_idle() {
            return;
        }
        self.select_gif(el, true, move || {
            crate::capture::mac_capture_display(display)
        });
    }

    pub(super) fn select_gif(
        &mut self,
        el: &ActiveEventLoop,
        from_menu: bool,
        take_snapshot: impl FnOnce() -> Result<Capture> + Send + 'static,
    ) {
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

    pub(super) fn gif_selection(&mut self, el: &ActiveEventLoop, result: Result<Capture>) {
        self.busy = false;
        if let Err(error) = result.and_then(|frame| {
            let mut editor = Editor::new(frame);
            editor.gif_selection = true;
            self.open_editor(el, editor, None)
        }) {
            self.notice(el, format!("{error:#}"));
        }
    }

    pub(super) fn start_gif(&mut self, el: &ActiveEventLoop) -> Result<()> {
        if self.busy || !self.active_recording.is_idle() {
            return Ok(());
        }
        let Some(editor) = &self.editor else {
            return Ok(());
        };
        let Some(rect) = editor
            .rect
            .filter(|_| editor.gif_selection && !self.pressed && editor.selection_confirmed())
        else {
            return Ok(());
        };
        #[cfg(windows)]
        let (region, (x, y)) = match &editor.frame.display {
            Some(Display::Windows(display)) => {
                let (_, _, [x, y, _, _]) = display.identity();
                (display.region(rect)?, (x, y))
            }
            _ => anyhow::bail!("Исходный монитор записи недоступен"),
        };
        #[cfg(target_os = "macos")]
        let region = crate::recording::MacRegion::new(&editor.frame, rect)?;

        let ui = self.ui.as_ref().context("Окно выбора области закрыто")?;
        #[cfg(windows)]
        let scale = ui.window.scale_factor();
        #[cfg(target_os = "macos")]
        let (x, y, scale) = {
            use winit::platform::macos::{MonitorHandleExtMacOS, WindowExtMacOS};
            let Some(crate::model::Display::Mac(display)) = editor.frame.display else {
                anyhow::bail!("Исходный монитор записи недоступен");
            };
            let monitor = el
                .available_monitors()
                .find(|monitor| monitor.native_id() == display)
                .context("Исходный монитор записи недоступен")?;
            let origin = monitor.position();
            ui.window.set_simple_fullscreen(false);
            (origin.x, origin.y, monitor.scale_factor())
        };
        let display = IntRect::from_xywh(
            x,
            y,
            editor.frame.pixels.width(),
            editor.frame.pixels.height(),
        )
        .context("Недопустимые границы монитора записи GIF")?;
        let selection = rect
            .translate(x, y)
            .context("Недопустимые координаты области записи GIF")?;
        ui.window.set_visible(false);
        self.close();

        let overlay = LiveRecording::new(el, display, selection, scale)?;
        self.next_recording_id = self.next_recording_id.wrapping_add(1);
        let session = Session::spawn(
            self.next_recording_id,
            region,
            self.settings.directory.clone(),
            self.proxy.clone(),
        )?;
        self.active_recording = Recording::Gif {
            session,
            stage: Stage::default(),
            overlay: Some(Box::new(overlay)),
            first_frame: None,
        };
        #[cfg(windows)]
        self.update_recording_indicator(RecordingIndicator::Recording);
        Ok(())
    }

    pub(super) fn gif_started(&mut self, id: u64, first_frame: Instant) {
        self.active_recording.gif_started(id, first_frame);
    }

    pub(super) fn gif_finished(&mut self, el: &ActiveEventLoop, id: u64, result: Result<PathBuf>) {
        let Some((session, stage)) = self.active_recording.take_gif(id) else {
            return;
        };
        session.join();
        #[cfg(windows)]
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

    #[cfg(windows)]
    fn update_recording_indicator(&self, indicator: RecordingIndicator) {
        if let Some(tray) = &self.tray {
            tray.set_recording_indicator(indicator);
        }
    }
}

fn stops_gif(command: Command, from_menu: bool) -> bool {
    match (command, from_menu) {
        (Command::StopGif | Command::Quit, _) => true,
        #[cfg(windows)]
        (Command::Gif, false) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn old_or_wrong_format_events_preserve_the_active_gif() {
        let session = Session::spawn_worker(2, |_| {}).unwrap();
        let mut active = Recording::Gif {
            session,
            stage: Stage::Starting,
            overlay: None,
            first_frame: None,
        };
        assert!(!active.is_idle());
        active.gif_started(1, Instant::now());
        assert!(!active.video_started(2));
        assert!(active.take_gif(1).is_none());
        assert!(active.take_video(2).is_none());
        let (session, stage) = active.take_gif(2).unwrap();
        assert_eq!(stage, Stage::Starting);
        assert!(active.is_idle());
        assert!(active.take_gif(2).is_none());
        session.join();
    }

    #[test]
    fn old_or_wrong_format_events_preserve_the_active_video() {
        let session = crate::video::Session::spawn(2, |_| {}).unwrap();
        let mut active = Recording::Mp4 { session };
        assert!(!active.is_idle());
        active.gif_started(2, Instant::now());
        assert!(!active.video_started(1));
        assert!(active.take_video(1).is_none());
        assert!(active.take_gif(2).is_none());
        let session = active.take_video(2).unwrap();
        assert_eq!(session.stage, Stage::Starting);
        assert!(active.is_idle());
        assert!(active.take_video(2).is_none());
        session.join();
    }

    #[test]
    fn gif_stop_then_quit_sends_once_and_late_start_preserves_exit() {
        let (observed, results) = mpsc::channel();
        let session = Session::spawn_worker(2, move |commands| {
            commands.recv().unwrap();
            observed.send(commands.recv().is_err()).unwrap();
        })
        .unwrap();
        let mut active = Recording::Gif {
            session,
            stage: Stage::Starting,
            overlay: None,
            first_frame: None,
        };
        assert!(active.stop_gif(false));
        assert!(!active.stop_gif(false));
        assert!(!active.stop_gif(true));
        let now = Instant::now();
        active.gif_started(2, now);
        assert_eq!(active.update_gif_timer(now), None);
        let (session, stage) = active.take_gif(2).unwrap();
        assert!(stage.exit_requested());
        session.join();
        assert!(results.recv().unwrap());
    }

    #[test]
    fn gif_timer_follows_the_first_sample_and_stops_waking_when_finishing() {
        let first = Instant::now();
        let mut active = Recording::Gif {
            session: Session::spawn_worker(2, |_| {}).unwrap(),
            stage: Stage::Starting,
            overlay: None,
            first_frame: None,
        };
        assert_eq!(active.update_gif_timer(first), None);
        active.gif_started(1, first);
        assert_eq!(active.update_gif_timer(first), None);
        active.gif_started(2, first);
        assert_eq!(
            active.update_gif_timer(first + Duration::from_millis(95)),
            Some(first + Duration::from_secs(1))
        );
        assert_eq!(
            active.update_gif_timer(first + Duration::from_secs(60)),
            Some(first + Duration::from_secs(61))
        );
        assert!(active.stop_gif(false));
        assert_eq!(
            active.update_gif_timer(first + Duration::from_secs(61)),
            None
        );
        active.take_gif(2).unwrap().0.join();
    }

    #[test]
    fn video_stop_then_quit_sends_once_and_late_start_preserves_exit() {
        let (observed, results) = mpsc::channel();
        let (finished_stopping, wait_for_stops) = mpsc::channel();
        let session = crate::video::Session::spawn(2, move |commands| {
            commands.recv().unwrap();
            wait_for_stops.recv().unwrap();
            observed.send(commands.try_recv().is_err()).unwrap();
        })
        .unwrap();
        let mut active = Recording::Mp4 { session };
        let Recording::Mp4 { session } = &mut active else {
            unreachable!();
        };
        session.stop(false);
        session.stop(false);
        session.stop(true);
        assert!(active.video_started(2));
        let session = active.take_video(2).unwrap();
        assert!(session.stage.exit_requested());
        finished_stopping.send(()).unwrap();
        session.join();
        assert!(results.recv().unwrap());
    }

    #[test]
    fn only_the_recording_controls_or_quit_can_stop_a_gif() {
        assert!(stops_gif(Command::StopGif, true));
        assert!(stops_gif(Command::Quit, true));
        #[cfg(windows)]
        {
            assert!(stops_gif(Command::Gif, false));
            assert!(!stops_gif(Command::Gif, true));
        }
        for command in [
            Command::Area,
            Command::Full,
            Command::Settings,
            Command::Video,
            Command::StopVideo,
            #[cfg(windows)]
            Command::PickColor,
        ] {
            assert!(!stops_gif(command, false));
        }
    }
}
