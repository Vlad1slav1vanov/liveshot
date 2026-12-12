use super::{Part, Zone};
use crate::{
    fonts::Fonts,
    model::Point,
    recording_stage::{Stage, Status},
};
use anyhow::{Context, Result, ensure};
use softbuffer::Surface;
use std::rc::Rc;
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Transform};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event_loop::ActiveEventLoop,
    window::{CursorIcon, Window, WindowLevel},
};

pub(super) struct Widget {
    pub window: Rc<Window>,
    pub zone: Zone,
    surface: Surface<Rc<Window>, Rc<Window>>,
    shown: bool,
    countdown: bool,
}

#[derive(Clone, Copy)]
struct Appearance<'a> {
    dark: bool,
    hover: bool,
    pressed: bool,
    focused: bool,
    hint: Option<&'a str>,
}

impl Widget {
    pub fn new(el: &ActiveEventLoop, zone: Zone, countdown: bool) -> Result<Self> {
        let r = zone.rect;
        let origin = PhysicalPosition::new(r.x(), r.y());
        let size = PhysicalSize::new(r.width(), r.height());
        let active = countdown && zone.part == Part::Button;
        let attrs = Window::default_attributes()
            .with_title("Liveshot · Запись")
            .with_active(active)
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs
                .with_skip_taskbar(true)
                .with_content_protected(true)
                .with_undecorated_shadow(false)
                .with_position(origin)
                .with_inner_size(size)
        };
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            let scale = zone.display.scale;
            attrs
                .with_has_shadow(false)
                .with_accepts_first_mouse(true)
                .with_position(origin.to_logical::<f64>(scale))
                .with_inner_size(size.to_logical::<f64>(scale))
        };
        let window = Rc::new(el.create_window(attrs)?);
        if window.inner_position()? != origin {
            window.set_outer_position(origin);
        }
        if window.inner_size() != size {
            let _ = window.request_inner_size(size);
        }
        if zone.part != Part::Button {
            window.set_cursor_hittest(false)?;
        } else {
            window.set_cursor(CursorIcon::Pointer);
        }
        let context =
            softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let surface = Surface::new(&context, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let widget = Self {
            window,
            zone,
            surface,
            shown: false,
            countdown,
        };
        ensure!(widget.correct_position(), "Система изменила границы панели");
        Ok(widget)
    }

    pub fn correct_position(&self) -> bool {
        let r = self.zone.rect;
        let window = &self.window;
        window
            .inner_position()
            .is_ok_and(|p| p.x == r.x() && p.y == r.y())
            && window.inner_size() == PhysicalSize::new(r.width(), r.height())
            && (window.scale_factor() - self.zone.display.scale).abs() < 0.001
    }

    pub fn paint(
        &mut self,
        fonts: &mut Fonts,
        status: &Status,
        hover: bool,
        pressed: bool,
        hint: Option<&str>,
        theme: crate::settings::Theme,
    ) -> Result<()> {
        let r = self.zone.rect;
        let mut pixels =
            Pixmap::new(r.width(), r.height()).context("Не удалось создать панель записи")?;
        draw(
            &mut pixels,
            self.zone,
            fonts,
            status,
            Appearance {
                dark: theme.dark(self.window.theme()),
                hover,
                pressed,
                focused: self.window.has_focus(),
                hint,
            },
        );
        self.surface
            .resize(r.width().try_into()?, r.height().try_into()?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut buffer = self
            .surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        for (out, [r, g, b, _]) in buffer.iter_mut().zip(pixels.data().as_chunks::<4>().0) {
            *out = u32::from_be_bytes([0, *r, *g, *b]);
        }
        buffer.present().map_err(|e| anyhow::anyhow!("{e}"))?;
        if !self.shown {
            if self.countdown && self.zone.part == Part::Button {
                self.window.set_visible(true);
                self.window.focus_window();
            } else {
                present_inactive(&self.window)?;
            }
            self.shown = true;
        }
        Ok(())
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        self.window.set_visible(false);
    }
}

// winit's set_visible(true) on macOS unconditionally makes the window key.
#[cfg(target_os = "macos")]
fn present_inactive(window: &Window) -> Result<()> {
    use objc2::{msg_send, runtime::AnyObject};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(raw) = window.window_handle()?.as_raw() else {
        anyhow::bail!("Недоступно окно панели")
    };
    // The delegate and NSView remain owned by winit on the event-loop thread.
    unsafe {
        let view = raw.ns_view.as_ptr().cast::<AnyObject>();
        let native: *mut AnyObject = msg_send![view, window];
        ensure!(!native.is_null(), "Недоступно окно панели");
        let _: () = msg_send![native, orderFrontRegardless];
    }
    Ok(())
}

#[cfg(windows)]
fn present_inactive(window: &Window) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(raw) = window.window_handle()?.as_raw() else {
        anyhow::bail!("Недоступно окно панели")
    };
    let hwnd = raw.hwnd.get() as *mut std::ffi::c_void;
    // Keep the user's application in the foreground on the first click, too.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
    }
    window.set_visible(true);
    Ok(())
}

