use super::{Editor, annotation::Shape, selection::Gesture};
use crate::graphics::fonts::Fonts;
use tiny_skia::{Pixmap, PixmapMut, Rect, Transform};

#[cfg(all(test, windows))]
thread_local! {
    static DRAFT_RASTER_TIME: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

#[cfg(all(test, windows))]
pub(crate) fn take_draft_raster_time() -> std::time::Duration {
    DRAFT_RASTER_TIME.with(std::cell::Cell::take)
}

impl Editor {
    pub fn draft_bounds(&self, transform: Transform, viewport: Rect) -> Option<(u64, Rect)> {
        let mark = self.draft.as_ref()?;
        // A dot has a short synthetic segment, and a straight stroke can shrink.
        // Only a freehand path with distinct motion can reuse its accumulated bounds.
        let bounds = match (&mark.shape, self.gesture) {
            (Shape::Pen(stroke), Some(Gesture::Draw(extents))) if stroke.uses_running_bounds() => {
                extents.screen(transform, mark.width)
            }
            _ => mark.bounds(transform, viewport),
        };
        Some((self.draft_revision, bounds?))
    }

    pub fn draw_committed(&self, canvas: &mut Pixmap, fonts: &mut Fonts, transform: Transform) {
        for mark in &self.history.marks {
            mark.draw(&mut canvas.as_mut(), fonts, transform, (0, 0));
        }
    }

    pub fn draw_draft(
        &self,
        canvas: &mut PixmapMut<'_>,
        fonts: &mut Fonts,
        transform: Transform,
        origin: (i32, i32),
    ) {
        if let Some(mark) = &self.draft {
            #[cfg(all(test, windows))]
            let start = std::time::Instant::now();
            mark.draw(canvas, fonts, transform, origin);
            #[cfg(all(test, windows))]
            DRAFT_RASTER_TIME.with(|time| time.set(time.get() + start.elapsed()));
        }
    }

    pub fn draw_marks(&self, canvas: &mut Pixmap, fonts: &mut Fonts, transform: Transform) {
        self.draw_committed(canvas, fonts, transform);
        self.draw_draft(&mut canvas.as_mut(), fonts, transform, (0, 0));
    }

    pub fn export(&self, fonts: &mut Fonts) -> Option<Pixmap> {
        let r = self.rect?;
        let mut image = self.frame.pixels.clone_rect(r)?;

        let transform = Transform::from_translate(-r.x() as f32, -r.y() as f32);
        self.draw_marks(&mut image, fonts, transform);
        Some(image)
    }
}
