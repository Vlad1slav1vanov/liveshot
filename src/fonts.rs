use crate::model::Point;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};
use tiny_skia::{IntRect, Pixmap, PixmapMut, Rect};

#[derive(Default)]
pub struct Fonts {
    cache: Option<(FontSystem, SwashCache)>,
    #[cfg(test)]
    pub(crate) shaping_count: usize,
}

pub(crate) struct TextLayout {
    buffer: Option<Buffer>,
}

impl TextLayout {
    pub(crate) fn caret_x(&self, index: usize) -> f32 {
        let Some(run) = self
            .buffer
            .as_ref()
            .and_then(|buffer| buffer.layout_runs().next())
        else {
            return 0.;
        };
        for glyph in run.glyphs {
            if index >= glyph.start && index < glyph.end {
                let cluster = &run.text[glyph.start..glyph.end];
                let before = cluster
                    .char_indices()
                    .take_while(|(offset, _)| glyph.start + offset < index)
                    .count();
                let fraction = before as f32 / cluster.chars().count() as f32;
                return glyph.x
                    + glyph.w
                        * if glyph.level.is_rtl() {
                            1. - fraction
                        } else {
                            fraction
                        };
            }
        }
        run.glyphs.last().map_or(0., |glyph| {
            glyph.x + if glyph.level.is_rtl() { 0. } else { glyph.w }
        })
    }

    pub(crate) fn index_at(&self, x: f32) -> usize {
        self.buffer
            .as_ref()
            .and_then(|buffer| buffer.hit(x, 0.))
            .map_or(0, |cursor| cursor.index)
    }
}

impl Fonts {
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
            #[cfg(test)]
            shaping_count: 0,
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
        self.shape(text, size).map_or(0., |buffer| {
            buffer
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0., f32::max)
        })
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

    pub(crate) fn draw_heading(
        &mut self,
        canvas: &mut PixmapMut<'_>,
        at: Point,
        text: &str,
        size: f32,
        rgb: [u8; 3],
    ) {
        let layout = TextLayout {
            buffer: self.shape_weight(text, size, cosmic_text::Weight::SEMIBOLD),
        };
        self.draw_layout(canvas, at, &layout, rgb, None);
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
mod tests {
    use super::*;

    #[test]
    fn text_clipping_never_writes_outside_a_small_canvas() {
        let mut fonts = Fonts::default();
        let mut clipped = tiny_skia::Pixmap::new(2, 1000).unwrap();
        let mut expected = clipped.clone();
        let point = Point::new(-6., 980.);
        fonts.draw(&mut expected.as_mut(), point, "Проверка", 28., [255; 3]);
        fonts.draw_clipped(
            &mut clipped.as_mut(),
            point,
            "Проверка",
            28.,
            [255; 3],
            Some(IntRect::from_xywh(-10, -20, 800, 1400).unwrap()),
        );
        assert_eq!(clipped, expected);
    }

    #[test]
    fn wrapping_always_advances_even_when_one_character_is_too_wide() {
        let mut fonts = Fonts::default();
        for width in [-12., 0., 0.5, 2.] {
            let before = fonts.shaping_count;
            let lines = fonts.wrap("Яю", width, 14.);
            if width <= 0. {
                assert!(lines.is_empty());
                assert_eq!(fonts.shaping_count, before);
            } else {
                assert_eq!(lines.concat(), "Яю");
                assert_eq!(fonts.shaping_count - before, 1);
            }
        }
    }

    #[test]
    fn wrapping_preserves_empty_lines_and_recovers_after_a_narrow_frame() {
        let mut fonts = Fonts::default();
        let value = "Ошибка\n\nПовторите";
        assert!(fonts.wrap(value, -1., 14.).is_empty());
        assert_eq!(fonts.wrap(value, 200., 14.), ["Ошибка", "", "Повторите"]);
        assert_eq!(fonts.wrap("", 1., 14.), [""]);
    }

    #[test]
    fn wrapping_shapes_each_original_line_once() {
        let mut fonts = Fonts::default();
        for length in [10, 100, 1000] {
            let text = "Путь/".repeat(length);
            let before = fonts.shaping_count;
            let lines = fonts.wrap(&text, 140., 14.);
            assert_eq!(fonts.shaping_count - before, 1);
            assert_eq!(lines.concat(), text);
        }
    }

    #[test]
    fn wrapping_uses_current_width_and_font_metrics_after_preloading() {
        let text = "Снимки/Изображения/".repeat(16);
        let mut fonts = Fonts::default();
        let normal = fonts.wrap(&text, 200., 14.);
        let enlarged = fonts.wrap(&text, 200., 28.);
        let wider = fonts.wrap(&text, 400., 28.);
        assert!(enlarged.len() > normal.len());
        assert!(wider.len() < enlarged.len());
        assert_eq!(enlarged.concat(), text);

        let mut preloaded = Fonts::preload(["Liveshot", "Настройки"], 14.);
        assert_eq!(preloaded.wrap(&text, 200., 14.), normal);
        assert_eq!(preloaded.wrap(&text, 200., 28.), enlarged);
        assert_eq!(preloaded.wrap(&text, 400., 28.), wider);
    }
}
