use super::{Dib, copy_rect, private_working_set, verify_editor_flow};
use crate::{
    editor::{EditAction, Editor, Tool, take_draft_raster_time},
    model::Point,
    window::{WindowUi, capture_attributes},
};
use anyhow::{Context, Result, ensure};
use std::time::{Duration, Instant};
use tiny_skia::IntSize;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{BLACKNESS, GdiFlush, PatBlt},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

const INPUT_HZ: u32 = 120;
const WARMUP: u32 = 12;
const SIZES: [(u32, u32); 2] = [(1920, 1080), (3840, 2160)];

#[derive(Clone, Copy, Debug)]
enum Scenario {
    Select,
    Resize,
    Arrow,
    Box,
    Pen,
    LongPen,
}

impl Scenario {
    const ALL: [Self; 5] = [
        Self::Select,
        Self::Resize,
        Self::Arrow,
        Self::Box,
        Self::Pen,
    ];

    fn samples(self) -> u32 {
        match self {
            Self::Pen => 5 * INPUT_HZ,
            Self::LongPen => 30 * INPUT_HZ,
            _ => 180,
        }
    }

    fn position(self, size: IntSize, step: u32) -> Point {
        let t = step as f32 / (WARMUP + self.samples()) as f32;
        let (x, y) = match self {
            Self::Select => (0.12 + 0.62 * t, 0.19 + 0.49 * t),
            Self::Resize => (0.72 + 0.18 * t, 0.66 + 0.17 * t),
            Self::Arrow | Self::Box => (0.22 + 0.44 * t, 0.27 + 0.34 * t),
            Self::Pen => (0.22 + 0.44 * t, 0.42 + 0.09 * (t * 28.).sin()),
            Self::LongPen => (
                0.45 + 0.22 * (t * 180.).sin(),
                0.42 + 0.16 * (t * 270.).sin(),
            ),
        };
        Point::new(x * size.width() as f32, y * size.height() as f32)
    }

    fn begin(self, editor: &mut Editor, size: IntSize) {
        let start = self.position(size, 0);
        if !matches!(self, Self::Select) {
            editor.press(Scenario::Select.position(size, 0), 6.);
            editor.release(Self::Resize.position(size, 0));

            if !matches!(self, Self::Resize) {
                editor.apply(EditAction::Tool(Tool::Arrow));
                editor.press(Point::new(start.x + 30., start.y + 42.), 6.);
                editor.release(Point::new(start.x + 140., start.y + 80.));
                editor.apply(EditAction::Tool(Tool::Box));
                editor.press(Point::new(start.x + 40., start.y + 100.), 6.);
                editor.release(Point::new(start.x + 240., start.y + 160.));
            }
        }

        let tool = match self {
            Self::Select | Self::Resize => Tool::Select,
            Self::Arrow => Tool::Arrow,
            Self::Box => Tool::Box,
            Self::Pen | Self::LongPen => Tool::Pen,
        };
        if editor.tool != tool {
            editor.apply(EditAction::Tool(tool));
        }
        editor.press(start, 6.);
    }
}

struct Drag {
    editor: Editor,
    ui: WindowUi,
    size: IntSize,
    scenario: Scenario,
    step: u32,
    opening: Duration,
    peak: usize,
}

impl Drag {
    fn new(el: &ActiveEventLoop, size: IntSize, scenario: Scenario, visible: bool) -> Result<Self> {
        let fixture = Dib::new(std::ptr::null_mut(), size)?;
        let (width, height) = (size.width(), size.height());
        ensure!(
            unsafe { PatBlt(fixture.dc, 0, 0, width as i32, height as i32, BLACKNESS) } != 0,
            "PatBlt"
        );

        let start = Instant::now();
        let frame = copy_rect(
            fixture.dc,
            RECT {
                right: width as i32,
                bottom: height as i32,
                ..RECT::default()
            },
        )?;
        let attrs = Window::default_attributes()
            .with_title("Liveshot drag benchmark")
            .with_visible(visible)
            .with_active(false);
        let window = el.create_window(capture_attributes(attrs, &frame)?)?;
        let window_size = window.inner_size();
        ensure!((window_size.width, window_size.height) == (width, height));
        let mut ui = WindowUi::from_window(window)?;
        let mut editor = Editor::new(frame);
        ui.present_editor(&editor, "")?;
        let opening = start.elapsed();

        scenario.begin(&mut editor, size);
        let mut drag = Self {
            editor,
            ui,
            size,
            scenario,
            step: 0,
            opening,
            peak: 0,
        };
        for _ in 0..WARMUP {
            drag.advance();
            drag.ui.present_editor(&drag.editor, "")?;
        }
        drag.measure_memory()?;
        Ok(drag)
    }

