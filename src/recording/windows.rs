use super::write_frames;
use crate::{app::Event, capture::RecordingRegion, settings::Settings, storage};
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
    pub fn spawn(
        id: u64,
        region: RecordingRegion,
        directory: Option<PathBuf>,
        proxy: EventLoopProxy<Event>,
    ) -> Result<Self> {
        let (stop, requests) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("liveshot-gif".into())
            .spawn(move || {
                let result = (|| {
                    let size = (region.width(), region.height());
                    let mut source = region.open()?;
                    let directory = Settings::destination(directory)?;
                    storage::save_gif(&directory, |output| {
                        write_frames(
                            output,
                            size,
                            &requests,
                            |pixels| source.read_frame(pixels),
                            || {
                                let _ = proxy.send_event(Event::GifStarted(id));
                            },
                        )
                    })
                })();
                let _ = proxy.send_event(Event::GifFinished(id, result));
            })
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
