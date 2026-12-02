use crate::model::Point;
use serde::Serialize;
use std::{
    io::{BufWriter, Write},
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

const TRACE_ENV: &str = "LIVESHOT_INTERACTION_TRACE";
static NEXT_FRAME: AtomicU32 = AtomicU32::new(1);
static NEXT_WINDOW: AtomicU32 = AtomicU32::new(1);

#[cfg(windows)]
pub(crate) const MARKER_WIDTH: usize = 32;
#[cfg(windows)]
pub(crate) const MARKER_TAG: u32 = 0xa700_0000;
#[cfg(windows)]
pub(crate) const MARKER_ID_MASK: u32 = 0x00ff_ffff;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InputKind {
    Press,
    Motion,
    Release,
}

pub(crate) struct InputTime {
    ticks: u64,
    tag: usize,
}

impl InputTime {
    pub(crate) fn now() -> Self {
        Self {
            ticks: ticks(),
            #[cfg(windows)]
            tag: unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetMessageExtraInfo() }
                as usize,
            #[cfg(not(windows))]
            tag: 0,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Event {
    Clock {
        frequency: u64,
    },
    CaptureRequested {
        ticks: u64,
    },
    Input {
        ticks: u64,
        tag: usize,
        gesture: u32,
        kind: InputKind,
        x: f32,
        y: f32,
        changed: bool,
    },
    RedrawRequested {
        ticks: u64,
    },
    CompositionStarted {
        ticks: u64,
        frame: u32,
        gesture: u32,
        input_ticks: Option<u64>,
        geometry_ticks: Option<u64>,
    },
    Stage {
        ticks: u64,
        started: u64,
        frame: u32,
        name: &'static str,
    },
    BufferAcquired {
        ticks: u64,
        started: u64,
        frame: u32,
        age: u8,
    },
    Presented {
        ticks: u64,
        started: u64,
        frame: u32,
        reason: &'static str,
        copied_pixels: u64,
        ok: bool,
    },
}

pub(crate) struct Trace {
    directory: PathBuf,
    window: u32,
    events: Vec<Event>,
    gesture: u32,
    last_input: Option<u64>,
    last_geometry: Option<u64>,
    frame: u32,
    #[cfg(windows)]
    marker: bool,
}

impl Trace {
    pub(super) fn from_env() -> Option<Self> {
        Some(Self {
            directory: std::env::var_os(TRACE_ENV)?.into(),
            window: NEXT_WINDOW.fetch_add(1, Ordering::Relaxed),
            events: vec![Event::Clock {
                frequency: frequency(),
            }],
            gesture: 0,
            last_input: None,
            last_geometry: None,
            frame: 0,
            #[cfg(windows)]
            marker: std::env::var_os("LIVESHOT_INTERACTION_MARKER").is_some(),
        })
    }

    pub(crate) fn capture_time() -> Option<u64> {
        std::env::var_os(TRACE_ENV).map(|_| ticks())
    }

    pub(crate) fn capture_requested(&mut self, ticks: u64) {
        self.events.push(Event::CaptureRequested { ticks });
    }

    pub(crate) fn input(&mut self, time: InputTime, kind: InputKind, point: Point, changed: bool) {
        if matches!(kind, InputKind::Press) {
            self.gesture += 1;
            self.last_geometry = None;
        }
        self.last_input = Some(time.ticks);
        if changed {
            self.last_geometry = Some(time.ticks);
        }
        self.events.push(Event::Input {
            ticks: time.ticks,
            tag: time.tag,
            gesture: self.gesture,
            kind,
            x: point.x,
            y: point.y,
            changed,
        });
    }

    pub(crate) fn redraw_requested(&mut self) {
        self.events.push(Event::RedrawRequested { ticks: ticks() });
    }

    pub(super) fn composition_started(&mut self) {
        self.frame = NEXT_FRAME.fetch_add(1, Ordering::Relaxed);
        self.events.push(Event::CompositionStarted {
            ticks: ticks(),
            frame: self.frame,
            gesture: self.gesture,
            input_ticks: self.last_input,
            geometry_ticks: self.last_geometry,
        });
    }

    pub(super) fn buffer_acquired(&mut self, started: u64, age: u8) {
        self.events.push(Event::BufferAcquired {
            ticks: ticks(),
            started,
            frame: self.frame,
            age,
        });
    }

    pub(crate) fn stage(&mut self, name: &'static str, started: u64, ticks: u64) {
        self.events.push(Event::Stage {
            ticks,
            started,
            frame: self.frame,
            name,
        });
    }

    pub(super) fn presented(
        &mut self,
        started: u64,
        reason: &'static str,
        copied_pixels: u64,
        ok: bool,
    ) {
        self.events.push(Event::Presented {
            ticks: ticks(),
            started,
            frame: self.frame,
            reason,
            copied_pixels,
            ok,
        });
    }

    #[cfg(windows)]
    pub(super) fn stamp_frame(&self, buffer: &mut [u32], width: usize) -> Option<softbuffer::Rect> {
        if !self.marker || width < MARKER_WIDTH {
            return None;
        }
        // The probe samples this row from the composed desktop using DXGI.
        let marker = MARKER_TAG | (self.frame & MARKER_ID_MASK);
        for (index, pixel) in buffer[..MARKER_WIDTH].iter_mut().enumerate() {
            *pixel = if marker & (1 << index) == 0 {
                0x0000_0000
            } else {
                0x00ff_ffff
            };
        }
        Some(softbuffer::Rect {
            x: 0,
            y: 0,
            width: std::num::NonZeroU32::new(MARKER_WIDTH as u32)?,
            height: std::num::NonZeroU32::MIN,
        })
    }

    #[cfg(not(windows))]
    pub(super) fn stamp_frame(&self, _: &mut [u32], _: usize) -> Option<softbuffer::Rect> {
        None
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        let result = (|| -> anyhow::Result<()> {
            let file = self.directory.join(format!(
                "editor-{}-{}.jsonl",
                std::process::id(),
                self.window
            ));
            let mut trace = tempfile::NamedTempFile::new_in(&self.directory)?;
            {
                let mut writer = BufWriter::new(trace.as_file_mut());
                for event in &self.events {
                    serde_json::to_writer(&mut writer, event)?;
                    writer.write_all(b"\n")?;
                }
                writer.flush()?;
            }
            trace.persist_noclobber(file)?;
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("Interaction trace: {error:#}");
        }
    }
}

#[cfg(windows)]
pub(crate) fn ticks() -> u64 {
    let mut counter = 0;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut counter) };
    counter as u64
}

#[cfg(windows)]
pub(crate) fn frequency() -> u64 {
    let mut frequency = 0;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut frequency) };
    frequency as u64
}

#[cfg(not(windows))]
pub(crate) fn ticks() -> u64 {
    use std::{sync::OnceLock, time::Instant};
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[cfg(not(windows))]
fn frequency() -> u64 {
    1_000_000_000
}
