use super::{Event, Hud, Placement};
use crate::{
    recording::{
        Clock, Format, SessionId, Stage, Status, Worker,
        effects::{Controller, Effects},
        gif, mp4,
    },
    settings::{AudioMix, AudioSources, Settings},
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, time::Instant};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

pub(super) enum Source {
    Gif(gif::Region),
    Video(mp4::Target),
    #[cfg(test)]
    Controlled(Format),
}

impl Source {
    fn format(&self) -> Format {
        match self {
            Self::Gif(_) => Format::Gif,
            Self::Video(_) => Format::Mp4,
            #[cfg(test)]
            Self::Controlled(format) => *format,
        }
    }
}

pub(super) struct Options {
    pub(super) effects: Effects,
    audio: AudioSources,
    pub(super) audio_mix: AudioMix,
    directory: Option<PathBuf>,
    pub(super) show_cursor: bool,
}

impl Options {
    fn start(self, id: SessionId, source: Source, proxy: &EventLoopProxy<Event>) -> Result<Worker> {
        let started = proxy.clone();
        let finished = proxy.clone();
        Worker::spawn(
            id,
            move |stop| {
                let started = |at| {
                    let _ = started.send_event(Event::RecordingStarted(id, at));
                };
                let directory = Settings::destination(self.directory)?;
                match source {
                    Source::Gif(region) => gif::save(
                        region,
                        self.show_cursor,
                        self.effects,
                        &directory,
                        &stop,
                        started,
                    )
                    .context("Не удалось записать GIF"),
                    Source::Video(target) => mp4::save(
                        target,
                        mp4::Options {
                            effects: self.effects,
                            audio: self.audio,
                            audio_mix: self.audio_mix,
                            show_cursor: self.show_cursor,
                            // Notifications may be enabled on another display
                            // while the first frame is no longer available.
                            preview: true,
                        },
                        &directory,
                        &stop,
                        started,
                    ),
                    #[cfg(test)]
                    Source::Controlled(_) => unreachable!(),
                }
            },
            move |id, result| {
                let _ = finished.send_event(Event::RecordingFinished(id, result));
            },
        )
    }
}

enum Job {
    Pending(Source, Options),
    AwaitingFrame(Worker),
    Started(Worker),
    StartupFailed,
}

impl Job {
    fn worker(&mut self) -> Option<&mut Worker> {
        match self {
            Self::AwaitingFrame(worker) | Self::Started(worker) => Some(worker),
            _ => None,
        }
    }
}

pub(in crate::app) struct Run {
    pub(in crate::app) controls: Controller,
    id: SessionId,
    audio: Option<AudioSources>,
    job: Job,
    pub(super) clock: Clock,
    pub(super) placement: Placement,
    pub(super) hud: Hud,
}

impl Run {
    pub(super) fn new(
        number: u64,
        source: Source,
        placement: Placement,
        settings: &Settings,
        now: Instant,
    ) -> Self {
        let format = source.format();
        let controls = Controller::new(settings, now);
        let options = Options {
            effects: controls.effects.clone(),
            audio: settings.audio,
            audio_mix: settings.audio_mix(),
            show_cursor: settings.show_cursor,
            directory: settings.directory.clone(),
        };
        Self {
            id: SessionId { number, format },
            controls,
            job: Job::Pending(source, options),
            audio: (format == Format::Mp4).then_some(settings.audio),
            clock: Clock::new(now, settings.countdown, settings.show_timer),
            hud: Hud::new(settings.show_border),
            placement,
        }
    }

    pub(super) fn is_gif(&self) -> bool {
        self.id.format == Format::Gif
    }

    pub(super) fn status(&self, now: Instant) -> Status {
        Status {
            id: self.id.number,
            is_gif: self.is_gif(),
            stage: self.clock.stage,
            timer: self.clock.time(now),
            audio: self.audio,
        }
    }

    pub(super) fn tick(
        &mut self,
        el: &ActiveEventLoop,
        proxy: &EventLoopProxy<Event>,
        now: Instant,
        tray: bool,
    ) -> Result<Option<Instant>> {
        let next = self.clock.advance(now);
        // Verify geometry before opening either source. During capture the
        // worker owns errors and finalization, even after a display disconnect.
        if matches!(self.job, Job::Pending(..)) {
            self.placement.verify(el)?;
        }
        let status = self.status(now);
        let panel_next = self.hud.update(el, &self.placement, status, now);
        if matches!(self.clock.stage, Stage::Countdown(_)) {
            ensure!(
                self.hud.can_stop(),
                "Не удалось показать обратный отсчёт. Отключите отсчёт или повторите запуск."
            );
        } else if matches!(self.job, Job::Pending(..)) {
            ensure!(
                tray || self.hud.can_stop(),
                "Нет доступной панели для остановки записи. Выберите меньшую область."
            );
            let size = self.placement.size()?;
            self.controls.prepare(self.placement.effect_area()?);
            self.launch(|id, mut source, options| {
                if let Source::Video(target) = &mut source {
                    target.fix_display_size(size)?;
                }
                options.start(id, source, proxy)
            })?;
        }
        let check = self
            .controls
            .check(now, || self.placement.verify(el).is_ok());
        Ok(next.into_iter().chain(panel_next).chain(check).min())
    }

    pub(super) fn launch(
        &mut self,
        start: impl FnOnce(SessionId, Source, Options) -> Result<Worker>,
    ) -> Result<()> {
        if !matches!(self.job, Job::Pending(..)) {
            return Ok(());
        }
        if let Job::Pending(source, options) = std::mem::replace(&mut self.job, Job::StartupFailed)
        {
            let mut worker = start(self.id, source, options)?;
            if matches!(self.clock.stage, Stage::Finishing { .. }) {
                worker.stop();
            }
            self.job = Job::AwaitingFrame(worker);
        }
        Ok(())
    }

    pub(super) fn stop(&mut self, quit: bool) {
        if self.clock.stage.stop(quit) {
            if let Some(worker) = self.job.worker() {
                worker.stop();
            }
            self.controls.stop();
        }
    }

    pub(super) fn accept(&mut self, id: SessionId, at: Instant) -> bool {
        if !matches!(&self.job, Job::AwaitingFrame(worker) if worker.id == id) {
            return false;
        }
        if let Job::AwaitingFrame(worker) = std::mem::replace(&mut self.job, Job::StartupFailed) {
            self.job = Job::Started(worker);
            self.clock.first_frame(at);
            if self.clock.stage == Stage::Capturing {
                self.controls.connect(at);
            }
            return true;
        }
        false
    }

    pub(super) fn restore_on_error(&self) -> bool {
        !matches!(self.job, Job::Started(_))
    }
}

impl super::Recording {
    pub(super) fn owns(&self, id: SessionId) -> bool {
        matches!(self, Self::Active(run)
            if matches!(&run.job, Job::AwaitingFrame(worker) | Job::Started(worker) if worker.id == id))
    }

    pub(super) fn finish(&mut self) -> bool {
        let Self::Active(mut run) = std::mem::take(self) else {
            return false;
        };
        run.controls.stop();
        run.hud.hide();
        if let Job::AwaitingFrame(worker) | Job::Started(worker) = run.job {
            worker.join();
        }
        run.clock.stage.exit_requested()
    }
}
