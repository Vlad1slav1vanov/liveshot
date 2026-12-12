use super::*;
use tiny_skia::{FillRule, Paint, PathBuilder};

impl Painter<'_> {
    pub(super) fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        let d = (radius * self.scale)
            .min(r.width() / 2.)
            .min(r.height() / 2.);
        let mut p = Paint::default();
        p.set_color(rgb(color));
        if d < 0.5 {
            self.canvas.fill_rect(r, &p, Transform::identity(), None);
            return;
        }
        let (x, y, right, bottom) = (r.left(), r.top(), r.right(), r.bottom());
        let k = d * 0.447715;
        let mut path = PathBuilder::new();
        path.move_to(x + d, y);
        path.line_to(right - d, y);
        path.cubic_to(right - k, y, right, y + k, right, y + d);
        path.line_to(right, bottom - d);
        path.cubic_to(right, bottom - k, right - k, bottom, right - d, bottom);
        path.line_to(x + d, bottom);
        path.cubic_to(x + k, bottom, x, bottom - k, x, bottom - d);
        path.line_to(x, y + d);
        path.cubic_to(x, y + k, x + k, y, x + d, y);
        path.close();
        if let Some(path) = path.finish() {
            self.canvas
                .fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub(super) fn bordered(&mut self, r: Rect, radius: f32, background: Color, edge: Color) {
        self.fill(r, radius, edge);
        if let Some(inside) = r.inset(self.scale, self.scale) {
            self.fill(inside, radius - 1., background);
        }
    }

    pub(super) fn text(
        &mut self,
        r: Rect,
        label: &Label,
        size: f32,
        color: Color,
        center: bool,
        bold: bool,
    ) {
        let size = size * self.scale;
        let mut x = r.left();
        if center {
            x += ((r.width() - label.normal(self.fonts, size).width()) / 2.).max(0.);
        }
        let p = Point::new(x, r.top() + (r.height() - 1.25 * size) / 2.);
        if bold && let Some(layout) = label.heading(self.fonts, size, r.width()) {
            self.fonts
                .draw_layout(&mut self.canvas.as_mut(), p, layout, color, None);
        } else {
            let layout = label.normal(self.fonts, size);
            self.fonts
                .draw_layout(&mut self.canvas.as_mut(), p, layout, color, r.round());
        }
    }
}
