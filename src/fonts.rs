use crate::model::Point;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache};
use tiny_skia::{Pixmap, PixmapMut};

#[derive(Default)]
pub struct Fonts {
    cache: Option<(FontSystem, SwashCache)>,
    pub(crate) labels_deferred: bool,
}

impl Fonts {
    pub(crate) fn preload(labels: impl IntoIterator<Item = &'static str>, size: f32) -> Self {
        let system = FontSystem::new();
        let has_fonts = system.db().faces().next().is_some();
        let mut fonts = Self {
            cache: has_fonts.then(|| (system, SwashCache::new())),
            labels_deferred: false,
        };
        if has_fonts && let Some(mut target) = Pixmap::new(1, 1) {
            for label in labels {
                fonts.draw(
                    &mut target.as_mut(),
                    Point::default(),
                    label,
                    size,
                    [255; 3],
                );
            }
        }
        fonts
    }

    pub fn draw(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        at: Point,
        text: &str,
        size: f32,
        rgb: [u8; 3],
    ) {
        if text.is_empty() || size < 1. {
            return;
        }

        let (system, cache) = self.cache.get_or_insert_with(|| {
            let system = FontSystem::new();

            if system.db().faces().next().is_none() {
                let message = "Установите системный шрифт для отображения текста в Liveshot.";
                eprintln!("{message}");
                #[cfg(windows)]
                rfd::MessageDialog::new()
                    .set_title("Liveshot")
                    .set_description(message)
                    .show();
            }
            (system, SwashCache::new())
        });

        if system.db().faces().next().is_none() {
            return;
        }

        let mut buffer = Buffer::new(system, Metrics::new(size, size * 1.25));
        buffer.set_text(
            system,
            text,
            &Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(system, false);

        let width = canvas.width() as i32;
        let height = canvas.height() as i32;
        let pixels = canvas.data_mut();

        buffer.draw(
            system,
            cache,
            cosmic_text::Color::rgb(rgb[0], rgb[1], rgb[2]),
            |x, y, w, h, c| {
                let x = x + at.x.round() as i32;
                let y = y + at.y.round() as i32;
                let alpha = u32::from(c.a());
                for row in y.max(0)..(y + h as i32).min(height) {
                    for col in x.max(0)..(x + w as i32).min(width) {
                        let i = 4 * (row as usize * width as usize + col as usize);
                        for (dst, src) in pixels[i..i + 3].iter_mut().zip([c.r(), c.g(), c.b()]) {
                            *dst =
                                ((u32::from(src) * alpha + u32::from(*dst) * (255 - alpha) + 127)
                                    / 255) as u8;
                        }
                        pixels[i + 3] =
                            (alpha + (u32::from(pixels[i + 3]) * (255 - alpha) + 127) / 255) as u8;
                    }
                }
            },
        );
    }
}
