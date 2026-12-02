use super::{
    WindowUi,
    background::{Background, BackgroundUpdate},
    damage::{Damage, pixel_bounds, union},
    surface::FrameUpdate,
    toolbar::Toolbar,
    widgets::{LIGHT, fill_rect},
};
use crate::{
    editor::{Editor, View},
    fonts::Fonts,
    model::Point,
};
use anyhow::{Context, Result};
use tiny_skia::{Color, IntRect, Pixmap, PixmapMut, Rect};

#[cfg(test)]
mod tests;

impl WindowUi {
    pub fn present_editor(&mut self, editor: &Editor, notice: &str) -> Result<()> {
        self.present_editor_with(editor, notice, || {})
    }

    pub(crate) fn present_editor_with(
        &mut self,
        editor: &Editor,
        notice: &str,
        composed: impl FnOnce(),
    ) -> Result<()> {
        if let Some(trace) = &mut self.trace {
            trace.composition_started();
        }
        let preview_presented = std::mem::take(&mut self.preview_presented);
        let prepared = self
            .trace
            .as_ref()
            .map(|_| super::interaction_trace::ticks());
        self.prepare()?;
        if let Some(trace) = &mut self.trace
            && let Some(started) = prepared
        {
            trace.stage("canvas", started, super::interaction_trace::ticks());
        }
        let damage = self.preview.render(
            &mut self.canvas,
            &mut self.fonts,
            editor,
            notice,
            self.window.scale_factor(),
        )?;
        self.hits.extend(
            self.preview
                .buttons()
                .map(|button| (button.bounds, button.action)),
        );
        composed();
        Self::present_pixels(
            &mut self.surface,
            &self.window,
            &self.canvas,
            if !preview_presented {
                FrameUpdate::Full("preview_invalidated")
            } else if damage.full {
                FrameUpdate::Full("full_composition")
            } else {
                FrameUpdate::Partial(&damage.regions)
            },
            &mut self.output_history,
            self.trace.as_mut(),
        )?;
        self.preview_presented = true;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Preview {
    background: Background,
    layout: Option<Layout>,
    notice: String,
    patch: Vec<u8>,
}

impl Preview {
    fn buttons(&self) -> impl Iterator<Item = &super::toolbar::Button> {
        self.layout
            .iter()
            .flat_map(|layout| layout.toolbar.buttons())
    }

    fn render(
        &mut self,
        canvas: &mut Pixmap,
        fonts: &mut Fonts,
        editor: &Editor,
        notice: &str,
        scale: f64,
    ) -> Result<Damage> {
        let size = (canvas.width(), canvas.height());
        let window = IntRect::from_xywh(0, 0, size.0, size.1).context("Window is too large")?;
        let view = View::fit(&editor.frame.pixels, size.0, size.1);
        let update = self.background.update(editor, fonts, view, size, scale)?;
        let layout = Layout::new(editor, view, window, scale as f32, !fonts.labels_deferred);
        let base = self.background.image(editor);
        let mut damage = Damage::default();

        if let Some(previous) = &self.layout
            && !matches!(update, BackgroundUpdate::Rebuilt)
            && self.notice == notice
        {
            layout.add_damage(previous, &mut damage);
            if let BackgroundUpdate::Appended(bounds) = update {
                damage.add(pixel_bounds(bounds, window));
            }
            damage.prefer_full(window);
        } else {
            damage.full = true;
        }

        if damage.full {
            canvas.data_mut().copy_from_slice(base.data());
            layout.paint(
                &mut Patch {
                    pixels: canvas.as_mut(),
                    bounds: window,
                },
                fonts,
                editor,
                view,
                notice,
            );
        } else {
            for &bounds in &damage.regions {
                let width_bytes = bounds.width() as usize * 4;
                let stride = size.0 as usize * 4;
                let offset = bounds.top() as usize * stride + bounds.left() as usize * 4;
                let len = width_bytes * bounds.height() as usize;
                if self.patch.len() < len {
                    self.patch.resize(len, 0);
                }
                let bytes = &mut self.patch[..len];
                for (y, row) in bytes.chunks_exact_mut(width_bytes).enumerate() {
                    let start = offset + y * stride;
                    row.copy_from_slice(&base.data()[start..start + width_bytes]);
                }
                let mut patch = Patch {
                    pixels: PixmapMut::from_bytes(bytes, bounds.width(), bounds.height())
                        .context("Invalid repaint bounds")?,
                    bounds,
                };
                layout.paint(&mut patch, fonts, editor, view, notice);
                for (y, row) in bytes.chunks_exact(width_bytes).enumerate() {
                    let start = offset + y * stride;
                    canvas.data_mut()[start..start + width_bytes].copy_from_slice(row);
                }
            }
        }

        self.layout = Some(layout);
        if self.notice != notice {
            self.notice.clear();
            self.notice.push_str(notice);
        }
        Ok(damage)
    }
}

struct Layout {
    window: IntRect,
    scale: f32,
    selection: Option<Rect>,
    toolbar: Toolbar,
    draft: Option<(u64, Rect)>,
    labels: bool,
}

impl Layout {
    fn new(editor: &Editor, view: View, window: IntRect, scale: f32, labels: bool) -> Self {
        let selection = editor.rect.and_then(|rect| {
            let start = view.screen(Point::new(rect.left() as f32, rect.top() as f32));
            let end = view.screen(Point::new(rect.right() as f32, rect.bottom() as f32));
            Rect::from_ltrb(start.x, start.y, end.x, end.y)
        });
        let toolbar = Toolbar::layout(
            editor,
            selection,
            window.width() as f32,
            window.height() as f32,
            scale,
        );
        Self {
            window,
            scale,
            selection,
            toolbar,
            draft: editor.draft_bounds(view.transform(), window.to_rect()),
            labels,
        }
    }

    fn add_damage(&self, previous: &Self, damage: &mut Damage) {
        let clip = |rect: Rect| pixel_bounds(rect, self.window);
        if self.selection != previous.selection {
            let rounded = |rect: Rect| fill_bounds(rect, self.window);
            let pixel_aligned = [previous.selection, self.selection]
                .into_iter()
                .flatten()
                .all(|rect| {
                    [rect.left(), rect.right(), rect.top(), rect.bottom()]
                        .into_iter()
                        .all(|edge| edge.fract() == 0.)
                });
            if pixel_aligned {
                let old = previous.selection.and_then(rounded);
                let new = self.selection.and_then(rounded);
                damage.add_difference(old, new);
                damage.add_difference(new, old);
            } else {
                // At fractional scales the four independently rounded shades can overlap.
                for (old, new) in previous.shades().into_iter().zip(self.shades()) {
                    let old = old.and_then(rounded);
                    let new = new.and_then(rounded);
                    damage.add_difference(old, new);
                    damage.add_difference(new, old);
                }
            }

            for selection in [previous.selection, self.selection].into_iter().flatten() {
                for border in borders(selection) {
                    damage.add(border.and_then(rounded));
                }
            }
        }
        if self.toolbar != previous.toolbar || self.labels != previous.labels {
            damage.add(previous.toolbar.painted_bounds(self.scale).and_then(clip));
            damage.add(self.toolbar.painted_bounds(self.scale).and_then(clip));
        }
        if self.draft != previous.draft {
            let bounds = [previous.draft, self.draft]
                .into_iter()
                .flatten()
                .map(|(_, bounds)| bounds)
                .reduce(union);
            damage.add(bounds.and_then(clip));
        }
    }

    fn shades(&self) -> [Option<Rect>; 4] {
        let w = self.window.width() as f32;
        let h = self.window.height() as f32;
        let Some(selection) = self.selection else {
            return [Some(self.window.to_rect()), None, None, None];
        };
        let (left, top, right, bottom) = (
            selection.left(),
            selection.top(),
            selection.right(),
            selection.bottom(),
        );
        [
            (0., 0., w, top),
            (0., bottom, w, h),
            (0., top, left, bottom),
            (right, top, w, bottom),
        ]
        .map(|(x0, y0, x1, y1)| Rect::from_ltrb(x0, y0, x1, y1))
    }

    fn paint(
        &self,
        patch: &mut Patch<'_>,
        fonts: &mut Fonts,
        editor: &Editor,
        view: View,
        notice: &str,
    ) {
        if self
            .draft
            .is_some_and(|(_, bounds)| patch.intersects(bounds))
        {
            editor.draw_draft(
                &mut patch.pixels,
                fonts,
                view.transform(),
                (patch.bounds.left(), patch.bounds.top()),
            );
        }
        for rect in self.shades() {
            patch.shade(rect);
        }
        if let Some(selection) = self.selection {
            for border in borders(selection) {
                patch.fill(border, Color::WHITE);
            }
        }

        let scale = self.scale;
        for button in self.toolbar.buttons() {
            if patch.intersects(button.painted_bounds(scale)) {
                let [r, g, b] = button.color;
                patch.fill(Some(button.bounds), Color::from_rgba8(r, g, b, 255));
                if self.labels {
                    patch.label(fonts, button.label_at, button.label, 14. * scale);
                }
            }
        }

        if !notice.is_empty() {
            let w = self.window.width() as f32;
            let h = self.window.height() as f32;
            patch.fill(
                Rect::from_xywh(0., (h - 50. * scale).max(0.), w, 50. * scale),
                Color::from_rgba8(29, 35, 40, 255),
            );
            patch.label(
                fonts,
                Point::new(10. * scale, (h / scale - 48.).max(0.) * scale),
                notice,
                13. * scale,
            );
        }
    }
}

fn borders(selection: Rect) -> [Option<Rect>; 4] {
    let (left, top, right, bottom) = (
        selection.left(),
        selection.top(),
        selection.right(),
        selection.bottom(),
    );
    [
        (left, top, right - left, 1.),
        (left, bottom - 1., right - left, 1.),
        (left, top, 1., bottom - top),
        (right - 1., top, 1., bottom - top),
    ]
    .map(|(x, y, w, h)| Rect::from_xywh(x, y, w, h))
}

struct Patch<'a> {
    pixels: PixmapMut<'a>,
    bounds: IntRect,
}

fn fill_bounds(rect: Rect, clip: IntRect) -> Option<IntRect> {
    rect.round()?.intersect(&clip)
}

impl Patch<'_> {
    fn intersects(&self, rect: Rect) -> bool {
        rect.intersect(&self.bounds.to_rect()).is_some()
    }

