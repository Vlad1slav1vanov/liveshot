mod desktop;
mod metrics;

use self::{
    desktop::{Desktop, DesktopFrame, Mode},
    metrics::{Measurements, Phase, Sample},
};
use super::private_working_set_of;
use crate::window::interaction_trace::{frequency, ticks};
use anyhow::{Context, Result, ensure};
use std::{
    mem::size_of,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput,
        },
        WindowsAndMessaging::{
            FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
            GetWindowThreadProcessId, PostMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetCursorPos, SetForegroundWindow, WM_CLOSE,
            WindowFromPoint,
        },
    },
};

const SETTLE: Duration = Duration::from_millis(120);

struct Observer {
    stop: Arc<AtomicBool>,
    latest: Arc<AtomicU32>,
    thread: Option<JoinHandle<Result<Vec<DesktopFrame>>>>,
}

impl Observer {
    fn start() -> Result<(Self, Mode)> {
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

    fn finish(&mut self) -> Result<Vec<DesktopFrame>> {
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

struct EditorProcess {
    child: Child,
    origin: POINT,
}

impl Drop for EditorProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        unsafe { SetCursorPos(self.origin.x, self.origin.y) };
    }
}

struct Mouse {
    viewport: RECT,
    hwnd: HWND,
    tag: usize,
    held: bool,
}

impl Mouse {
    fn new() -> Self {
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        Self {
            viewport: RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            hwnd: std::ptr::null_mut(),
            tag: 0x4c53_0000,
            held: false,
        }
    }

    fn button(&mut self, phase: Phase) -> Result<Sample> {
        let flags = match phase {
            Phase::Press => MOUSEEVENTF_LEFTDOWN,
            Phase::Release => MOUSEEVENTF_LEFTUP,
            Phase::Move => anyhow::bail!("A move needs coordinates"),
        };
        let sample = self.send(phase, 0, 0, flags, false)?;
        self.held = phase == Phase::Press;
        Ok(sample)
    }

    fn move_to(&mut self, (x, y): (i32, i32), changed: bool) -> Result<Sample> {
        let normalize = |pixel, first, last| {
            ((f64::from(pixel - first) + 0.5) * 65536. / f64::from(last - first)) as i32
        };
        let mut sample = self.send(
            Phase::Move,
            normalize(x, self.viewport.left, self.viewport.right),
            normalize(y, self.viewport.top, self.viewport.bottom),
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            changed,
        )?;
        sample.point = Some((x, y));
        Ok(sample)
    }

    fn send(
        &mut self,
        phase: Phase,
        x: i32,
        y: i32,
        dw_flags: u32,
        changed: bool,
    ) -> Result<Sample> {
        ensure!(
            unsafe { GetForegroundWindow() } == self.hwnd,
            "Liveshot lost foreground focus"
        );
        self.tag += 1;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: x,
                    dy: y,
                    dwFlags: dw_flags,
                    dwExtraInfo: self.tag,
                    ..Default::default()
                },
            },
        };
        let sent = ticks();
        ensure!(
            unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1,
            "SendInput failed"
        );
        Ok(Sample {
            ticks: sent,
            tag: self.tag,
            phase,
            changed,
            point: None,
        })
    }

    fn drag(&mut self, start: (i32, i32), end: (i32, i32)) -> Result<()> {
        self.move_to(start, false)?;
        thread::sleep(SETTLE);
        self.button(Phase::Press)?;
        self.move_to(end, true)?;
        thread::sleep(SETTLE);
        self.button(Phase::Release)?;
        thread::sleep(SETTLE);
        Ok(())
    }

    fn click(&mut self, point: (i32, i32)) -> Result<()> {
        self.move_to(point, false)?;
        thread::sleep(SETTLE);
        self.button(Phase::Press)?;
        self.button(Phase::Release)?;
        thread::sleep(SETTLE);
        Ok(())
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        if self.held {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_LEFTUP,
                        ..Default::default()
                    },
                },
            };
            unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scenario {
    Select,
    Resize,
    Arrow,
    Box,
    Pen,
}

impl Scenario {
    fn start(self, mode: Mode) -> (i32, i32) {
        match self {
            Self::Select => self.point(mode, 0.12, 0.17),
            Self::Resize => self.point(mode, 0.77, 0.72),
            Self::Arrow | Self::Box => self.point(mode, 0.24, 0.32),
            Self::Pen => self.point(mode, 0.48, 0.51),
        }
    }

    fn point(self, mode: Mode, x: f64, y: f64) -> (i32, i32) {
        (
            (x * f64::from(mode.width)).round() as i32,
            (y * f64::from(mode.height)).round() as i32,
        )
    }

    fn position(self, mode: Mode, t: f64, fraction: f64) -> (i32, i32) {
        let (x, y) = match self {
            Self::Select => (0.16 + 0.61 * fraction, 0.21 + 0.52 * fraction),
            Self::Resize => (
                0.77 + 0.18 * (fraction * 5.).sin(),
                0.72 + 0.13 * (fraction * 7.).sin(),
            ),
            Self::Arrow | Self::Box => (0.25 + 0.45 * fraction, 0.33 + 0.32 * fraction),
            Self::Pen => (0.48 + 0.25 * (t * 6.).sin(), 0.51 + 0.17 * (t * 9.).sin()),
        };
        self.point(mode, x, y)
    }

