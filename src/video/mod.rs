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
    app::{Event, result::Preview},
    model::{Capture, Display},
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
    #[cfg(windows)]
    pub fn menu_display(display: crate::capture::RecordingDisplay) -> Result<Self> {
        Ok(Self {
            display,
            expected_size: None,
            selection: None,
        })
    }

    pub(crate) fn monitor_id(&self) -> usize {
        #[cfg(target_os = "macos")]
        {
            self.display as usize
        }
        #[cfg(windows)]
        {
            self.display.identity().0
        }
    }

    pub(crate) fn selection(&self) -> Option<IntRect> {
        self.selection
    }

    pub(crate) fn fix_display_size(&mut self, size: IntSize) -> Result<()> {
        ensure!(
            self.expected_size.is_none_or(|old| old == size),
            "Изменился размер дисплея"
        );
        self.expected_size = Some(size);
        Ok(())
    }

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
    pub preview: Option<Preview>,
}

pub(crate) struct Session {
    pub id: u64,
    stop: Option<Sender<Instant>>,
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
        let show_cursor = settings.show_cursor;
        let directory = settings.directory.clone();
        Self::spawn(id, move |commands| {
            let result = (|| {
                let folder = Settings::destination(directory)?;
                let (path, (interrupted, preview)) = storage::save_video(&folder, |path| {
                    record(target, audio, show_cursor, path, &commands, |first| {
                        let _ = proxy.send_event(Event::VideoStarted(id, first));
                    })
                })?;
                Ok(Saved {
                    path,
                    interrupted,
                    preview,
                })
            })();
            let _ = proxy.send_event(Event::VideoFinished(id, result));
        })
    }

    pub(crate) fn spawn(
        id: u64,
        run: impl FnOnce(Receiver<Instant>) + Send + 'static,
    ) -> Result<Self> {
        let (stop, commands) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("liveshot-mp4".into())
            .spawn(move || run(commands))?;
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

fn check_cancelled(stop: &Receiver<Instant>) -> Result<()> {
    if matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        Ok(())
    } else {
        Err(Cancelled.into())
    }
}

fn wait_for_picture(
    stop: &Receiver<Instant>,
    deadline: Instant,
    mut poll: impl FnMut() -> Result<bool>,
) -> Result<Instant> {
    loop {
        check_cancelled(stop)?;
        let frame = poll();
        let now = Instant::now();
        check_cancelled(stop)?;
        if frame? {
            return Ok(now);
        }
        ensure!(now < deadline, "Не получен первый кадр монитора");
        let interval = (deadline - now).min(Duration::from_millis(5));
        if !matches!(stop.recv_timeout(interval), Err(RecvTimeoutError::Timeout)) {
            return Err(Cancelled.into());
        }
    }
}

fn record(
    target: Target,
    audio: AudioSources,
    show_cursor: bool,
    path: &Path,
    stop: &Receiver<Instant>,
    started: impl FnOnce(Instant),
) -> Result<(Option<String>, Option<Preview>)> {
    check_cancelled(stop)?;
    #[cfg(windows)]
    let _com = platform::Apartment::new()?;
    let mut source = platform::Source::new(target, audio, show_cursor)?;
    check_cancelled(stop)?;
    let has_audio = audio.microphone || audio.system;
    let mut writer = platform::Writer::new(path, source.frame.size, has_audio)?;
    let mut mixer = Mixer::new(audio);
    let deadline = Instant::now() + Duration::from_secs(8);
    let wall = wait_for_picture(stop, deadline, || source.poll(&mut mixer))?;
    let origin = platform::clock();
    started(wall);
    let size = source.frame.size;
    let thumbnail = preview_frame(&source.frame);
    let mut pending = vec![0; source.frame.pixels.len()];
    std::mem::swap(&mut pending, &mut source.frame.pixels);
    let mut pts = 0;
    let mut index = 0;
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
    let preview = thumbnail.map(|frame| Preview {
        frame,
        size: (size.width(), size.height()),
        duration: Duration::from_nanos(end as u64 * 100),
    });
    Ok((interrupted, preview))
}

// Keep only a reduced copy of the first frame while the encoder owns the video.
fn preview_frame(frame: &frame::Frame) -> Option<tiny_skia::Pixmap> {
    let (w, h) = (frame.size.width(), frame.size.height());
    let scale = (160. / w as f64).min(90. / h as f64).min(1.);
    let width = ((w as f64 * scale).round() as u32).max(1);
    let height = ((h as f64 * scale).round() as u32).max(1);
    let mut image = tiny_skia::Pixmap::new(width, height)?;
    for (row, pixels) in image
        .data_mut()
        .chunks_exact_mut(4 * width as usize)
        .enumerate()
    {
        let y = row * h as usize / height as usize;
        for (col, out) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = col * w as usize / width as usize;
            let p = (y * w as usize + x) * 4;
            out.copy_from_slice(&[
                frame.pixels[p + 2],
                frame.pixels[p + 1],
                frame.pixels[p],
                255,
            ]);
        }
    }
    Some(image)
}

fn next_frame_index(previous: i64, elapsed: i64) -> i64 {
    (previous + 1).max(elapsed * 30 / SECOND)
}