    fn fill(&mut self, rect: Option<Rect>, color: Color) {
        if let Some(local) = self.local_bounds(rect) {
            fill_rect(&mut self.pixels, local.to_rect(), color);
        }
    }

    fn shade(&mut self, rect: Option<Rect>) {
        let Some(rect) = self.local_bounds(rect) else {
            return;
        };
        let stride = self.pixels.width() as usize * 4;
        let offset = rect.left() as usize * 4;
        let width_bytes = rect.width() as usize * 4;
        let pixels = self.pixels.data_mut();
        for y in rect.top() as usize..rect.bottom() as usize {
            let start = y * stride + offset;
            shade_pixels(&mut pixels[start..start + width_bytes]);
        }
    }

    fn local_bounds(&self, rect: Option<Rect>) -> Option<IntRect> {
        // Match the full-size non-antialiased rectangle before clipping to a patch.
        fill_bounds(rect?, self.bounds)?.translate(-self.bounds.left(), -self.bounds.top())
    }

    fn label(&mut self, fonts: &mut Fonts, at: Point, text: &str, size: f32) {
        let local = Point::new(
            at.x.round() - self.bounds.left() as f32,
            at.y.round() - self.bounds.top() as f32,
        );
        fonts.draw(&mut self.pixels, local, text, size, LIGHT);
    }
}

fn shade_pixels(bytes: &mut [u8]) {
    // The selection tint is premultiplied RGBA [6, 8, 11, 128]. Keep the
    // same integer source-over rounding as the tiny-skia solid fill.
    let remaining = |channel: u8| ((u16::from(channel) * 127 + 255) >> 8) as u8;
    for [r, g, b, a] in bytes.as_chunks_mut::<4>().0 {
        *r = 6 + remaining(*r);
        *g = 8 + remaining(*g);
        *b = 11 + remaining(*b);
        *a = 128 + remaining(*a);
    }
}
