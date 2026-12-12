use tiny_skia::IntRect;
pub(crate) fn rgb_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

pub fn selection(a: Point, b: Point, width: u32, height: u32) -> Option<IntRect> {
    let edge = |n: f32, limit: u32| n.round().clamp(0., limit as f32) as i32;
    let (ax, bx) = (edge(a.x, width), edge(b.x, width));
    let (ay, by) = (edge(a.y, height), edge(b.y, height));
    IntRect::from_ltrb(ax.min(bx), ay.min(by), ax.max(bx), ay.max(by))
}
