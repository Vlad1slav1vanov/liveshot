use super::{WindowUi, capture_attributes, surface::FrameUpdate};
use crate::{
    capture::picker as color_picker,
    capture::{Capture, Display},
    model::Point,
};
use anyhow::{Context, Result, ensure};
use tiny_skia::{Color, IntRect, Paint, Pixmap, Rect, Transform};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event_loop::ActiveEventLoop,
    platform::windows::WindowAttributesExtWindows,
    window::{Window, WindowLevel},
};

pub(crate) struct PickerWindow {
    pub ui: WindowUi,
    frame: Pixmap,
    origin: (i32, i32),
    painted: Option<IntRect>,
}

impl PickerWindow {
    pub fn new(el: &ActiveEventLoop, frame: Capture) -> Result<Self> {
        let Some(Display::Origin(x, y)) = frame.display else {
            anyhow::bail!("Не удалось определить положение дисплея пипетки");
        };
        let attrs = capture_attributes(
            Window::default_attributes()
                .with_title("Liveshot · Пипетка")
                .with_visible(false)
                .with_active(false)
                .with_skip_taskbar(true)
                .with_window_level(WindowLevel::AlwaysOnTop),
            &frame,
        )?;
        let mut ui = WindowUi::from_window(el.create_window(attrs)?)?;
        // Moving the HWND to a monitor with a different DPI can resize it in winit.
        // Reapply the captured physical dimensions after placement.
        let _ = ui.window.request_inner_size(PhysicalSize::new(
            frame.pixels.width(),
            frame.pixels.height(),
        ));
        let origin = PhysicalPosition::new(x, y);
        if ui.window.inner_position()? != origin {
            ui.window.set_outer_position(origin);
        }
        ui.window.set_ime_allowed(false);
        ui.set_pipette_cursor(el);
        ui.canvas = frame.pixels.clone();
        let picker = Self {
            ui,
            frame: frame.pixels,
            origin: (x, y),
            painted: None,
        };
        picker.validate_geometry()?;
        Ok(picker)
    }

    pub fn validate_geometry(&self) -> Result<()> {
        ensure!(
            self.ui.window.inner_position()? == PhysicalPosition::new(self.origin.0, self.origin.1)
                && self.ui.window.inner_size()
                    == PhysicalSize::new(self.frame.width(), self.frame.height()),
            "Границы окна пипетки изменились. Запустите пипетку снова."
        );
        Ok(())
    }

    pub fn pixel_at(&self, position: (i32, i32)) -> Option<(u32, u32)> {
        color_picker::pixel_at(&self.frame, self.origin, position)
    }

    pub fn hex(&self, pixel: (u32, u32)) -> Option<String> {
        color_picker::hex_at(&self.frame, pixel)
    }

    pub fn draw(&mut self, pixel: Option<(u32, u32)>, error: Option<&str>) -> Result<()> {
        let old = self.painted.take();
        if let Some(bounds) = old {
            restore(&mut self.ui.canvas, &self.frame, bounds);
        }
        if let Some(pixel) = pixel {
            self.painted = Some(self.draw_lens(pixel, error)?);
        }
        let damage: Vec<_> = old.into_iter().chain(self.painted).collect();
        let update = if damage.is_empty() || old.is_none() {
            FrameUpdate::Full("picker")
        } else {
            FrameUpdate::Partial(&damage)
        };
        WindowUi::present_pixels(
            &mut self.ui.surface,
            &self.ui.window,
            &self.ui.canvas,
            update,
            &mut self.ui.output_history,
            None,
        )
    }

