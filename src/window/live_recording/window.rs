use super::Layout;
#[cfg(target_os = "macos")]
use super::macos as native;
#[cfg(windows)]
use super::windows as native;
use crate::{
    fonts::Fonts,
    model::Point,
    window::{
        WindowUi,
        surface::{FrameUpdate, OutputHistory},
        widgets::{fill_rect, rgb},
    },
};
use anyhow::{Context, Result};
use softbuffer::{Context as SurfaceContext, Surface};
use std::{mem, rc::Rc, time::Duration};
use tiny_skia::{Color, IntRect, Pixmap, Rect};
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    window::{CursorIcon, Window, WindowId, WindowLevel},
};

const PANEL: [u8; 3] = [32, 38, 48];
const OUTLINE: [u8; 3] = [239, 79, 91];

pub(crate) struct LiveRecording {
    frame: Vec<OverlayWindow>,
    timer: OverlayWindow,
    stop: OverlayWindow,
    tooltip: OverlayWindow,
    fonts: Fonts,
    scale: f32,
    elapsed_seconds: Option<u64>,
    hovered: bool,
    pressed: bool,
}

impl LiveRecording {
    pub(crate) fn new(
        el: &ActiveEventLoop,
        display: IntRect,
        selection: IntRect,
        scale: f64,
    ) -> Result<Self> {
        let layout = Layout::new(display, selection, scale)
            .context("Не удалось разместить панель записи GIF")?;
        let mut frame = Vec::with_capacity(layout.frame.len());
        for bounds in layout.frame {
            let mut edge = OverlayWindow::new(el, bounds, scale, false)?;
            edge.canvas.fill(rgb(OUTLINE));
            frame.push(edge);
        }
        let timer = OverlayWindow::new(el, layout.timer, scale, false)?;
        let stop = OverlayWindow::new(el, layout.stop, scale, true)?;
        let tooltip = OverlayWindow::new(el, layout.tooltip, scale, false)?;
        stop.window.set_cursor(CursorIcon::Pointer);
        let mut overlay = Self {
            frame,
            timer,
            stop,
            tooltip,
            fonts: Fonts::default(),
            scale: layout.scale,
            elapsed_seconds: None,
            hovered: false,
            pressed: false,
        };
        overlay.paint_timer();
        overlay.paint_stop();
        overlay.tooltip.canvas.fill(rgb(PANEL));
        label(
            &mut overlay.tooltip.canvas,
            &mut overlay.fonts,
            "Стоп",
            12. * overlay.scale,
        );
        for part in overlay
            .frame
            .iter_mut()
            .chain([&mut overlay.timer, &mut overlay.stop])
        {
            part.show(true);
            part.present()?;
        }
        Ok(overlay)
    }

    pub(crate) fn set_elapsed(&mut self, elapsed: Option<Duration>) {
        let seconds = elapsed.map(|elapsed| elapsed.as_secs());
        if self.elapsed_seconds != seconds {
            self.elapsed_seconds = seconds;
            self.paint_timer();
            self.timer.window.request_redraw();
        }
    }

    pub(crate) fn window_event(
        &mut self,
        id: WindowId,
        event: &WindowEvent,
    ) -> Result<Option<bool>> {
        if self.stop.window.id() == id {
            let mut stop = false;
            match event {
                WindowEvent::CursorEntered { .. } => self.set_hovered(true)?,
                WindowEvent::CursorLeft { .. } => self.set_hovered(false)?,
                WindowEvent::CursorMoved { position, .. } => {
                    self.set_hovered(
                        position.x >= 0.
                            && position.y >= 0.
                            && position.x < f64::from(self.stop.canvas.width())
                            && position.y < f64::from(self.stop.canvas.height()),
                    )?;
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    match state {
                        ElementState::Pressed => {
                            self.set_hovered(true)?;
                            self.pressed = true;
                        }
                        ElementState::Released => {
                            stop = mem::take(&mut self.pressed) && self.hovered
                        }
                    }
                    self.paint_stop();
                    self.stop.window.request_redraw();
                }
                WindowEvent::RedrawRequested => self.stop.present()?,
                _ => {}
            }
            return Ok(Some(stop));
        }
        let tooltip_id = self.tooltip.window.id();
        let part = self
            .frame
            .iter_mut()
            .chain([&mut self.timer, &mut self.tooltip])
            .find(|part| part.window.id() == id);
        if let Some(part) = part {
            if matches!(event, WindowEvent::RedrawRequested) && (id != tooltip_id || self.hovered) {
                part.present()?;
            }
            return Ok(Some(false));
        }
        Ok(None)
    }

