//! Native acceptance probes using a generated DIB and a private desktop.
//! No global input or desktop switch is required.
mod composed;
mod drag;

use super::{Dib, copy_rect};
use crate::{
    editor::{EditAction, Editor, Tool},
    model::Point,
    storage,
    window::WindowUi,
};
use anyhow::{Context, Result, ensure};
use std::{io, mem::size_of, ptr::null, time::Instant};
use tiny_skia::{IntRect, IntSize, Pixmap};
use windows_sys::Win32::{
    Foundation::{HANDLE, RECT},
    Graphics::Gdi::{BLACKNESS, PatBlt},
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS,
            DESKTOP_WRITEOBJECTS, GetThreadDesktop, SetThreadDesktop,
        },
        Threading::{GetCurrentProcess, GetCurrentThreadId},
    },
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
    window::{Window, WindowId},
};

fn private_working_set() -> Result<usize> {
    private_working_set_of(unsafe { GetCurrentProcess() })
}

fn private_working_set_of(process: HANDLE) -> Result<usize> {
    let len = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    let mut info = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: len,
        ..Default::default()
    };
    if unsafe { K32GetProcessMemoryInfo(process, (&raw mut info).cast(), len) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(info.PrivateWorkingSetSize)
}

fn cycle(el: &ActiveEventLoop, size: IntSize, rounds: usize) -> Result<()> {
    let fixture = Dib::new(std::ptr::null_mut(), size)?;
    let (w, h) = (size.width() as i32, size.height() as i32);
    ensure!(
        unsafe { PatBlt(fixture.dc, 0, 0, w, h, BLACKNESS) } != 0,
        "PatBlt"
    );

    let dir = tempfile::tempdir()?;
    let mut times = Vec::new();
    let mut peak = 0;

    for _ in 0..rounds {
        let start = Instant::now();
        let frame = copy_rect(
            fixture.dc,
            RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
        )?;
        let attrs = crate::window::capture_attributes(
            Window::default_attributes().with_visible(false),
            &frame,
        )?;
        let mut editor = Editor::new(frame);
        let window = el.create_window(attrs)?;
        let mut ui = WindowUi::from_window(window)?;
        ui.present_editor(&editor, "")?;
        times.push(start.elapsed().as_secs_f64() * 1000.);

        let at = Point::new((w - 820) as f32, (h - 580) as f32);
        editor.press(at, 6.);
        editor.motion(Point::new(at.x + 350., at.y + 250.));
        ui.present_editor(&editor, "")?;
        editor.release(Point::new(at.x + 600., at.y + 400.));
        ui.present_editor(&editor, "")?;

        let image = editor.export(&mut ui.fonts).context("empty crop")?;
        ensure!(
            (image.width(), image.height()) == (600, 400),
            "incorrect physical crop"
        );
        storage::save(dir.path(), &image)?;
        peak = peak.max(private_working_set()?);
    }

    let first = times.remove(0);
    times.sort_by(f64::total_cmp);
    if times.len() == 20 {
        println!(
            "{w}×{h}: first={first:.2} ms median={:.2} ms p95={:.2} ms observed_peak={} KiB",
            (times[9] + times[10]) / 2.,
            times[18],
            peak / 1024
        );
    } else {
        println!(
            "{w}×{h}: first={first:.2} ms observed_peak={} KiB",
            peak / 1024
        );
    }
    Ok(())
}

