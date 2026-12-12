use super::annotation::Extents;
use crate::model::{Point, selection};
use tiny_skia::IntRect;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorCursor {
    Crosshair,
    Move,
    NsResize,
    EwResize,
    NwseResize,
    NeswResize,
}

pub(crate) const HANDLE_RADIUS: f32 = 6.;

#[derive(Clone, Copy)]
pub(crate) struct Handle(i8, i8);

impl Handle {
    pub(crate) const ALL: [Self; 8] = [
        Self(-1, -1),
        Self(0, -1),
        Self(1, -1),
        Self(1, 0),
        Self(1, 1),
        Self(0, 1),
        Self(-1, 1),
        Self(-1, 0),
    ];

    pub(crate) fn center(self, rect: IntRect) -> Point {
        let edge = |side, low: i32, high: i32| match side {
            -1 => low as f32,
            1 => high as f32,
            _ => (low as f32 + high as f32) / 2.,
        };
        Point::new(
            edge(self.0, rect.left(), rect.right()),
            edge(self.1, rect.top(), rect.bottom()),
        )
    }

    pub(super) fn pick(rect: IntRect, point: Point, radius: f32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .filter_map(|handle| {
                let center = handle.center(rect);
                let dx = (point.x - center.x).abs();
                let dy = (point.y - center.y).abs();
                (dx <= radius && dy <= radius).then_some((handle, dx * dx + dy * dy))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(handle, _)| handle)
    }

    pub(super) fn cursor(self) -> EditorCursor {
        match (self.0, self.1) {
            (0, _) => EditorCursor::NsResize,
            (_, 0) => EditorCursor::EwResize,
            (x, y) if x == y => EditorCursor::NwseResize,
            _ => EditorCursor::NeswResize,
        }
    }

    fn resize(self, rect: IntRect, point: Point, width: u32, height: u32) -> Option<IntRect> {
        let (left, right) = resize_axis(self.0, rect.left(), rect.right(), point.x, width);
        let (top, bottom) = resize_axis(self.1, rect.top(), rect.bottom(), point.y, height);
        IntRect::from_ltrb(left, top, right, bottom)
    }
}

fn resize_axis(side: i8, low: i32, high: i32, at: f32, limit: u32) -> (i32, i32) {
    let fixed = match side {
        -1 => high,
        1 => low,
        _ => return (low, high),
    };
    let mut at = at.round().clamp(0., limit as f32) as i32;
    if at == fixed {
        at += i32::from(side);
    }
    (at.min(fixed), at.max(fixed))
}

#[derive(Clone, Copy)]
pub(super) enum Gesture {
    Create(Point),
    Move {
        rect: IntRect,
        start: Point,
    },
    Resize {
        rect: IntRect,
        start: Point,
        handle: Handle,
    },
    Draw(Extents),
}

impl Gesture {
    pub(super) fn selection(self, point: Point, width: u32, height: u32) -> Option<IntRect> {
        match self {
            Self::Create(start) => selection(start, point, width, height),
            Self::Move { rect, start } => {
                let x = (rect.x() as f32 + point.x - start.x)
                    .round()
                    .clamp(0., (width - rect.width()) as f32) as i32;
                let y = (rect.y() as f32 + point.y - start.y)
                    .round()
                    .clamp(0., (height - rect.height()) as f32) as i32;
                IntRect::from_xywh(x, y, rect.width(), rect.height())
            }
            Self::Resize { rect, start, .. } if start == point => Some(rect),
            Self::Resize { rect, handle, .. } => handle.resize(rect, point, width, height),
            Self::Draw(_) => None,
        }
    }
}

pub(super) fn contains(rect: IntRect, point: Point) -> bool {
    point.x >= rect.left() as f32
        && point.x < rect.right() as f32
        && point.y >= rect.top() as f32
        && point.y < rect.bottom() as f32
}
