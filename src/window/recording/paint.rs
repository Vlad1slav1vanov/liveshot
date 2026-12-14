use super::{Fonts, Highlight, Part, Stage, Status, Zone};
use crate::model::Point;
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Transform};
#[derive(Clone, Copy)]
pub(super) struct Appearance<'a> {
    pub(super) dark: bool,
    pub(super) hover: bool,
    pub(super) pressed: bool,
    pub(super) focused: bool,
    pub(super) hint: Option<&'a str>,
    pub(super) highlight: Highlight,
    pub(super) highlight_error: bool,
}

fn fill(canvas: &mut Pixmap, rect: Option<Rect>, rgb: [u8; 3]) {
    if let Some(rect) = rect {
        let mut paint = Paint::default();
        paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
        canvas.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

pub(super) fn draw(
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
        highlight,
        highlight_error,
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
    if zone.part != Part::Highlight {
        fill(canvas, Rect::from_xywh(side, 0., scale, height), edge);
    }
    if finished {
        fill(
            canvas,
            Rect::from_xywh(width - scale, 0., scale, height),
            edge,
        );
    }
    let format = if status.is_gif { "GIF" } else { "MP4" };
    if zone.part == Part::Highlight {
        let tint = match (dark, hover, pressed, highlight.checked) {
            (true, _, true, _) => [51, 72, 100],
            (true, _, _, true) | (true, true, _, _) => [62, 85, 117],
            (false, _, true, _) => [188, 212, 247],
            (false, _, _, true) | (false, true, _, _) => [218, 233, 255],
            _ => background,
        };
        fill(
            canvas,
            Rect::from_xywh(scale, 7. * scale, width - 2. * scale, height - 14. * scale),
            tint,
        );
        let (x, y) = (width / 2., height / 2.);
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        if highlight.checked
            && let Some(circle) = PathBuilder::from_circle(x, y, 10. * scale)
        {
            paint.set_color_rgba8(247, 185, 42, 255);
            canvas.fill_path(
                &circle,
                &paint,
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        let mut pointer = PathBuilder::new();
        pointer.move_to(x - 4. * scale, y - 7. * scale);
        pointer.line_to(x + 6. * scale, y + 2. * scale);
        pointer.line_to(x + scale, y + 2. * scale);
        pointer.line_to(x - 4. * scale, y + 7. * scale);
        pointer.close();
        if let Some(pointer) = pointer.finish() {
            let ink = if highlight.checked { [36, 32, 24] } else { ink };
            paint.set_color_rgba8(ink[0], ink[1], ink[2], 255);
            canvas.fill_path(
                &pointer,
                &paint,
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        if highlight_error {
            let red = if dark { [255, 143, 148] } else { [169, 40, 58] };
            fill(
                canvas,
                Rect::from_xywh(x + 10. * scale, y + 3. * scale, 2. * scale, 6. * scale),
                red,
            );
            fill(
                canvas,
                Rect::from_xywh(x + 10. * scale, y + 11. * scale, 2. * scale, 2. * scale),
                red,
            );
        } else if highlight.suspended {
            for dx in [9., 13.] {
                fill(
                    canvas,
                    Rect::from_xywh(x + dx * scale, y + 7. * scale, 2. * scale, 6. * scale),
                    ink,
                );
            }
        }
        return;
    }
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
        if status.is_gif && !countdown {
            let size = 12. * scale;
            fill(
                canvas,
                Rect::from_xywh((left + w - size) / 2., (height - size) / 2., size, size),
                white,
            );
            return;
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
    let details = if !countdown && hint.is_none() {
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
    if let Some(line) = hint.or(details.as_deref()) {
        let size = (13. * scale)
            .min((width - 18. * scale) * 13. * scale / fonts.width(line, 13. * scale).max(1.));
        fonts.draw(
            &mut canvas.as_mut(),
            Point::new(12. * scale, top + 20. * scale),
            line,
            size,
            muted,
        );
    }
}

#[cfg(test)]
mod tests;
