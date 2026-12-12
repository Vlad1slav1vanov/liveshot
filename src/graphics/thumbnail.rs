use anyhow::{Context, Result};
use tiny_skia::Pixmap;
const MAX_WIDTH: u32 = 160;
const MAX_HEIGHT: u32 = 90;
pub(crate) fn thumbnail(w: u32, h: u32) -> Result<Pixmap> {
    let scale = (MAX_WIDTH as f64 / w as f64)
        .min(MAX_HEIGHT as f64 / h as f64)
        .min(1.);
    Pixmap::new(
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
    .context("Нет миниатюры")
}

pub(crate) fn snapshot(image: &Pixmap) -> Result<Pixmap> {
    let (w, h) = (image.width(), image.height());
    let mut preview = thumbnail(w, h)?;
    let scale = tiny_skia::Transform::from_scale(
        preview.width() as f32 / w as f32,
        preview.height() as f32 / h as f32,
    );
    preview.draw_pixmap(
        0,
        0,
        image.as_ref(),
        &tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        },
        scale,
        None,
    );
    Ok(preview)
}
