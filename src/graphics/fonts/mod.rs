mod layout;
use crate::model::Point;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};
pub(crate) use layout::TextLayout;
use tiny_skia::{IntRect, Pixmap, PixmapMut, Rect};

pub struct Fonts {
    generation: u64,
    cache: Option<(FontSystem, SwashCache)>,
    #[cfg(test)]
    pub(crate) shaping_count: usize,
}

impl Default for Fonts {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            generation: NEXT.fetch_add(1, Ordering::Relaxed),
            cache: None,
            #[cfg(test)]
            shaping_count: 0,
        }
    }
}

impl Fonts {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn ready(&self) -> bool {
        self.cache.is_some()
    }

    pub(crate) fn supports(&mut self, text: &str) -> bool {
        self.shape(text, 14.).is_some_and(|buffer| {
            buffer
                .layout_runs()
                .flat_map(|run| run.glyphs)
                .all(|glyph| glyph.glyph_id != 0)
        })
    }

    pub(crate) fn preload(labels: impl IntoIterator<Item = &'static str>, size: f32) -> Self {
        let system = FontSystem::new();
        let has_fonts = system.db().faces().next().is_some();
        let mut fonts = Self {
            cache: has_fonts.then(|| (system, SwashCache::new())),
            ..Default::default()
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
        self.draw_clipped(canvas, at, text, size, rgb, None);
    }

    pub(crate) fn width(&mut self, text: &str, size: f32) -> f32 {
        self.line_layout(text, size).width()
    }

    pub(crate) fn line_layout(&mut self, text: &str, size: f32) -> TextLayout {
        TextLayout {
            buffer: self.shape(text, size),
        }
    }

    pub(crate) fn wrap<'a>(&mut self, text: &'a str, width: f32, size: f32) -> Vec<&'a str> {
        if width <= 0. {
            return Vec::new();
        }
        let mut lines = Vec::new();
        for line in text.split('\n') {
            let Some(mut buffer) = self.shape(line, size) else {
                lines.push(line);
                continue;
            };
            if let Some((system, _)) = &mut self.cache {
                buffer.set_wrap(system, Wrap::Glyph);
                buffer.set_size(system, Some(width), None);
            }
            let mut start = 0;
            for run in buffer.layout_runs().skip(1) {
                if let Some(end) = run.glyphs.iter().map(|glyph| glyph.start).min()
                    && end > start
                {
                    lines.push(&line[start..end]);
                    start = end;
                }
            }
            lines.push(&line[start..]);
        }
        lines
    }

    pub(crate) fn text_bounds(&mut self, at: Point, text: &str, size: f32) -> Option<Rect> {
        let buffer = self.shape(text, size)?;
        let (system, cache) = self.cache.as_mut()?;
        let mut bounds: Option<Rect> = None;
        buffer.draw(
            system,
            cache,
            cosmic_text::Color::rgb(255, 255, 255),
            |x, y, w, h, color| {
                if color.a() == 0 {
                    return;
                }
                if let Some(pixel) = Rect::from_xywh(
                    at.x.round() + x as f32,
                    at.y.round() + y as f32,
                    w as f32,
                    h as f32,
                ) {
                    bounds = Some(bounds.map_or(pixel, |old| {
                        Rect::from_ltrb(
                            old.left().min(pixel.left()),
                            old.top().min(pixel.top()),
                            old.right().max(pixel.right()),
                            old.bottom().max(pixel.bottom()),
                        )
                        .unwrap_or(old)
                    }));
                }
            },
        );
        bounds
    }

    fn shape(&mut self, text: &str, size: f32) -> Option<Buffer> {
        self.shape_weight(text, size, cosmic_text::Weight::NORMAL)
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn draw_heading(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        at: Point,
        text: &str,
        size: f32,
        rgb: [u8; 3],
    ) {
        let layout = self.heading_layout(text, size);
        self.draw_layout(canvas, at, &layout, rgb, None);
    }

    pub(crate) fn heading_layout(&mut self, text: &str, size: f32) -> TextLayout {
        TextLayout {
            buffer: self.shape_weight(text, size, cosmic_text::Weight::SEMIBOLD),
        }
    }

    fn shape_weight(
        &mut self,
        text: &str,
        size: f32,
        weight: cosmic_text::Weight,
    ) -> Option<Buffer> {
        if text.is_empty() || size < 1. {
            return None;
        }

        let (system, _) = self.cache.get_or_insert_with(|| {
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

        system.db().faces().next()?;

        #[cfg(test)]
        {
            self.shaping_count += 1;
        }

        let mut buffer = Buffer::new(system, Metrics::new(size, size * 1.25));
        buffer.set_text(
            system,
            text,
            &Attrs::new().family(Family::SansSerif).weight(weight),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(system, false);
        Some(buffer)
    }

    pub(crate) fn draw_clipped(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        at: Point,
        text: &str,
        size: f32,
        rgb: [u8; 3],
        clip: Option<IntRect>,
    ) {
        let layout = self.line_layout(text, size);
        self.draw_layout(canvas, at, &layout, rgb, clip);
    }

    pub(crate) fn draw_layout(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        at: Point,
        layout: &TextLayout,
        rgb: [u8; 3],
        clip: Option<IntRect>,
    ) {
        let Some(buffer) = &layout.buffer else {
            return;
        };
        let Some((system, cache)) = &mut self.cache else {
            return;
        };

        let width = canvas.width() as i32;
        let height = canvas.height() as i32;
        let [left, top, right, bottom] = clip.map_or([0, 0, width, height], |clip| {
            [
                clip.left().max(0),
                clip.top().max(0),
                clip.right().min(width),
                clip.bottom().min(height),
            ]
        });
        let pixels = canvas.data_mut();

        buffer.draw(
            system,
            cache,
            cosmic_text::Color::rgb(rgb[0], rgb[1], rgb[2]),
            |x, y, w, h, c| {
                let x = x + at.x.round() as i32;
                let y = y + at.y.round() as i32;
                let alpha = u32::from(c.a());
                for row in y.max(top)..(y + h as i32).min(bottom) {
                    for col in x.max(left)..(x + w as i32).min(right) {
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

#[cfg(test)]
mod tests;