fn verify_editor_flow(el: &ActiveEventLoop) -> Result<()> {
    let fixture = Dib::new(std::ptr::null_mut(), IntSize::from_wh(960, 720).unwrap())?;
    ensure!(
        unsafe { PatBlt(fixture.dc, 0, 0, 960, 720, BLACKNESS) } != 0,
        "PatBlt"
    );
    let frame = copy_rect(
        fixture.dc,
        RECT {
            right: 960,
            bottom: 720,
            ..RECT::default()
        },
    )?;
    let attrs =
        crate::window::capture_attributes(Window::default_attributes().with_active(false), &frame)?;
    let mut ui = WindowUi::from_window(el.create_window(attrs)?)?;
    let mut editor = Editor::new(frame);
    ui.present_editor(&editor, "")?;

    editor.press(Point::new(65., 75.), 6.);
    editor.motion(Point::new(260., 220.));
    ui.present_editor(&editor, "")?;
    let corner = Point::new(430., 300.);
    editor.motion(corner);
    ui.verify_native_repaint(&editor)?;
    editor.release(corner);
    ui.present_editor(&editor, "")?;

    editor.apply(EditAction::Tool(Tool::Select));
    editor.press(corner, 6.);
    editor.motion(Point::new(510., 400.));
    ui.verify_native_replacement_buffer(&editor)?;
    editor.release(Point::new(665., 475.));
    ui.present_editor(&editor, "")?;
    let crop = IntRect::from_xywh(65, 75, 600, 400).unwrap();
    ensure!(
        editor.rect == Some(crop),
        "Incorrect physical selection after resize"
    );

    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(130., 151.), 6.);
    editor.motion(Point::new(220., 151.));
    ui.present_editor(&editor, "")?;
    editor.release(Point::new(290., 151.));
    ui.present_editor(&editor, "")?;
    let arrow = editor
        .export(&mut ui.fonts)
        .context("missing arrow export")?;
    ensure!(
        arrow
            .pixel(224, 76)
            .is_some_and(|p| p.red() == 242 && p.green() == 65),
        "Arrow tip at the wrong export coordinate"
    );

    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(300., 260.), 6.);
    editor.motion(Point::new(365., 290.));
    ui.present_editor(&editor, "")?;
    editor.release(Point::new(380., 325.));
    ui.present_editor(&editor, "")?;
    ensure!(
        editor.export(&mut ui.fonts).as_ref() != Some(&arrow),
        "Missing pen stroke"
    );

    editor.undo();
    ui.present_editor(&editor, "")?;
    let export = editor
        .export(&mut ui.fonts)
        .context("missing export after undo")?;
    let dir = tempfile::tempdir()?;
    let file = storage::save(dir.path(), &export)?;
    let png = Pixmap::load_png(file)?;
    ensure!(
        (png.width(), png.height()) == (600, 400) && png == arrow,
        "PNG differs after undo"
    );
    editor.undo();
    ensure!(
        editor.export(&mut ui.fonts) == editor.frame.pixels.clone_rect(crop),
        "Source pixels changed after undo"
    );
    println!(
        "Verified native repaint, surface replacement, resize, annotation, undo and 600x400 PNG"
    );
    Ok(())
}

#[derive(Default)]
struct Probe(Option<Result<()>>);
impl ApplicationHandler for Probe {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.0 = Some((|| {
            cycle(el, IntSize::from_wh(1920, 1080).unwrap(), 21)?;
            std::thread::sleep(std::time::Duration::from_secs(30));
            println!("30 s after 1080p: {} KiB", private_working_set()? / 1024);
            cycle(el, IntSize::from_wh(3840, 2160).unwrap(), 1)
        })());
        el.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[test]
#[ignore = "run separately in release mode for comparable Windows measurements"]
fn isolated_windows_editor_benchmark() -> Result<()> {
    let title: Vec<_> = format!("Liveshot-test-{}", std::process::id())
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe {
        let original = GetThreadDesktop(GetCurrentThreadId());
        let access = DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
        let desktop = CreateDesktopW(title.as_ptr(), null(), null(), 0, access, null());
        ensure!(
            !desktop.is_null(),
            "CreateDesktopW: {}",
            io::Error::last_os_error()
        );
        if SetThreadDesktop(desktop) == 0 {
            let error = io::Error::last_os_error();
            CloseDesktop(desktop);
            return Err(error.into());
        }

        let result = (|| {
            let event_loop = EventLoop::builder().with_any_thread(true).build()?;
            if std::env::var_os("LIVESHOT_DRAG_BENCHMARK").is_some() {
                return drag::run(event_loop);
            }
            let mut probe = Probe::default();
            event_loop.run_app(&mut probe)?;
            probe.0.context("event loop did not run")?
        })();

        SetThreadDesktop(original);
        CloseDesktop(desktop);
        result
    }
}
