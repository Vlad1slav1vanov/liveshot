use super::{Action, WindowUi};
use crate::model::Point;
use tiny_skia::{Color, Paint, PixmapMut, Rect, Transform};

pub(super) const LIGHT: [u8; 3] = [238, 242, 246];
pub(super) const INK: [u8; 3] = [28, 35, 42];
pub(super) const ACCENT: [u8; 3] = [32, 100, 154];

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
