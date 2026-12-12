use super::desktop::{Desktop, DesktopFrame, Mode};
use anyhow::{Context, Result};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
pub(super) struct Observer {
    stop: Arc<AtomicBool>,
    pub(super) latest: Arc<AtomicU32>,
    thread: Option<JoinHandle<Result<Vec<DesktopFrame>>>>,
}

impl Observer {
    pub(super) fn start() -> Result<(Self, Mode)> {
        let stop = Arc::new(AtomicBool::new(false));
        let latest = Arc::new(AtomicU32::new(0));
        let (ready, mode) = mpsc::sync_channel(1);
        let thread = thread::spawn({
            let stop = stop.clone();
            let latest = latest.clone();
            move || {
                let desktop = match Desktop::primary() {
                    Ok(desktop) => desktop,
                    Err(error) => {
                        ready.send(Err(error))?;
                        return Ok(Vec::new());
                    }
                };
                ready.send(Ok(desktop.mode))?;
                let mut frames = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    if let Some(frame) = desktop.next()? {
                        if let Some(marker) = frame.marker {
                            latest.store(marker, Ordering::Relaxed);
                        }
                        frames.push(frame);
                    }
                }
                Ok(frames)
            }
        });
        let observer = Self {
            stop,
            latest,
            thread: Some(thread),
        };
        Ok((observer, mode.recv()??))
    }

    pub(super) fn finish(&mut self) -> Result<Vec<DesktopFrame>> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread
            .take()
            .context("Desktop observer already stopped")?
            .join()
            .map_err(|_| anyhow::anyhow!("Desktop observer panicked"))?
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = self.finish();
        }
    }
}