    fn advance(&mut self) {
        self.step += 1;
        self.editor
            .motion(self.scenario.position(self.size, self.step));
    }

    fn finish(&mut self) -> Result<Duration> {
        let end = self.scenario.position(self.size, self.step);
        let started = Instant::now();
        self.editor.release(end);
        self.ui.present_editor(&self.editor, "")?;
        let release = started.elapsed();
        self.measure_memory()?;
        Ok(release)
    }

    fn measure_memory(&mut self) -> Result<()> {
        self.peak = self.peak.max(private_working_set()?);
        Ok(())
    }

    fn report(&self, mode: &str, values: &str) {
        let dpi = (96. * self.ui.window.scale_factor()).round();
        println!(
            "{mode} {}x{} {:?}: {values} opening={:.2} ms peak={} KiB dpi={dpi}",
            self.size.width(),
            self.size.height(),
            self.scenario,
            self.opening.as_secs_f64() * 1000.,
            self.peak / 1024,
        );
    }
}

fn stats(label: &str, samples: impl Iterator<Item = Duration>) -> String {
    let mut ms: Vec<_> = samples.map(|d| d.as_secs_f64() * 1000.).collect();
    ms.sort_unstable_by(f64::total_cmp);
    let len = ms.len();
    let median = (ms[(len - 1) / 2] + ms[len / 2]) / 2.;
    let p95 = ms[(len * 95).div_ceil(100) - 1];
    format!("{label}_median={median:.2} {label}_p95={p95:.2} ms")
}

fn component(el: &ActiveEventLoop, size: IntSize, scenario: Scenario) -> Result<()> {
    let mut drag = Drag::new(el, size, scenario, false)?;
    let mut samples = Vec::with_capacity(scenario.samples() as usize);
    let mut draft = Vec::with_capacity(scenario.samples() as usize);
    take_draft_raster_time();
    for _ in 0..scenario.samples() {
        drag.advance();
        let start = Instant::now();
        let mut composed = start;
        drag.ui
            .present_editor_with(&drag.editor, "", || composed = Instant::now())?;
        let end = Instant::now();
        samples.push((composed - start, end - composed));
        draft.push(take_draft_raster_time());
    }
    let release = drag.finish()?;
    let quarter = draft.len() / 4;
    drag.report(
        "component",
        &format!(
            "frames={} {} {} {} {} {} {} release={:.2} ms",
            samples.len(),
            stats(
                "frame",
                samples.iter().map(|(compose, output)| *compose + *output)
            ),
            stats("compose", samples.iter().map(|(compose, _)| *compose)),
            stats("output", samples.iter().map(|(_, output)| *output)),
            stats("draft", draft.iter().copied()),
            stats("draft_first_quarter", draft[..quarter].iter().copied()),
            stats(
                "draft_last_quarter",
                draft[draft.len() - quarter..].iter().copied()
            ),
            release.as_secs_f64() * 1000.,
        ),
    );
    Ok(())
}

fn cases(long_pen: bool) -> impl Iterator<Item = (IntSize, Scenario)> {
    let scenarios = if long_pen {
        &[Scenario::LongPen][..]
    } else {
        &Scenario::ALL
    };
    SIZES.into_iter().flat_map(move |(width, height)| {
        scenarios
            .iter()
            .map(move |&scenario| (IntSize::from_wh(width, height).unwrap(), scenario))
    })
}

