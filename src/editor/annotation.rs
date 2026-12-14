use crate::{graphics::fonts::Fonts, model::Point};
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
    Pen(PenStroke),
    Text(Point, String),
}

pub(super) struct PenStroke {
    points: Vec<Point>,
    segment: Option<[Point; 2]>,
}

impl PenStroke {
    pub(super) fn new(start: Point) -> Self {
        Self {
            points: vec![start],
            segment: None,
        }
    }

    pub(super) fn set_straight(&mut self, straight: bool) -> bool {
        if self.segment.is_some() == straight {
            return false;
        }
        self.segment = straight.then(|| [self.points[0], self.points[self.points.len() - 1]]);
        self.points.len() > 2
    }

    pub(super) fn push(&mut self, point: Point) -> bool {
        if self.points.last() == Some(&point) {
            return false;
        }
        self.points.push(point);
        if let Some([_, end]) = &mut self.segment {
            *end = point;
        }
        true
    }

    pub(super) fn visible_points(&self) -> &[Point] {
        match &self.segment {
            Some([start, end]) if start == end => &self.points[..1],
            Some(segment) => segment,
            None => &self.points,
        }
    }

    pub(super) fn uses_running_bounds(&self) -> bool {
        self.segment.is_none() && self.points.len() > 1
    }

    pub(super) fn finish(&mut self) {
        if self.segment.is_some() {
            self.points = self.visible_points().to_vec();
            self.segment = None;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Extents {
    min: Point,
    max: Point,
}

impl Extents {
    pub(super) fn new(p: Point) -> Self {
        Self { min: p, max: p }
    }

    pub(super) fn include(&mut self, p: Point) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }

    pub(super) fn screen(self, xf: Transform, width: f32) -> Option<Rect> {
        let margin = width * xf.sx / 2. + 2.;
        Rect::from_ltrb(
            self.min.x * xf.sx + xf.tx - margin,
            self.min.y * xf.sy + xf.ty - margin,
            self.max.x * xf.sx + xf.tx + margin,
            self.max.y * xf.sy + xf.ty + margin,
        )
    }
}

pub(crate) struct Mark {
    pub(super) shape: Shape,
    pub(super) rgb: [u8; 3],
    pub(super) width: f32,
}

impl Mark {
    pub(crate) fn is_caption(&self) -> bool {
        matches!(self.shape, Shape::Text(..))
    }

    pub(crate) fn rendered_bounds(
        &self,
        xf: Transform,
        viewport: Rect,
        fonts: &mut Fonts,
    ) -> Option<Rect> {
        if let Shape::Text(point, text) = &self.shape {
            let mut at = tiny_skia::Point::from_xy(point.x, point.y);
            xf.map_point(&mut at);
            return fonts.text_bounds(
                Point::new(at.x, at.y),
                text,
                (16. + self.width * 2.) * xf.sx,
            );
        }
        self.bounds(xf, viewport)
    }

    pub(super) fn bounds(&self, xf: Transform, viewport: Rect) -> Option<Rect> {
        let bounds = match &self.shape {
            Shape::Arrow(a, b) | Shape::Box(a, b) => {
                let mut bounds = Extents::new(*a);
                bounds.include(*b);
                if matches!(self.shape, Shape::Arrow(..))
                    && let Some(head) = arrow_head(*a, *b, self.width)
                {
                    for point in head {
                        bounds.include(point);
                    }
                }
                bounds
            }
            Shape::Pen(stroke) => {
                let (&first, rest) = stroke.visible_points().split_first()?;
                let mut bounds = Extents::new(first);
                if rest.is_empty() {
                    bounds.include(Point::new(first.x + 0.01, first.y));
                }
                for &point in rest {
                    bounds.include(point);
                }
                bounds
            }
            Shape::Text(_, text) => return (!text.is_empty()).then_some(viewport),
        };
        bounds.screen(xf, self.width)
    }

    pub(crate) fn draw(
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
            Shape::Pen(stroke) => {
                let Some((a, rest)) = stroke.visible_points().split_first() else {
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
