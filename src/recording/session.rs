use super::write_frames;
use crate::{app::Event, settings::Settings, storage};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
    time::Instant,
};
use winit::event_loop::EventLoopProxy;

pub(crate) struct Session {
    pub id: u64,
    stop: Option<Sender<Instant>>,
    worker: JoinHandle<()>,
}

impl Session {
    pub(super) fn spawn_with_source<R>(
        id: u64,
        size: (u32, u32),
        directory: Option<PathBuf>,
        proxy: EventLoopProxy<Event>,
        open: impl FnOnce() -> Result<R> + Send + 'static,
    ) -> Result<Self>
    where
        R: FnMut(&mut Vec<u8>) -> Result<bool>,
    {
        Self::spawn_worker(id, move |requests| {
            let result = (|| {
                let read_frame = open()?;
                let directory = Settings::destination(directory)?;
                storage::save_gif(&directory, |output| {
                    write_frames(output, size, &requests, read_frame, |first_frame| {
                        let _ = proxy.send_event(Event::GifStarted(id, first_frame));
                    })
                })
            })();
            let _ = proxy.send_event(Event::GifFinished(id, result));
        })
    }

    pub(crate) fn spawn_worker(
        id: u64,
        run: impl FnOnce(mpsc::Receiver<Instant>) + Send + 'static,
    ) -> Result<Self> {
        let (stop, requests) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("liveshot-gif".into())
            .spawn(move || run(requests))
            .context("Не удалось запустить запись GIF")?;
        Ok(Self {
            id,
            stop: Some(stop),
            worker,
        })
    }

    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(Instant::now());
        }
    }

    pub fn join(self) {
        let _ = self.worker.join();
    }
}
