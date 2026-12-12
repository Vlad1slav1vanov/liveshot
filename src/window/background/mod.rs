use crate::{
    editor::{Editor, View},
    graphics::fonts::Fonts,
};
use anyhow::{Context, Result};
use tiny_skia::{Color, IntRect, Pixmap, Rect};

#[cfg(test)]
mod tests;

struct CaptionRestore {
    bounds: IntRect,
    pixels: Pixmap,
}

impl CaptionRestore {
    fn restore(self, image: &mut Pixmap) -> Rect {
        // Copy the original antialiased pixels; re-rasterizing into a translated
        // viewport can change coverage near stroke edges.
        let stride = image.width() as usize * 4;
        let offset = self.bounds.top() as usize * stride + self.bounds.left() as usize * 4;
        let width = self.bounds.width() as usize * 4;
        for (index, row) in self.pixels.data().chunks_exact(width).enumerate() {
            let start = offset + index * stride;
            image.data_mut()[start..start + width].copy_from_slice(row);
        }
        self.bounds.to_rect()
    }
}

#[derive(PartialEq)]
struct Key {
    revision: u64,
    size: (u32, u32),
    scale: f64,
}

pub(super) enum BackgroundUpdate {
    Unchanged,
    Rebuilt,
    Updated(Rect),
}

#[derive(Default)]
pub(super) struct Background {
    #[cfg(test)]
    pub(super) recovery_bytes: usize,
    #[cfg(test)]
    pub(super) recovery_allocations: usize,
    key: Option<Key>,
    // Valid only for the caption that produced self.key.
    caption: Option<CaptionRestore>,
    source: Option<Pixmap>,
    image: Option<Pixmap>,
}

impl Background {
    pub(super) fn update(
        &mut self,
        editor: &Editor,
        fonts: &mut Fonts,
        view: View,
        size: (u32, u32),
        scale: f64,
    ) -> Result<BackgroundUpdate> {
        let key = Key {
            revision: editor.committed_revision(),
            size,
            scale,
        };
        if self.key.as_ref() == Some(&key) {
            return Ok(BackgroundUpdate::Unchanged);
        }

        let caption = self.caption.take();
        if let Some(previous) = &self.key
            && previous.size == size
            && previous.scale == scale
        {
            if editor.undoes(previous.revision)
                && let (Some(saved), Some(image)) = (caption, &mut self.image)
            {
                let restored = saved.restore(image);
                self.key = Some(key);
                return Ok(BackgroundUpdate::Updated(restored));
            }
            if let Some(mark) = editor.appended_mark(previous.revision)
                && let Some(viewport) = Rect::from_xywh(0., 0., size.0 as f32, size.1 as f32)
                && let Some(bounds) = mark.rendered_bounds(view.transform(), viewport, fonts)
            {
                let base = self.source.as_ref().unwrap_or(&editor.frame.pixels);
                let image = self.image.get_or_insert_with(|| base.clone());
                if mark.is_caption()
                    && let Some(bounds) = bounds.intersect(&viewport).and_then(|r| r.round_out())
                    && let Some(pixels) = image.clone_rect(bounds)
                {
                    #[cfg(test)]
                    {
                        self.recovery_bytes += pixels.data().len();
                        self.recovery_allocations += 1;
                    }
                    self.caption = Some(CaptionRestore { bounds, pixels });
                }
                mark.draw(&mut image.as_mut(), fonts, view.transform(), (0, 0));
                self.key = Some(key);
                return Ok(BackgroundUpdate::Updated(bounds));
            }
        }

        let source = &editor.frame.pixels;
        let unscaled = size == (source.width(), source.height());
        if unscaled {
            self.source = None;
        } else {
            let scaled = prepare_pixmap(&mut self.source, size)?;
            scaled.fill(Color::from_rgba8(20, 23, 26, 255));
            scaled.draw_pixmap(
                0,
                0,
                source.as_ref(),
                &Default::default(),
                view.transform(),
                None,
            );
        }
        if editor.has_committed_marks() {
            let base = self.source.as_ref().unwrap_or(source);
            let image = prepare_pixmap(&mut self.image, size)?;
            image.data_mut().copy_from_slice(base.data());
            editor.draw_committed(image, fonts, view.transform());
        } else {
            self.image = None;
        }
        self.key = Some(key);
        Ok(BackgroundUpdate::Rebuilt)
    }

    pub(super) fn image<'a>(&'a self, editor: &'a Editor) -> &'a Pixmap {
        self.image.as_ref().unwrap_or_else(|| self.source(editor))
    }

    pub(super) fn source<'a>(&'a self, editor: &'a Editor) -> &'a Pixmap {
        self.source.as_ref().unwrap_or(&editor.frame.pixels)
    }
}

fn prepare_pixmap(slot: &mut Option<Pixmap>, size: (u32, u32)) -> Result<&mut Pixmap> {
    if slot.as_ref().map(|p| (p.width(), p.height())) != Some(size) {
        *slot = Pixmap::new(size.0, size.1);
    }
    slot.as_mut().context("Window is too large")
}
