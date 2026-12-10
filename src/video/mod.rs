mod audio;
#[cfg(any(windows, test))]
mod cursor;
mod frame;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "macos")]
pub(crate) use macos::DisplayStream;
#[cfg(windows)]
use windows as platform;

use crate::{
    app::Event,
    model::{Capture, Display},
    recording_stage::Stage,
    settings::{AudioSources, Settings},
    storage,
};
use anyhow::{Context, Result, ensure};
use audio::{Mixer, RATE, SECOND};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tiny_skia::{IntRect, IntSize};
use winit::event_loop::EventLoopProxy;

#[cfg(windows)]
type DisplayId = crate::capture::RecordingDisplay;
#[cfg(target_os = "macos")]
type DisplayId = u32;

pub(crate) struct Target {
    display: DisplayId,
    expected_size: Option<IntSize>,
    selection: Option<IntRect>,
}

impl Target {
    #[cfg(target_os = "macos")]
    pub fn menu_display(display: u32) -> Result<Self> {
        ensure!(display != 0, "Не удалось определить монитор меню");
        Ok(Self {
            display,
            expected_size: None,
            selection: None,
        })
    }

    pub fn at_cursor() -> Result<Self> {
        #[cfg(target_os = "macos")]
        let display = crate::capture::mac_display_at_cursor()?;
        #[cfg(windows)]
        let display = DisplayId::at_cursor()?;
        Ok(Self {
            display,
            expected_size: None,
            selection: None,
        })
    }

    pub fn region(frame: &Capture, rect: IntRect) -> Result<Self> {
        let display = match frame.display.as_ref() {
            #[cfg(target_os = "macos")]
            Some(Display::Mac(id)) => *id,
            #[cfg(windows)]
            Some(Display::Windows(display)) => display.clone(),
            _ => anyhow::bail!("Исходный монитор записи недоступен"),
        };
        Ok(Self {
            display,
            expected_size: IntSize::from_wh(frame.pixels.width(), frame.pixels.height()),
            selection: Some(rect),
        })
    }
}

#[derive(Debug)]
pub(crate) struct Cancelled;
impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Подготовка записи отменена")
    }
}
impl std::error::Error for Cancelled {}

pub(crate) struct Saved {
    pub path: PathBuf,
    pub interrupted: Option<String>,
}

pub(crate) struct Session {
    pub id: u64,
    pub stage: Stage,
    stop: Sender<Instant>,
    worker: JoinHandle<()>,
}

impl Session {
    pub fn start(
        id: u64,
        target: Target,
        settings: &Settings,
        proxy: EventLoopProxy<Event>,
    ) -> Result<Self> {
        let audio = settings.audio;
        let directory = settings.directory.clone();
        Self::spawn(id, move |commands| {
            let result = (|| {
                let folder = Settings::destination(directory)?;
                let (path, interrupted) = storage::save_video(&folder, |path| {
                    record(target, audio, path, &commands, || {
                        let _ = proxy.send_event(Event::VideoStarted(id));
                    })
                })?;
                Ok(Saved { path, interrupted })
            })();
            let _ = proxy.send_event(Event::VideoFinished(id, result));
        })
    }

    fn spawn(id: u64, run: impl FnOnce(Receiver<Instant>) + Send + 'static) -> Result<Self> {
        let (stop, commands) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("liveshot-mp4".into())
            .spawn(move || run(commands))?;
        Ok(Self {
            id,
            stage: Stage::default(),
            stop,
            worker,
        })
    }

    pub fn stop(&mut self, quit: bool) {
        if self.stage.stop(quit) {
            let _ = self.stop.send(Instant::now());
        }
    }

    pub fn take_finished(active: &mut Option<Self>, id: u64) -> Option<Self> {
        active.take_if(|session| session.id == id)
    }

    pub fn join(self) {
        let _ = self.worker.join();
    }
}

fn audio_until(
    writer: &mut platform::Writer,
    mixer: &mut Mixer,
    origin: i64,
    end: i64,
) -> Result<()> {
    let count = end * RATE / SECOND;
    let mut buffer = [[0i16; 2]; 1024];
    while mixer.written < count {
        let start = mixer.written;
        let size = (count - start).min(buffer.len() as i64) as usize;
        mixer.render(origin, &mut buffer[..size]);
        writer.audio(&buffer[..size], start)?;
    }
    Ok(())
}

fn record(
    target: Target,
    audio: AudioSources,
    path: &Path,
    stop: &Receiver<Instant>,
    started: impl FnOnce(),
) -> Result<Option<String>> {
    #[cfg(windows)]
    let _com = platform::Apartment::new()?;
    let mut source = platform::Source::new(target, audio)?;
    let has_audio = audio.microphone || audio.system;
    let mut writer = platform::Writer::new(path, source.frame.size, has_audio)?;
    let mut mixer = Mixer::new(audio);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if stop.try_recv().is_ok() {
            return Err(Cancelled.into());
        }
        if source.poll(&mut mixer)? {
            break;
        }
        ensure!(Instant::now() < deadline, "Не получен первый кадр монитора");
        thread::sleep(Duration::from_millis(5));
    }
    let mut pending = vec![0; source.frame.pixels.len()];
    std::mem::swap(&mut pending, &mut source.frame.pixels);
    let wall = Instant::now();
    let origin = platform::clock();
    let mut pts = 0;
    let mut index = 0;
    let mut started = Some(started);
    let mut interrupted = None;
    let end = loop {
        let next = (index + 1) * SECOND / 30;
        let due = wall + Duration::from_nanos(next as u64 * 100);
        let stopped = match stop.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(at) => Some(at),
            Err(RecvTimeoutError::Disconnected) => Some(Instant::now()),
            Err(RecvTimeoutError::Timeout) => None,
        };
        let update = source.poll(&mut mixer);
        let stopped = stopped.or_else(|| stop.try_recv().ok());
        let now = stopped.unwrap_or_else(Instant::now);
        let elapsed = (now.saturating_duration_since(wall).as_nanos() / 100) as i64;
        index = next_frame_index(index, elapsed);
        let end = if stopped.is_some() {
            elapsed
        } else {
            index * SECOND / 30
        }
        .max(pts + 1);
        writer.video(&pending, pts, end - pts)?;
        if let Some(started) = started.take() {
            started();
        }
        pts = end;
        match update {
            Ok(true) => std::mem::swap(&mut pending, &mut source.frame.pixels),
            Ok(false) => {}
            Err(error) => {
                interrupted = Some(format!("{error:#}"));
                break end;
            }
        }
        if stopped.is_some() {
            break end;
        }
        if has_audio {
            // Endpoint packets arrive in batches after their presentation time.
            audio_until(
                &mut writer,
                &mut mixer,
                origin,
                end.saturating_sub(SECOND / 10),
            )?;
        }
    };
    drop(source);
    let finalize = (|| -> Result<()> {
        if has_audio {
            audio_until(&mut writer, &mut mixer, origin, end)?;
        }
        writer.finish(end)
    })();
    if let Some(reason) = &interrupted {
        finalize.with_context(|| format!("{reason}. Не удалось завершить фрагмент"))?;
    } else {
        finalize?;
    }
    Ok(interrupted)
}

fn next_frame_index(previous: i64, elapsed: i64) -> i64 {
    (previous + 1).max(elapsed * 30 / SECOND)
}