struct VisibleDrag {
    drag: Drag,
    started: Instant,
    frames: Vec<Instant>,
    pending: bool,
}

impl VisibleDrag {
    fn tick(&self, input: u32) -> Instant {
        self.started + Duration::from_secs_f64(input as f64 / INPUT_HZ as f64)
    }

    fn update(&mut self, el: &ActiveEventLoop) -> Result<bool> {
        let now = Instant::now();
        let last = self.drag.scenario.samples();
        let mut input = self.drag.step - WARMUP;
        let previous = input;
        while input < last && self.tick(input + 1) <= now {
            self.drag.advance();
            input += 1;
        }
        if input != previous && !self.pending {
            self.pending = true;
            self.drag.ui.window.request_redraw();
        }
        if input < last {
            el.set_control_flow(ControlFlow::WaitUntil(self.tick(input + 1)));
            return Ok(false);
        }
        let deadline = self.tick(last) + Duration::from_secs(3);
        if self.pending {
            ensure!(
                now < deadline,
                "Timed out waiting for the visible window to redraw"
            );
            el.set_control_flow(ControlFlow::WaitUntil(deadline));
            return Ok(false);
        }

        ensure!(
            self.frames.len() > 1,
            "No continuous visible window updates"
        );
        let release = self.drag.finish()?;
        self.drag.report(
            "visible",
            &format!(
                "input={last}@{INPUT_HZ}Hz frames={} {} release={:.2} ms",
                self.frames.len(),
                stats(
                    "interval",
                    self.frames.windows(2).map(|pair| pair[1] - pair[0])
                ),
                release.as_secs_f64() * 1000.,
            ),
        );
        Ok(true)
    }

    fn redraw(&mut self) -> Result<()> {
        self.drag.ui.present_editor(&self.drag.editor, "")?;
        if self.pending {
            ensure!(unsafe { GdiFlush() } != 0, "GdiFlush");
            self.frames.push(Instant::now());
            self.pending = false;
        }
        Ok(())
    }
}

struct Probe {
    remaining: std::vec::IntoIter<(IntSize, Scenario)>,
    visible: Option<VisibleDrag>,
    result: Result<()>,
    long_pen: bool,
}

impl Probe {
    fn update(&mut self, el: &ActiveEventLoop) -> Result<()> {
        if let Some(visible) = self.visible.as_mut() {
            if !visible.update(el)? {
                return Ok(());
            }
            self.visible = None;
        }
        if let Some((size, scenario)) = self.remaining.next() {
            let drag = Drag::new(el, size, scenario, true)?;
            let visible = VisibleDrag {
                drag,
                started: Instant::now(),
                frames: Vec::new(),
                pending: false,
            };
            el.set_control_flow(ControlFlow::WaitUntil(visible.tick(1)));
            self.visible = Some(visible);
        } else {
            verify_editor_flow(el)?;
            el.exit();
        }
        Ok(())
    }
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.result =
            cases(self.long_pen).try_for_each(|(size, scenario)| component(el, size, scenario));
        if self.long_pen || self.result.is_err() {
            el.exit();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if el.exiting() {
            return;
        }
        if self.result.is_ok() {
            self.result = self.update(el);
        }
        if self.result.is_err() {
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested)
            && let Some(visible) = self.visible.as_mut()
            && visible.drag.ui.window.id() == id
        {
            self.result = visible.redraw();
            if self.result.is_err() {
                el.exit();
            }
        }
    }
}

pub(super) fn run(event_loop: EventLoop<()>) -> Result<()> {
    let long_pen = std::env::var_os("LIVESHOT_LONG_PEN").is_some();
    let mut probe = Probe {
        remaining: cases(long_pen).collect::<Vec<_>>().into_iter(),
        visible: None,
        result: Ok(()),
        long_pen,
    };
    event_loop
        .run_app(&mut probe)
        .context("run drag benchmark")?;
    probe.result
}