    fn set_hovered(&mut self, hovered: bool) -> Result<()> {
        if self.hovered != hovered {
            self.hovered = hovered;
            self.tooltip.show(hovered);
            if hovered {
                self.tooltip.present()?;
            }
            self.paint_stop();
            self.stop.window.request_redraw();
        }
        Ok(())
    }

    fn paint_timer(&mut self) {
        self.timer.canvas.fill(rgb(PANEL));
        let time = self
            .elapsed_seconds
            .map(|seconds| format!("{:02}:{:02}", seconds / 60, seconds % 60));
        label(
            &mut self.timer.canvas,
            &mut self.fonts,
            time.as_deref().unwrap_or("–:––"),
            15. * self.scale,
        );
    }

    fn paint_stop(&mut self) {
        self.stop.canvas.fill(if self.pressed && self.hovered {
            Color::from_rgba8(133, 34, 49, 255)
        } else if self.hovered {
            Color::from_rgba8(192, 61, 75, 255)
        } else {
            Color::from_rgba8(168, 45, 59, 255)
        });
        let size = (12. * self.scale).round().max(1.);
        let offset = |span| ((span as f32 - size) / 2.).round();
        if let Some(square) = Rect::from_xywh(
            offset(self.stop.canvas.width()),
            offset(self.stop.canvas.height()),
            size,
            size,
        ) {
            fill_rect(&mut self.stop.canvas.as_mut(), square, Color::WHITE);
        }
    }
}

fn label(canvas: &mut Pixmap, fonts: &mut Fonts, text: &str, size: f32) {
    let x = ((canvas.width() as f32 - fonts.width(text, size)) / 2.).round();
    let y = ((canvas.height() as f32 - size * 1.2) / 2.).round();
    fonts.draw(
        &mut canvas.as_mut(),
        Point::new(x, y),
        text,
        size,
        [239, 244, 250],
    );
}

struct OverlayWindow {
    surface: Surface<Rc<Window>, Rc<Window>>,
    window: Rc<Window>,
    native: native::Handle,
    canvas: Pixmap,
}

impl OverlayWindow {
    fn new(el: &ActiveEventLoop, bounds: IntRect, scale: f64, interactive: bool) -> Result<Self> {
        let attrs = Window::default_attributes()
            .with_title("Liveshot · Запись GIF")
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_visible(false);
        let window = Rc::new(el.create_window(native::attributes(attrs, bounds, scale))?);
        window.set_cursor_hittest(interactive)?;
        let native = native::Handle::new(&window, interactive)?;
        let context =
            SurfaceContext::new(window.clone()).map_err(|error| anyhow::anyhow!("{error}"))?;
        let surface =
            Surface::new(&context, window.clone()).map_err(|error| anyhow::anyhow!("{error}"))?;
        let canvas = Pixmap::new(bounds.width(), bounds.height())
            .context("Не удалось создать поверхность панели записи")?;
        Ok(Self {
            surface,
            window,
            native,
            canvas,
        })
    }

    fn show(&self, visible: bool) {
        self.native.show(visible);
    }

    fn present(&mut self) -> Result<()> {
        WindowUi::present_pixels(
            &mut self.surface,
            &self.window,
            &self.canvas,
            FrameUpdate::Full("recording"),
            &mut OutputHistory::default(),
            None,
        )
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        self.show(false);
    }
}
