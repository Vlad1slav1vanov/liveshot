use crate::{fonts::Fonts, model::Point};
use tiny_skia::{Paint, PathBuilder, PixmapMut, Rect, Stroke, Transform};

pub(crate) const PALETTE: [[u8; 3]; 6] = [
    [242, 65, 58],
    [255, 194, 44],
    [44, 192, 132],
    [56, 142, 255],
    [255, 255, 255],
    [22, 25, 30],
];
fn paint(rgb: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
    p
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Arrow,
    Box,
    Pen,
    Text,
}

pub(super) enum Shape {
    Arrow(Point, Point),
    Box(Point, Point),
    Pen(Vec<Point>),
    Text(Point, String),
}

pub(super) struct Mark {
    pub(super) shape: Shape,
    pub(super) rgb: [u8; 3],
    pub(super) width: f32,
}

impl Mark {
    pub(super) fn rendered_bounds(
        &self,
        xf: Transform,
        viewport: Rect,
        fonts: &mut Fonts,
    ) -> Option<Rect> {
        if let Shape::Text(point, text) = &self.shape {
            let mut at = tiny_skia::Point::from_xy(point.x, point.y);
            xf.map_point(&mut at);
            return fonts
                .text_bounds(
                    Point::new(at.x, at.y),
                    text,
                    (16. + self.width * 2.) * xf.sx,
                )
                .or_else(|| (!text.is_empty()).then_some(viewport));
        }
        self.bounds(xf, viewport)
    }

    pub(super) fn bounds(&self, xf: Transform, viewport: Rect) -> Option<Rect> {
        let (first, last) = match &self.shape {
            Shape::Arrow(a, b) | Shape::Box(a, b) => (*a, *b),
            Shape::Pen(points) => (*points.first()?, *points.last()?),
            Shape::Text(_, text) => return (!text.is_empty()).then_some(viewport),
        };
        let mut left = first.x.min(last.x);
        let mut right = first.x.max(last.x);
        let mut top = first.y.min(last.y);
        let mut bottom = first.y.max(last.y);
        let mut include = |p: Point| {
            left = left.min(p.x);
            right = right.max(p.x);
            top = top.min(p.y);
            bottom = bottom.max(p.y);
        };
        match &self.shape {
            Shape::Pen(points) => {
                if points.len() == 1 {
                    include(Point::new(first.x + 0.01, first.y));
                } else {
                    points.iter().copied().for_each(&mut include);
                }
            }
            Shape::Arrow(a, b) => arrow_head(*a, *b, self.width)
                .into_iter()
                .flatten()
                .for_each(&mut include),
            _ => {}
        }
        let margin = self.width * xf.sx / 2. + 2.;
        Rect::from_ltrb(
            left * xf.sx + xf.tx - margin,
            top * xf.sy + xf.ty - margin,
            right * xf.sx + xf.tx + margin,
            bottom * xf.sy + xf.ty + margin,
        )
    }

    pub(super) fn draw(
        &self,
        canvas: &mut PixmapMut<'_>,
        fonts: &mut Fonts,
        xf: Transform,
        origin: (i32, i32),
    ) {
        let mut path = PathBuilder::new();
        match &self.shape {
            Shape::Text(p, text) => {
                let mut at = tiny_skia::Point::from_xy(p.x, p.y);
                xf.map_point(&mut at);
                fonts.draw(
                    canvas,
                    Point::new(
                        at.x.round() - origin.0 as f32,
                        at.y.round() - origin.1 as f32,
                    ),
                    text,
                    (16. + self.width * 2.) * xf.sx,
                    self.rgb,
                );
                return;
            }
            Shape::Box(a, b) => {
                if let Some(rect) =
                    Rect::from_ltrb(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
                {
                    path.push_rect(rect);
                }
            }
            Shape::Arrow(a, b) => {
                path.move_to(a.x, a.y);
                path.line_to(b.x, b.y);

                if let Some([left, right]) = arrow_head(*a, *b, self.width) {
                    path.move_to(left.x, left.y);
                    path.line_to(b.x, b.y);
                    path.line_to(right.x, right.y);
                }
            }
            Shape::Pen(points) => {
                let Some((a, rest)) = points.split_first() else {
                    return;
                };

                path.move_to(a.x, a.y);
                if rest.is_empty() {
                    path.line_to(a.x + 0.01, a.y);
                }
                for b in rest {
                    path.line_to(b.x, b.y);
                }
            }
        }

        let stroke = Stroke {
            width: self.width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };

        if let Some(path) = path.finish() {
            canvas.stroke_path(
                &path,
                &paint(self.rgb),
                &stroke,
                xf.post_translate(-(origin.0 as f32), -(origin.1 as f32)),
                None,
            );
        }
    }
}

fn arrow_head(a: Point, b: Point, width: f32) -> Option<[Point; 2]> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.hypot(dy);
    if length <= 0. {
        return None;
    }
    let head = (5. * width).clamp(9., 30.).min(length * 0.65);
    let (u, v) = (head * dx / length, head * dy / length);
    Some([
        Point::new(b.x - u + v * 0.55, b.y - v - u * 0.55),
        Point::new(b.x - u - v * 0.55, b.y - v + u * 0.55),
    ])
}
