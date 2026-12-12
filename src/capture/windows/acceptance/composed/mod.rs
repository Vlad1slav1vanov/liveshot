mod desktop;
mod input;
mod metrics;
mod observer;
use self::{
    desktop::Mode,
    input::{Mouse, Scenario},
    metrics::Measurements,
    observer::Observer,
};
use super::private_working_set_of;
use crate::window::interaction_trace::frequency;
use anyhow::{Context, Result, ensure};
use std::{
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::{
            FindWindowW, GetClientRect, GetCursorPos, GetForegroundWindow,
            GetWindowThreadProcessId, PostMessageW, SetCursorPos, SetForegroundWindow, WM_CLOSE,
            WindowFromPoint,
        },
    },
};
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
