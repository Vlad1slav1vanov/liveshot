use super::{Fonts, LIGHT, Patch, buttons, rgb};
use tiny_skia::{Color, IntRect, Pixmap, Rect};

// Glyphs are immutable at a given DPI. Reusing these small tiles keeps the
// shaping engine off the pointer-move path as the width and height change.
pub(super) struct SizeDigits {
    pub(super) scale: f32,
    tiles: Vec<Pixmap>,
}

impl SizeDigits {
    const BACKGROUND: [u8; 3] = [27, 35, 48];

    pub(super) fn new(fonts: &mut Fonts, scale: f32) -> Option<Self> {
        let w = (9. * scale).round() as u32;
        let h = (19. * scale).round() as u32;
        let bounds = IntRect::from_xywh(0, 0, w, h)?;
        let mut tiles = Vec::with_capacity(11);
        for ch in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "×"] {
            let mut tile = Pixmap::new(w, h)?;
            tile.fill(rgb(Self::BACKGROUND));
            buttons::center_text(
                &mut Patch {
                    pixels: tile.as_mut(),
                    bounds,
                },
                fonts,
                bounds.to_rect(),
                ch,
                13. * scale,
                LIGHT,
                false,
            );
            tiles.push(tile);
        }
        Some(Self { scale, tiles })
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, r: Rect, label: &str) {
        let cell = self.tiles[0].width() as i32;
        let gap = cell / 2;
        let width = (label.chars().count() as i32 - 2) * cell + 2 * gap;
        let mut left = (r.x() + (r.width() - width as f32) / 2.).round() as i32;
        let top = (r.y() + (r.height() - self.tiles[0].height() as f32) / 2.).round() as i32;
        for ch in label.chars() {
            let index = match ch {
                '0'..='9' => ch as usize - '0' as usize,
                '×' => 10,
                _ => {
                    left += gap;
                    continue;
                }
            };
            patch.icon(&self.tiles[index], (left, top));
            left += cell;
        }
    }
}

#[derive(PartialEq)]
pub(super) struct SizeBadge {
    pub(super) bounds: Rect,
    pub(super) text: String,
    pixel: f32,
    pub(super) system_font: bool,
}

impl SizeBadge {
    pub(super) fn new(
        source: IntRect,
        selection: Rect,
        window: IntRect,
        scale: f32,
    ) -> Option<Self> {
        let text = format!("{} × {}", source.width(), source.height());
        let pixel = (1.5 * scale).round().max(1.);
        let pad = 3. * pixel;
        let chars = text.chars().count() as f32;
        let width = ((4. * chars - 1.) * pixel + 2. * pad)
            .max((9. * scale).round() * (chars - 1.) + (16. * scale).round());
        let height = (5. * pixel + 2. * pad).max((26. * scale).round());
        let gap = (8. * scale).round();
        let x = selection.left().min(window.width() as f32 - width).max(0.);
        let above = selection.top() - height - gap;
        let y = if above >= 0. {
            above
        } else {
            selection.top() + gap
        };
        let y = y.min(window.height() as f32 - height).max(0.);
        Some(Self {
            bounds: Rect::from_xywh(x.round(), y.round(), width, height)?,
            text,
            pixel,
            system_font: false,
        })
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, digits: Option<&SizeDigits>) {
        if self.system_font
            && let Some(digits) = digits
        {
            patch.rounded_rect(self.bounds, 6. * digits.scale, rgb(SizeDigits::BACKGROUND));
            digits.paint(patch, self.bounds, &self.text);
            return;
        }
        // The size is available during the first drag while system fonts load.
        const DIGITS: [[u8; 5]; 10] = [
            [7, 5, 5, 5, 7],
            [2, 6, 2, 2, 7],
            [7, 1, 7, 4, 7],
            [7, 1, 7, 1, 7],
            [5, 5, 7, 1, 1],
            [7, 4, 7, 1, 7],
            [7, 4, 7, 5, 7],
            [7, 1, 2, 2, 2],
            [7, 5, 7, 5, 7],
            [7, 5, 7, 1, 7],
        ];
        patch.fill(Some(self.bounds), Color::from_rgba8(25, 30, 38, 255));
        let pixel = self.pixel;
        for (index, glyph) in self.text.chars().enumerate() {
            let rows = match glyph {
                '0'..='9' => DIGITS[glyph as usize - '0' as usize],
                '×' => [0, 5, 2, 5, 0],
                _ => continue,
            };
            let x = self.bounds.left() + (3. + 4. * index as f32) * pixel;
            let y = self.bounds.top() + 3. * pixel;
            for (row, bits) in rows.into_iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        patch.fill(
                            Rect::from_xywh(
                                x + col as f32 * pixel,
                                y + row as f32 * pixel,
                                pixel,
                                pixel,
                            ),
                            Color::WHITE,
                        );
                    }
                }
            }
        }
    }
}
