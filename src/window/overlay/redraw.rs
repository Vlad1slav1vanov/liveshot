use super::{
    Content, Damage, Fonts, Layout, Patch, Pixmap, buttons::panel_bounds, layout::borders,
    patch::fill_bounds, pixel_bounds,
};
use crate::window::damage::union;
use anyhow::{Context, Result};
use tiny_skia::{PixmapMut, Rect};

#[cfg(test)]
thread_local! {
    pub(super) static PATCH_ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Layout {
    pub(super) fn add_damage(&self, previous: &Self, damage: &mut Damage) {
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
                for border in borders(selection, self.scale) {
                    damage.add(border.and_then(rounded));
                }
            }
        }
        if self.handles != previous.handles {
            for handle in self.handles.into_iter().chain(previous.handles).flatten() {
                damage.add(fill_bounds(handle, self.window));
            }
        }
        if self.size != previous.size {
            for size in [&self.size, &previous.size].into_iter().flatten() {
                damage.add(fill_bounds(size.bounds, self.window));
            }
        }
        if self.mode != previous.mode {
            damage.add(self.selection.and_then(clip));
            damage.add(previous.selection.and_then(clip));
        }
        for (old, new) in previous
            .toolbar
            .panels
            .into_iter()
            .chain([previous.toolbar.popup])
            .zip(self.toolbar.panels.into_iter().chain([self.toolbar.popup]))
        {
            if old != new || previous.toolbar.hint != self.toolbar.hint {
                damage.add(old.and_then(|r| clip(panel_bounds(r, self.scale))));
                damage.add(new.and_then(|r| clip(panel_bounds(r, self.scale))));
            }
        }
        for (&old, &new) in previous.toolbar.slots.iter().zip(&self.toolbar.slots) {
            if old != new {
                damage.add(old.and_then(|button| clip(button.target.bounds)));
                damage.add(new.and_then(|button| clip(button.target.bounds)));
            }
        }
        if self.notice != previous.notice {
            for notice in [&previous.notice, &self.notice].into_iter().flatten() {
                damage.add(clip(panel_bounds(notice.bounds, self.scale)));
            }
        }
        if self.tooltip != previous.tooltip {
            for tooltip in [&previous.tooltip, &self.tooltip].into_iter().flatten() {
                damage.add(clip(tooltip.bounds));
            }
        }
        if self.draft != previous.draft {
            let bounds = [previous.draft, self.draft]
                .into_iter()
                .flatten()
                .map(|(_, bounds)| bounds)
                .reduce(union);
            damage.add(bounds.and_then(clip));
        }
        if self.text != previous.text {
            for text in [&self.text, &previous.text].into_iter().flatten() {
                damage.add(clip(text.bounds));
            }
        }
        if self.palette != previous.palette {
            for palette in [&self.palette, &previous.palette].into_iter().flatten() {
                damage.add(clip(panel_bounds(palette.bounds, self.scale)));
            }
        }
    }

    pub(super) fn redraw(
        &self,
        canvas: &mut Pixmap,
        fonts: &mut Fonts,
        content: &Content<'_>,
        damage: &Damage,
        base: &Pixmap,
        scratch: &mut Vec<u8>,
    ) -> Result<()> {
        if damage.full {
            canvas.data_mut().copy_from_slice(base.data());
            self.paint(
                &mut Patch {
                    pixels: canvas.as_mut(),
                    bounds: self.window,
                },
                fonts,
                content,
            );
        } else {
            for &bounds in &damage.regions {
                let width_bytes = bounds.width() as usize * 4;
                let stride = self.window.width() as usize * 4;
                let offset = bounds.top() as usize * stride + bounds.left() as usize * 4;
                let len = width_bytes * bounds.height() as usize;
                if scratch.len() < len {
                    #[cfg(test)]
                    if scratch.capacity() < len {
                        PATCH_ALLOCATIONS.set(PATCH_ALLOCATIONS.get() + 1);
                    }
                    scratch.resize(len, 0);
                }
                let bytes = &mut scratch[..len];
                for (y, row) in bytes.chunks_exact_mut(width_bytes).enumerate() {
                    let start = offset + y * stride;
                    row.copy_from_slice(&base.data()[start..start + width_bytes]);
                }
                let mut patch = Patch {
                    pixels: PixmapMut::from_bytes(bytes, bounds.width(), bounds.height())
                        .context("Invalid repaint bounds")?,
                    bounds,
                };
                self.paint(&mut patch, fonts, content);
                for (y, row) in bytes.chunks_exact(width_bytes).enumerate() {
                    let start = offset + y * stride;
                    canvas.data_mut()[start..start + width_bytes].copy_from_slice(row);
                }
            }
        }

        Ok(())
    }
}
