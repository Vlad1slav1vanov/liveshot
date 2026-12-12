use tiny_skia::{Color, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, Rect, Stroke, Transform};
use winit::window::{CustomCursor, CustomCursorSource};

pub(super) const LIGHT: [u8; 3] = [238, 242, 246];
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

pub(super) fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

pub(super) fn outline(rect: Rect, stroke: f32) -> [Option<Rect>; 4] {
    [
        Rect::from_xywh(rect.left(), rect.top(), rect.width(), stroke),
        Rect::from_xywh(rect.left(), rect.bottom() - stroke, rect.width(), stroke),
        Rect::from_xywh(rect.left(), rect.top(), stroke, rect.height()),
        Rect::from_xywh(rect.right() - stroke, rect.top(), stroke, rect.height()),
    ]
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
