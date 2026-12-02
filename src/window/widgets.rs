use super::{Action, WindowUi};
use crate::model::Point;
use tiny_skia::{Color, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, Rect, Stroke, Transform};
use winit::window::{CustomCursor, CustomCursorSource};

pub(super) const LIGHT: [u8; 3] = [238, 242, 246];
pub(super) const INK: [u8; 3] = [28, 35, 42];
pub(super) const ACCENT: [u8; 3] = [32, 100, 154];

pub(super) fn pipette() -> Option<CustomCursorSource> {
    let mut image = Pixmap::new(24, 24)?;
    let mut outline = PathBuilder::new();
    outline.move_to(3., 20.);
    for (x, y) in [
        (4., 15.),
        (11., 8.),
        (10., 7.),
        (12., 5.),
        (14., 7.),
        (18., 3.),
        (21., 6.),
        (17., 10.),
        (19., 12.),
        (17., 14.),
        (16., 13.),
        (9., 20.),
        (3., 20.),
    ] {
        outline.line_to(x, y);
    }
    outline.close();
    let path = outline.finish()?;
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    image.fill_path(
        &path,
        &paint,
        tiny_skia::FillRule::Winding,
        Transform::identity(),
        None,
    );
    paint.set_color(Color::BLACK);
    image.stroke_path(
        &path,
        &paint,
        &Stroke {
            width: 1.6,
            line_join: LineJoin::Round,
            ..Stroke::default()
        },
        Transform::identity(),
        None,
    );
    CustomCursor::from_rgba(image.take(), 24, 24, 3, 20).ok()
}

pub(super) fn fill_rect(canvas: &mut PixmapMut<'_>, rect: Rect, color: Color) {
    // Panel backgrounds and the one-pixel selection border are axis-aligned.
    let mut paint = Paint {
        anti_alias: false,
        ..Paint::default()
    };
    paint.set_color(color);
    canvas.fill_rect(rect, &paint, Transform::identity(), None);
}

impl WindowUi {
    pub(super) fn label(&mut self, x: f32, y: f32, text: &str, size: f32, color: [u8; 3]) {
        let s = self.scale();
        self.fonts.draw(
            &mut self.canvas.as_mut(),
            Point::new(x * s, y * s),
            text,
            size * s,
            color,
        );
    }

    pub(super) fn button(
        &mut self,
        [x, y, width, height]: [f32; 4],
        label: &str,
        action: Action,
        bg: [u8; 3],
    ) {
        let scale = self.scale();
        let Some(bounds) = Rect::from_xywh(x * scale, y * scale, width * scale, height * scale)
        else {
            return;
        };

        self.fill(Some(bounds), Color::from_rgba8(bg[0], bg[1], bg[2], 255));
        self.label(x + 8., y + (height - 18.) / 2., label, 14., LIGHT);
        self.hits.push((bounds, action));
    }

    pub(super) fn fill(&mut self, rect: Option<Rect>, color: Color) {
        if let Some(rect) = rect {
            fill_rect(&mut self.canvas.as_mut(), rect, color);
        }
    }
}
