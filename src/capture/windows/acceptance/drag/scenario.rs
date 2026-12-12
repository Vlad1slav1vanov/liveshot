use super::{INPUT_HZ, WARMUP};
use crate::{
    editor::{EditAction, Editor, Tool},
    model::Point,
};
use tiny_skia::IntSize;
const SIZES: [(u32, u32); 2] = [(1920, 1080), (3840, 2160)];

#[derive(Clone, Copy, Debug)]
pub(super) enum Scenario {
    Select,
    Resize,
    Arrow,
    Box,
    Pen,
    LongPen,
}

impl Scenario {
    const ALL: [Self; 5] = [
        Self::Select,
        Self::Resize,
        Self::Arrow,
        Self::Box,
        Self::Pen,
    ];

    pub(super) fn samples(self) -> u32 {
        match self {
            Self::Pen => 5 * INPUT_HZ,
            Self::LongPen => 30 * INPUT_HZ,
            _ => 180,
        }
    }

    pub(super) fn position(self, size: IntSize, step: u32) -> Point {
        let t = step as f32 / (WARMUP + self.samples()) as f32;
        let (x, y) = match self {
            Self::Select => (0.12 + 0.62 * t, 0.19 + 0.49 * t),
            Self::Resize => (0.72 + 0.18 * t, 0.66 + 0.17 * t),
            Self::Arrow | Self::Box => (0.22 + 0.44 * t, 0.27 + 0.34 * t),
            Self::Pen => (0.22 + 0.44 * t, 0.42 + 0.09 * (t * 28.).sin()),
            Self::LongPen => (
                0.45 + 0.22 * (t * 180.).sin(),
                0.42 + 0.16 * (t * 270.).sin(),
            ),
        };
        Point::new(x * size.width() as f32, y * size.height() as f32)
    }

    pub(super) fn begin(self, editor: &mut Editor, size: IntSize) {
        let start = self.position(size, 0);
        if !matches!(self, Self::Select) {
            editor.press(Scenario::Select.position(size, 0), 6.);
            editor.release(Self::Resize.position(size, 0));

            if !matches!(self, Self::Resize) {
                editor.apply(EditAction::Tool(Tool::Arrow));
                editor.press(Point::new(start.x + 30., start.y + 42.), 6.);
                editor.release(Point::new(start.x + 140., start.y + 80.));
                editor.apply(EditAction::Tool(Tool::Box));
                editor.press(Point::new(start.x + 40., start.y + 100.), 6.);
                editor.release(Point::new(start.x + 240., start.y + 160.));
            }
        }

        let tool = match self {
            Self::Select | Self::Resize => Tool::Select,
            Self::Arrow => Tool::Arrow,
            Self::Box => Tool::Box,
            Self::Pen | Self::LongPen => Tool::Pen,
        };
        if editor.tool != tool {
            editor.apply(EditAction::Tool(tool));
        }
        editor.press(start, 6.);
    }
}

pub(super) fn cases(long_pen: bool) -> impl Iterator<Item = (IntSize, Scenario)> {
    let scenarios = if long_pen {
        &[Scenario::LongPen][..]
    } else {
        &Scenario::ALL
    };
    SIZES.into_iter().flat_map(move |(width, height)| {
        scenarios
            .iter()
            .map(move |&scenario| (IntSize::from_wh(width, height).unwrap(), scenario))
    })
}