fn fill(canvas: &mut Pixmap, rect: Option<Rect>, rgb: [u8; 3]) {
    if let Some(rect) = rect {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
        canvas.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn draw(
    canvas: &mut Pixmap,
    zone: Zone,
    fonts: &mut Fonts,
    status: &Status,
    appearance: Appearance<'_>,
) {
    if zone.part == Part::Border {
        canvas.fill(Color::from_rgba8(241, 68, 81, 255));
        return;
    }
    let scale = zone.display.scale as f32;
    let (width, height) = (canvas.width() as f32, canvas.height() as f32);
    let Appearance {
        dark,
        hover,
        pressed,
        focused,
        hint,
    } = appearance;
    let (background, ink, muted, edge) = if dark {
        (
            [31, 34, 41],
            [245, 247, 251],
            [190, 199, 215],
            [97, 110, 129],
        )
    } else {
        (
            [250, 251, 253],
            [26, 33, 45],
            [76, 86, 103],
            [142, 155, 176],
        )
    };
    let white = [249, 250, 255];
    let countdown = matches!(status.stage, Stage::Countdown(_));
    let finished = matches!(status.stage, Stage::Finishing { .. });
    canvas.fill(Color::from_rgba8(
        background[0],
        background[1],
        background[2],
        255,
    ));
    fill(canvas, Rect::from_xywh(0., 0., width, scale), edge);
    fill(
        canvas,
        Rect::from_xywh(0., height - scale, width, scale),
        if dark { [8, 14, 24] } else { edge },
    );
    let side = if zone.part == Part::Button {
        width - scale
    } else {
        0.
    };
    fill(canvas, Rect::from_xywh(side, 0., scale, height), edge);
    if finished {
        fill(
            canvas,
            Rect::from_xywh(width - scale, 0., scale, height),
            edge,
        );
    }
    let format = if status.is_gif { "GIF" } else { "MP4" };
    if zone.part == Part::Button {
        if finished {
            return;
        }
        let color = match (countdown, pressed, hover) {
            (true, true, _) => {
                if dark {
                    [62, 77, 99]
                } else {
                    [185, 204, 230]
                }
            }
            (true, false, true) => {
                if dark {
                    [83, 100, 124]
                } else {
                    [214, 225, 245]
                }
            }
            (true, false, false) => {
                if dark {
                    [53, 66, 85]
                } else {
                    [230, 234, 242]
                }
            }
            (false, true, _) => [138, 32, 49],
            (false, false, true) => [222, 57, 79],
            _ => [192, 44, 65],
        };
        let h = 40. * scale;
        let top = (height - h) / 2.;
        let w = width - 5. * scale;
        let left = 2. * scale;
        let radius = 7. * scale;
        let mut path = PathBuilder::new();
        path.move_to(left + radius, top);
        path.line_to(w - radius, top);
        path.quad_to(w, top, w, top + radius);
        path.line_to(w, top + h - radius);
        path.quad_to(w, top + h, w - radius, top + h);
        path.line_to(left + radius, top + h);
        path.quad_to(left, top + h, left, top + h - radius);
        path.line_to(left, top + radius);
        path.quad_to(left, top, left + radius, top);
        path.close();
        if let Some(path) = path.finish() {
            let mut paint = Paint::default();
            paint.set_color_rgba8(color[0], color[1], color[2], 255);
            canvas.fill_path(
                &path,
                &paint,
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
            if focused {
                let focus = if dark { [143, 186, 255] } else { [34, 83, 187] };
                paint.set_color_rgba8(focus[0], focus[1], focus[2], 255);
                let stroke = tiny_skia::Stroke {
                    width: 3. * scale,
                    ..Default::default()
                };
                canvas.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        let label = if countdown {
            "Отмена"
        } else {
            "Стоп"
        };
        let label_w = fonts.width(label, 14. * scale);
        let x = (left + w - label_w) / 2. + if countdown { 0. } else { 8. * scale };
        if !countdown {
            fill(
                canvas,
                Rect::from_xywh(
                    x - 17. * scale,
                    (height - 10. * scale) / 2.,
                    10. * scale,
                    10. * scale,
                ),
                white,
            );
        }
        fonts.draw_heading(
            &mut canvas.as_mut(),
            Point::new(x, height / 2. - 7. * scale),
            label,
            14. * scale,
            if countdown { ink } else { white },
        );
        return;
    }

    let label = match status.stage {
        Stage::Countdown(n) => format!("{format}  ·  Старт через {n}"),
        Stage::Starting => format!("Подготовка {format}…"),
        Stage::Capturing => format.into(),
        Stage::Finishing { .. } => format!("Сохраняем {format}…"),
    };
    let has_audio = status.audio.is_some() && !countdown;
    let two_lines = has_audio || hint.is_some();
    let top = if two_lines {
        height / 2. - 18. * scale
    } else {
        height / 2. - 9. * scale
    };
    let recording = status.stage == Stage::Capturing;
    let x = if recording { 30. * scale } else { 12. * scale };
    if recording
        && let Some(dot) = PathBuilder::from_circle(17. * scale, top + 9. * scale, 5. * scale)
    {
        let mut paint = Paint::default();
        paint.set_color_rgba8(255, 77, 94, 255);
        canvas.fill_path(
            &dot,
            &paint,
            tiny_skia::FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let text_y = top + 2. * scale;
    fonts.draw_heading(
        &mut canvas.as_mut(),
        Point::new(x, text_y),
        &label,
        14. * scale,
        ink,
    );
    if let Some(time) = &status.timer {
        let mut left = x + 44. * scale;
        for c in time.chars() {
            let cell = if c == ':' { 5. } else { 10. } * scale;
            let digit = c.to_string();
            let offset = (cell - fonts.width(&digit, 14. * scale)) / 2.;
            fonts.draw_heading(
                &mut canvas.as_mut(),
                Point::new(left + offset, text_y),
                &digit,
                14. * scale,
                ink,
            );
            left += cell;
        }
    }
    let details = if let Some(key) = hint {
        Some(if countdown {
            format!("Отмена · Esc / {key}")
        } else {
            format!("Стоп · {key}")
        })
    } else if !countdown {
        status.audio.map(|audio| {
            let enabled = |value| if value { "вкл." } else { "выкл." };
            format!(
                "Микрофон {}  ·  Система {}",
                enabled(audio.microphone),
                enabled(audio.system)
            )
        })
    } else {
        None
    };
    if let Some(line) = details {
        let size = (13. * scale)
            .min((width - 18. * scale) * 13. * scale / fonts.width(&line, 13. * scale).max(1.));
        fonts.draw(
            &mut canvas.as_mut(),
            Point::new(12. * scale, top + 20. * scale),
            &line,
            size,
            muted,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::recording::panel::{Display, Placement, layout},
        settings::AudioSources,
    };
    use tiny_skia::{IntRect, PixmapPaint};

    #[test]
    fn panel_states_are_distinct_and_time_and_audio_fit() {
        sheet(true, "LIVESHOT_RECORDING_PANEL_SHEET");
        sheet(false, "LIVESHOT_RECORDING_PANEL_SHEET_LIGHT");
    }

    fn sheet(dark: bool, output: &str) {
        let mut fonts = Fonts::default();
        let mut sheet = Pixmap::new(720, 960).unwrap();
        sheet.fill(Color::from_rgba8(229, 234, 242, 255));
        let screen = Display {
            id: 1,
            scale: 2.,
            bounds: IntRect::from_xywh(0, 0, 1800, 1200).unwrap(),
        };
        let mut top = 22;
        for (stage, gif, tip) in [
            (Stage::Countdown(3), true, false),
            (Stage::Starting, false, false),
            (Stage::Capturing, false, false),
            (Stage::Capturing, false, true),
            (Stage::Capturing, true, false),
            (Stage::Capturing, true, true),
            (
                Stage::Finishing {
                    exit_requested: false,
                },
                true,
                false,
            ),
        ] {
            let status = Status {
                id: 1,
                is_gif: gif,
                stage,
                timer: (stage == Stage::Capturing).then(|| "01:23:45".to_owned()),
                audio: (!gif).then_some(AudioSources {
                    microphone: false,
                    system: false,
                }),
            };
            let mut placement = Placement::new(screen.id, IntRect::from_xywh(200, 300, 701, 501));
            placement.check(Some(screen)).unwrap();
            let controls = layout(&placement, &[screen], &status, false);
            assert_eq!(
                controls.len(),
                if matches!(stage, Stage::Finishing { .. }) {
                    1
                } else {
                    2
                }
            );
            let mut left = 24;
            for zone in controls {
                let mut pixels = Pixmap::new(zone.rect.width(), zone.rect.height()).unwrap();
                draw(
                    &mut pixels,
                    zone,
                    &mut fonts,
                    &status,
                    Appearance {
                        dark,
                        hover: tip,
                        pressed: false,
                        focused: matches!(stage, Stage::Countdown(_)),
                        hint: tip.then_some(if gif {
                            "Ctrl + Alt + G"
                        } else {
                            "Ctrl + Alt + R"
                        }),
                    },
                );
                if zone.part == Part::Label {
                    let red = pixels
                        .data()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|[r, g, b, _]| *r > 230 && *g < 90 && *b < 99);
                    assert_eq!(red, stage == Stage::Capturing);
                    assert!(
                        pixels
                            .data()
                            .chunks_exact(zone.rect.width() as usize * 4)
                            .all(|row| {
                                let r = row[row.len() - 16];
                                if dark { r < 120 } else { r > 120 }
                            })
                    );
                }
                sheet.draw_pixmap(
                    left,
                    top,
                    pixels.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                left += zone.rect.width() as i32;
            }
            top += 132;
        }
        if let Some(output) = std::env::var_os(output) {
            sheet.save_png(output).unwrap();
        }
    }
}
