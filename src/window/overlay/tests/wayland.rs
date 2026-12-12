use super::*;
use anyhow::ensure;
use std::{
    collections::VecDeque,
    process::Command,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow},
    platform::wayland::EventLoopBuilderExtWayland,
    window::WindowId,
};

enum Step {
    Frame,
    Press(Point),
    Motion(Point),
    Release(Point),
    Tool(Tool),
    Undo,
    Verify,
}

struct Probe {
    editor: Editor,
    ui: Option<WindowUi>,
    steps: VecDeque<Step>,
    full_output: bool,
    result: Result<()>,
    startup_deadline: Instant,
    ready: bool,
}

impl Probe {
    fn advance(&mut self, el: &ActiveEventLoop) -> Result<()> {
        let Some(ui) = &mut self.ui else {
            return Ok(());
        };
        let size = ui.window.inner_size();
        if (size.width, size.height) != (3840, 2160) {
            // The first redraw may precede the compositor's fullscreen configure.
            ui.present_editor(&self.editor, "")?;
            return Ok(());
        }
        if !self.ready {
            self.ready = true;
            el.set_control_flow(ControlFlow::Wait);
        }
        match self.steps.pop_front() {
            Some(Step::Frame) => {}
            Some(Step::Press(p)) => self.editor.press(p, 6.),
            Some(Step::Motion(p)) => {
                self.editor.motion(p);
            }
            Some(Step::Release(p)) => self.editor.release(p),
            Some(Step::Tool(tool)) => self.editor.apply(EditAction::Tool(tool)),
            Some(Step::Undo) => self.editor.undo(),
            Some(Step::Verify) => verify(ui, &mut self.editor)?,
            None => {
                self.ui.take();
                el.exit();
                return Ok(());
            }
        }
        ui.present_editor(&self.editor, "")?;
        if self.full_output {
            ui.output_history = Default::default();
        }
        ui.window.request_redraw();
        Ok(())
    }
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::WaitUntil(self.startup_deadline));
        match WindowUi::new(el, Some(&self.editor)) {
            Ok(ui) => self.ui = Some(ui),
            Err(error) => {
                self.result = Err(error);
                el.exit();
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if !self.ready && Instant::now() >= self.startup_deadline {
            self.result = Err(anyhow::anyhow!("Configure the Wayland output to 3840x2160"));
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(ui) = self.ui.as_ref().filter(|ui| ui.window.id() == id) else {
            return;
        };
        if matches!(event, WindowEvent::Resized(_)) {
            ui.window.request_redraw();
        }
        if matches!(event, WindowEvent::RedrawRequested) {
            self.result = self.advance(el);
            if self.result.is_err() {
                el.exit();
            }
        }
    }
}

fn verify(ui: &mut WindowUi, editor: &mut Editor) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("output.png");
    let screenshot = Command::new("grim").arg(&path).status()?;
    ensure!(
        screenshot.success(),
        "grim failed to read the Wayland compositor output"
    );
    let actual = Pixmap::load_png(path)?;
    let mut expected =
        Pixmap::new(actual.width(), actual.height()).context("Invalid output size")?;
    Preview {
        light: !ui.theme.dark(ui.window.theme()),
        ..Preview::default()
    }
    .render(
        &mut expected,
        &mut ui.fonts,
        editor,
        "",
        ui.window.scale_factor(),
    )?;
    ensure!(
        actual == expected,
        "Wayland output disagrees with complete preview"
    );
    if let Some(rect) = editor.rect
        && editor
            .draft_bounds(tiny_skia::Transform::identity(), rect.to_rect())
            .is_none()
    {
        let mut reference = editor.frame.pixels.clone();
        editor.draw_marks(
            &mut reference,
            &mut ui.fonts,
            tiny_skia::Transform::identity(),
        );
        ensure!(
            editor.export(&mut ui.fonts) == reference.clone_rect(rect),
            "Export disagrees with complete annotation"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires a private 4K Wayland output and grim"]
fn native_wayland_editor_preview() -> Result<()> {
    let mut pixels = Pixmap::new(3840, 2160).context("Invalid fixture size")?;
    pixels.fill(Color::from_rgba8(73, 128, 24, 255));
    let editor = Editor::new(Capture {
        pixels,
        display: None,
        selected: false,
    });
    let at = Point::new;
    let mut steps = VecDeque::from([Step::Frame, Step::Verify, Step::Press(at(350., 200.))]);
    steps.extend((1..=40).map(|i| Step::Motion(at(350. + 55. * i as f32, 200. + 30. * i as f32))));
    steps.extend([
        Step::Release(at(2550., 1400.)),
        Step::Verify,
        Step::Tool(Tool::Select),
        Step::Press(at(2550., 1400.)),
    ]);
    steps
        .extend((1..=36).map(|i| Step::Motion(at(2550. + 12. * i as f32, 1400. + 20. * i as f32))));
    steps.extend([
        Step::Verify,
        Step::Motion(at(180., 100.)),
        Step::Verify,
        Step::Release(at(2850., 2020.)),
        Step::Verify,
    ]);
    for tool in [Tool::Arrow, Tool::Box, Tool::Pen] {
        steps.extend([Step::Tool(tool), Step::Press(at(1450., 1050.))]);
        steps.extend((1..=64).map(|i| {
            let t = i as f32 * 0.1;
            Step::Motion(at(
                (1450. + (t * 2.).sin() * 700.).round(),
                (1050. + (t * 3.).sin() * 400.).round(),
            ))
        }));
        steps.extend([Step::Verify, Step::Release(at(1450., 1050.)), Step::Verify]);
    }
    steps.extend([Step::Undo, Step::Verify]);

    let mut probe = Probe {
        editor,
        ui: None,
        steps,
        full_output: std::env::var_os("LIVESHOT_WAYLAND_FULL_OUTPUT").is_some(),
        result: Ok(()),
        startup_deadline: Instant::now() + Duration::from_secs(8),
        ready: false,
    };
    let event_loop = winit::event_loop::EventLoop::builder()
        .with_wayland()
        .with_any_thread(true)
        .build()?;
    event_loop.run_app(&mut probe)?;
    probe.result
}