    fn prepare(self, mouse: &mut Mouse, mode: Mode, scale: f64) -> Result<()> {
        if self == Self::Select {
            return Ok(());
        }
        let anchor = Self::Select.start(mode);
        let corner = Self::Resize.start(mode);
        mouse.drag(anchor, corner)?;
        if self == Self::Resize {
            return Ok(());
        }
        let selection = tiny_skia::Rect::from_ltrb(
            anchor.0 as f32,
            anchor.1 as f32,
            corner.0 as f32,
            corner.1 as f32,
        )
        .context("invalid benchmark selection")?;
        use crate::editor::Tool;
        let tool = |tool| {
            crate::window::tool_center(selection, mode.width, mode.height, scale as f32, tool)
                .context("missing benchmark tool")
        };
        mouse.click(tool(Tool::Arrow)?)?;
        mouse.drag(self.point(mode, 0.23, 0.25), self.point(mode, 0.42, 0.28))?;
        mouse.click(tool(Tool::Box)?)?;
        mouse.drag(self.point(mode, 0.33, 0.52), self.point(mode, 0.46, 0.62))?;
        match self {
            Self::Arrow => mouse.click(tool(Tool::Arrow)?),
            Self::Pen => mouse.click(tool(Tool::Pen)?),
            _ => Ok(()),
        }
    }

    fn record(
        self,
        mouse: &mut Mouse,
        mode: Mode,
        hz: u32,
        duration: Duration,
    ) -> Result<Vec<Sample>> {
        let mut previous = self.start(mode);
        mouse.move_to(previous, false)?;
        thread::sleep(SETTLE);
        let count = (duration.as_secs_f64() * f64::from(hz)).round() as u32;
        let mut samples = Vec::with_capacity(count as usize + 2);
        samples.push(mouse.button(Phase::Press)?);
        let start = Instant::now();
        for index in 1..=count {
            let seconds = f64::from(index) / f64::from(hz);
            let target = start + Duration::from_secs_f64(seconds);
            let margin = Duration::from_micros(450);
            if let Some(wait) = target.checked_duration_since(Instant::now()) {
                thread::sleep(wait.saturating_sub(margin));
            }
            while Instant::now() < target {
                std::hint::spin_loop();
            }
            let point = self.position(mode, seconds, f64::from(index) / f64::from(count));
            samples.push(mouse.move_to(point, point != previous)?);
            previous = point;
        }
        samples.push(mouse.button(Phase::Release)?);
        thread::sleep(SETTLE);
        Ok(samples)
    }
}

