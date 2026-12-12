use super::{Format, Saved};
use anyhow::{Context, Result};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::Instant,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionId {
    pub number: u64,
    pub format: Format,
}

pub(crate) struct Worker {
    pub id: SessionId,
    stop: Option<Sender<Instant>>,
    thread: JoinHandle<()>,
}

impl Worker {
    pub(crate) fn spawn(
        id: SessionId,
        run: impl FnOnce(Receiver<Instant>) -> Result<Saved> + Send + 'static,
        finish: impl FnOnce(SessionId, Result<Saved>) + Send + 'static,
    ) -> Result<Self> {
        let name = match id.format {
            Format::Gif => "liveshot-gif",
            Format::Mp4 => "liveshot-mp4",
        };
        let (stop, commands) = mpsc::channel();
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // All encoder state is owned by run and discarded on unwind.
                // Always notify the event loop so a failed session can be retried.
                let result = catch_unwind(AssertUnwindSafe(|| run(commands)))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Поток записи аварийно завершился")));
                finish(id, result);
            })
            .context("Не удалось запустить поток записи")?;
        Ok(Self {
            id,
            stop: Some(stop),
            thread,
        })
    }

    pub(crate) fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(Instant::now());
        }
    }

    pub(crate) fn join(self) {
        // Closing the command channel is also a shutdown signal.
        drop(self.stop);
        let _ = self.thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: SessionId = SessionId {
        number: 7,
        format: Format::Mp4,
    };

    #[test]
    fn old_worker_result_cannot_take_a_retried_session_and_stops_are_coalesced() {
        let (tx, rx) = mpsc::channel();
        let mut active = Some(
            Worker::spawn(
                ID,
                |commands| {
                    commands.recv()?;
                    assert!(commands.recv().is_err());
                    anyhow::bail!("stopped")
                },
                move |id, recorded| tx.send((id, recorded.unwrap_err().to_string())).unwrap(),
            )
            .unwrap(),
        );
        let old = SessionId { number: 6, ..ID };
        assert!(active.take_if(|session| session.id == old).is_none());
        let session = active.as_mut().unwrap();
        session.stop();
        session.stop();
        active.unwrap().join();
        assert_eq!(rx.try_recv().unwrap(), (ID, "stopped".into()));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn closing_channel_and_panicking_worker_both_report_completion() {
        for crash in [true, false] {
            let (tx, rx) = mpsc::channel();
            let worker = Worker::spawn(
                ID,
                move |commands| {
                    assert!(commands.recv().is_err());
                    if crash {
                        panic!("test worker failure");
                    }
                    anyhow::bail!("disconnected")
                },
                move |_, result| tx.send(result.unwrap_err().to_string()).unwrap(),
            )
            .unwrap();
            worker.join();
            let message = rx.try_recv().unwrap();
            assert_eq!(
                message,
                if crash {
                    "Поток записи аварийно завершился"
                } else {
                    "disconnected"
                }
            );
        }
    }
}