    fn draw_lens(&mut self, pixel: (u32, u32), error: Option<&str>) -> Result<IntRect> {
        let hex = self.hex(pixel).context("Пиксель за границами кадра")?;
        let scale = self.ui.scale();
        let unit = (12. * scale).round() as u32;
        let text_size = 16. * scale;
        let pad = (10. * scale).round() as u32;
        let row = (22. * scale).ceil() as u32;
        let width = self.ui.fonts.width(&hex, text_size).ceil() as u32;
        let width = width.max(unit * GRID + row + pad);
        let error_width = error.map_or(0, |message| {
            self.ui.fonts.width(message, text_size).ceil() as u32
        });
        let size = (
            width.max(error_width) + 2 * pad,
            unit * GRID + 2 * pad + row + if error.is_some() { row } else { 0 },
        );
        let bounds = lens_bounds(pixel, (self.frame.width(), self.frame.height()), size, pad)
            .context("Не удалось расположить лупу")?;
        let x = bounds.left() as u32 + pad;
        let y = bounds.top() as u32 + pad;
        let pixels = &mut self.ui.canvas;
        fill(
            pixels,
            [
                bounds.left() as u32,
                bounds.top() as u32,
                bounds.width(),
                bounds.height(),
            ],
            Color::from_rgba8(25, 30, 42, 255),
        );

        for dy in 0..GRID {
            for dx in 0..GRID {
                let source_x = i64::from(pixel.0) + i64::from(dx) - i64::from(GRID / 2);
                let source_y = i64::from(pixel.1) + i64::from(dy) - i64::from(GRID / 2);
                let source = u32::try_from(source_x)
                    .ok()
                    .zip(u32::try_from(source_y).ok())
                    .and_then(|(sx, sy)| self.frame.pixel(sx, sy));
                let color = source.map_or(Color::from_rgba8(65, 73, 89, 255), |p| {
                    Color::from_rgba8(p.red(), p.green(), p.blue(), 255)
                });
                fill(pixels, [x + dx * unit, y + dy * unit, unit, unit], color);
            }
        }
        let center = [x + (GRID / 2) * unit, y + (GRID / 2) * unit];
        outline(pixels, center, unit, Color::BLACK);
        outline(
            pixels,
            [center[0] + 1, center[1] + 1],
            unit - 2,
            Color::WHITE,
        );

        let label_y = y + unit * GRID + pad / 2;
        self.ui.fonts.draw_clipped(
            &mut pixels.as_mut(),
            Point::new(x as f32, label_y as f32),
            &hex,
            text_size,
            [255; 3],
            Some(bounds),
        );
        if let Some(message) = error {
            self.ui.fonts.draw_clipped(
                &mut pixels.as_mut(),
                Point::new(x as f32, (label_y + row) as f32),
                message,
                text_size,
                [255, 170, 155],
                Some(bounds),
            );
        }
        Ok(bounds)
    }
}

impl Drop for PickerWindow {
    fn drop(&mut self) {
        // winit posts the destruction message, so hide immediately to release input.
        self.ui.window.set_visible(false);
    }
}

const GRID: u32 = 7;

fn lens_bounds(
    point: (u32, u32),
    frame: (u32, u32),
    size: (u32, u32),
    gap: u32,
) -> Option<IntRect> {
    let place = |point: u32, frame: u32, size: u32| {
        let after = point.saturating_add(gap);
        if after.saturating_add(size) <= frame {
            after
        } else {
            point
                .saturating_sub(size.saturating_add(gap))
                .min(frame.saturating_sub(size))
        }
    };
    IntRect::from_xywh(
        place(point.0, frame.0, size.0) as i32,
        place(point.1, frame.1, size.1) as i32,
        size.0.min(frame.0),
        size.1.min(frame.1),
    )
}

fn fill(pixels: &mut Pixmap, [x, y, w, h]: [u32; 4], color: Color) {
    if let Some(rect) = Rect::from_xywh(x as f32, y as f32, w as f32, h as f32) {
        let paint = Paint {
            shader: tiny_skia::Shader::SolidColor(color),
            anti_alias: false,
            ..Default::default()
        };
        pixels.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn outline(pixels: &mut Pixmap, [x, y]: [u32; 2], size: u32, color: Color) {
    fill(pixels, [x, y, size, 1], color);
    fill(pixels, [x, y + size - 1, size, 1], color);
    fill(pixels, [x, y, 1, size], color);
    fill(pixels, [x + size - 1, y, 1, size], color);
}

fn restore(canvas: &mut Pixmap, source: &Pixmap, bounds: IntRect) {
    let stride = source.width() as usize * 4;
    for y in bounds.top() as usize..bounds.bottom() as usize {
        let row = y * stride;
        let range = row + bounds.left() as usize * 4..row + bounds.right() as usize * 4;
        canvas.data_mut()[range.clone()].copy_from_slice(&source.data()[range]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_fits_at_all_four_corners_and_restores_the_original_frame() {
        let mut original = Pixmap::new(240, 160).unwrap();
        original.fill(Color::WHITE);
        let mut canvas = original.clone();
        for point in [(0, 0), (239, 0), (239, 159), (0, 159)] {
            let bounds = lens_bounds(point, (240, 160), (120, 110), 12).unwrap();
            assert_eq!(bounds.size().dimensions(), (120, 110));
            assert!(bounds.left() >= 0 && bounds.top() >= 0);
            assert!(bounds.right() <= 240 && bounds.bottom() <= 160);
            fill(
                &mut canvas,
                [bounds.x() as u32, bounds.y() as u32, 120, 110],
                Color::BLACK,
            );
            restore(&mut canvas, &original, bounds);
            assert_eq!(canvas, original);
        }
    }
}
