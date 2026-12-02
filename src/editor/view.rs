use crate::model::Point;
use tiny_skia::{Pixmap, Transform};

#[derive(Clone, Copy)]
pub struct View {
    pub scale: f32,
    x: f32,
    y: f32,
}

impl View {
    pub fn fit(src: &Pixmap, w: u32, h: u32) -> Self {
        let scale = (w as f32 / src.width() as f32).min(h as f32 / src.height() as f32);
        Self {
            scale,
            x: (w as f32 - src.width() as f32 * scale) / 2.,
            y: (h as f32 - src.height() as f32 * scale) / 2.,
        }
    }

    pub fn image(self, p: Point) -> Point {
        Point::new((p.x - self.x) / self.scale, (p.y - self.y) / self.scale)
    }

    pub fn screen(self, p: Point) -> Point {
        Point::new(p.x * self.scale + self.x, p.y * self.scale + self.y)
    }

    pub fn transform(self) -> Transform {
        Transform::from_row(self.scale, 0., 0., self.scale, self.x, self.y)
    }
}