fn when<T>(description: &str, mut check: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(result) = check()? {
            return Ok(result);
        }
        ensure!(
            Instant::now() < deadline,
            "Timed out waiting for {description}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn editor_window(pid: u32, mode: Mode) -> Option<HWND> {
    unsafe {
        let hwnd = FindWindowW(
            std::ptr::null(),
            windows::core::w!("Liveshot · Область").as_ptr(),
        );
        let mut owner = 0;
        let mut rect = RECT::default();
        GetWindowThreadProcessId(hwnd, &mut owner);
        (owner == pid
            && GetClientRect(hwnd, &mut rect) != 0
            && rect.right == mode.width
            && rect.bottom == mode.height)
            .then_some(hwnd)
    }
}

#[test]
#[ignore = "uses the foreground desktop and sends mouse input; requires LIVESHOT_BENCHMARK_EXE"]
fn windows_composed_editor_benchmark() -> Result<()> {
    let exe = PathBuf::from(
        std::env::var_os("LIVESHOT_BENCHMARK_EXE")
            .context("Set LIVESHOT_BENCHMARK_EXE to the release executable")?,
    );
    ensure!(exe.is_file(), "The Liveshot executable is missing");
    let hz: u32 = std::env::var("LIVESHOT_BENCHMARK_HZ")
        .unwrap_or_else(|_| "500".to_owned())
        .parse()?;
    let repeats: u32 = std::env::var("LIVESHOT_BENCHMARK_REPEATS")
        .unwrap_or_else(|_| "20".to_owned())
        .parse()?;
    ensure!(
        repeats > 0 && hz <= 2000,
        "Use at least one repeat and at most 2000 input Hz"
    );
    let only = std::env::var("LIVESHOT_BENCHMARK_CASE").ok();
    let cases: Vec<_> = [
        Scenario::Select,
        Scenario::Resize,
        Scenario::Arrow,
        Scenario::Box,
        Scenario::Pen,
    ]
    .into_iter()
    .filter(|case| {
        only.as_ref()
            .is_none_or(|only| format!("{case:?}").eq_ignore_ascii_case(only))
    })
    .collect();
    ensure!(
        !cases.is_empty(),
        "Choose select, resize, arrow, box or pen"
    );

    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (mut observer, mode) = Observer::start()?;
    let refresh = frequency() as f64 / mode.period as f64;
    ensure!(
        f64::from(hz) > refresh,
        "Input rate must exceed display refresh"
    );
    println!(
        "{}x{} refresh={refresh:.3} Hz input={hz} Hz repeats={repeats}",
        mode.width, mode.height
    );
    let temporary = tempfile::tempdir()?;
    let directory = std::env::var_os("LIVESHOT_BENCHMARK_OUT").map(PathBuf::from);
    let directory = directory.as_deref().unwrap_or_else(|| temporary.path());
    ensure!(directory.is_dir(), "The trace directory must exist");
    let mut origin = POINT::default();
    ensure!(
        unsafe { GetCursorPos(&mut origin) } != 0,
        "GetCursorPos failed"
    );
    ensure!(
        unsafe { SetCursorPos(mode.width / 2, mode.height / 2) } != 0,
        "Cannot move cursor to the primary display"
    );
    let mut app = EditorProcess {
        child: Command::new(&exe)
            .arg("area")
            .env("LIVESHOT_INTERACTION_TRACE", directory)
            .env("LIVESHOT_INTERACTION_MARKER", "1")
            .spawn()?,
        origin,
    };
    let pid = app.child.id();
    let mut mouse = Mouse::new();
    let mut run = 0;
    let mut captured = Vec::new();
    let process = app.child.as_raw_handle();
    for case in cases {
        for repeat in 0..repeats {
            let preceding = observer.latest.load(Ordering::Relaxed);
            if run != 0 {
                let forwarded = Command::new(&exe).arg("area").status()?;
                ensure!(forwarded.success(), "Could not open the editor again");
            }
            mouse.hwnd = when(
                "the capture editor window (exit any other Liveshot first)",
                || {
                    ensure!(
                        app.child.try_wait()?.is_none(),
                        "The benchmark Liveshot instance exited"
                    );
                    Ok(editor_window(pid, mode))
                },
            )?;
            if unsafe { GetForegroundWindow() } != mouse.hwnd {
                unsafe { SetForegroundWindow(mouse.hwnd) };
            }
            when(
                "the composed marker at the top-left of the capture editor",
                || {
                    let ready = observer.latest.load(Ordering::Relaxed);
                    let visible = ready != 0 && (ready != preceding || run == 0);
                    ensure!(
                        unsafe { WindowFromPoint(POINT { x: 32, y: 1 }) } == mouse.hwnd,
                        "The benchmark editor must be unobstructed on the primary display"
                    );
                    Ok(visible.then_some(()))
                },
            )?;
            run += 1;
            let dpi = unsafe { GetDpiForWindow(mouse.hwnd) };
            ensure!(dpi != 0, "Cannot read editor DPI");
            println!("{case:?} {}/{} dpi={dpi}", repeat + 1, repeats);
            case.prepare(&mut mouse, mode, f64::from(dpi) / 96.)?;
            let duration = if repeat == 0 && case == Scenario::Pen {
                Duration::from_secs(30)
            } else if repeat == 0 {
                Duration::from_millis(1500)
            } else {
                Duration::from_millis(160)
            };
            let samples = case.record(&mut mouse, mode, hz, duration)?;
            let observed_peak = private_working_set_of(process)?;
            println!(
                "  observed_editor_private_working_set={} KiB",
                observed_peak / 1024
            );
            ensure!(
                unsafe { PostMessageW(mouse.hwnd, WM_CLOSE, 0, 0) } != 0,
                "Could not close the capture editor"
            );
            let path = trace_path(directory, pid, run);
            when("the finished trace", || Ok(path.is_file().then_some(())))?;
            std::fs::write(
                directory.join(format!("input-{pid}-{run}.json")),
                serde_json::to_vec(&samples)?,
            )?;
            captured.push((case, repeat, path, samples));
        }
    }
    let frames = observer.finish()?;
    let mut records: Vec<DesktopRecord> = frames
        .iter()
        .map(|frame| DesktopRecord {
            ticks: frame.ticks,
            marker: frame.marker,
            accumulated: frame.accumulated,
        })
        .collect();
    records.sort_by_key(|frame| frame.ticks);
    std::fs::write(
        directory.join(format!("desktop-{pid}.json")),
        serde_json::to_vec(&records)?,
    )?;
    let mut summary = Measurements::default();
    for (index, (case, repeat, path, samples)) in captured.iter().enumerate() {
        summary.include(path, samples, &frames, mode, *repeat == 0)?;
        if (index + 1) % repeats as usize == 0 {
            summary.report(&format!("{case:?}"));
            summary = Measurements::default();
        }
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct DesktopRecord {
    ticks: u64,
    marker: Option<u32>,
    accumulated: u32,
}

fn trace_path(directory: &Path, pid: u32, run: u32) -> PathBuf {
    directory.join(format!("editor-{pid}-{run}.jsonl"))
}
