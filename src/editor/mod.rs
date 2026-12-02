mod annotation;
mod view;

#[cfg(test)]
mod tests;

pub(crate) use annotation::Tool;
pub(crate) use view::View;

use self::annotation::{Mark, PALETTE, Shape};
use crate::{
    fonts::Fonts,
    model::{Capture, Point, selection},
};
use std::sync::atomic::{AtomicU64, Ordering};
use tiny_skia::{IntRect, Pixmap, PixmapMut, Rect, Transform};

fn next_preview_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(all(test, windows))]
thread_local! {
    static DRAFT_RASTER_TIME: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

#[cfg(all(test, windows))]
pub(crate) fn take_draft_raster_time() -> std::time::Duration {
    DRAFT_RASTER_TIME.with(std::cell::Cell::take)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditAction {
    Tool(Tool),
    Undo,
    Color,
    Width,
}

pub struct Editor {
    pub frame: Capture,
    pub rect: Option<IntRect>,
    pub tool: Tool,
    color: usize,
    pub width: f32,
    marks: Vec<Mark>,
    committed_revision: u64,
    appended_to_revision: Option<u64>,
    draft: Option<Mark>,
    draft_revision: u64,
    anchor: Option<Point>,
}

impl Editor {
    pub fn new(frame: Capture) -> Self {
        let rect = if frame.selected {
            IntRect::from_xywh(0, 0, frame.pixels.width(), frame.pixels.height())
        } else {
            None
        };

        Self {
            frame,
            rect,
            tool: if rect.is_some() {
                Tool::Arrow
            } else {
                Tool::Select
            },
            color: 0,
            width: 3.,
            marks: vec![],
            committed_revision: next_preview_revision(),
            appended_to_revision: None,
            draft: None,
            draft_revision: 0,
            anchor: None,
        }
    }

    pub fn apply(&mut self, action: EditAction) {
        match action {
            EditAction::Tool(tool) => {
                self.finish();
                self.tool = tool;
            }
            EditAction::Undo => self.undo(),
            EditAction::Color => self.color = (self.color + 1) % PALETTE.len(),
            EditAction::Width => {
                self.width = match self.width as u32 {
                    2 => 3.,
                    3 => 5.,
                    5 => 8.,
                    _ => 2.,
                };
            }
        }
    }

    pub fn press(&mut self, p: Point, tolerance: f32) {
        self.finish();

        // Border dragging resizes the crop while preserving its opposite edge.
        if self.tool == Tool::Select || self.rect.is_none() {
            let mut anchor = p;
            if let Some(rect) = self.rect {
                let (l, r, t, b) = (
                    rect.left() as f32,
                    rect.right() as f32,
                    rect.top() as f32,
                    rect.bottom() as f32,
                );
                for (corner, opposite) in [
                    (Point::new(l, t), Point::new(r, b)),
                    (Point::new(l, b), Point::new(r, t)),
                    (Point::new(r, t), Point::new(l, b)),
                    (Point::new(r, b), Point::new(l, t)),
                ] {
                    if (p.x - corner.x).abs() <= tolerance && (p.y - corner.y).abs() <= tolerance {
                        anchor = opposite;
                        break;
                    }
                }
            }
            self.anchor = Some(anchor);
            self.motion(p);
            return;
        }

        let Some(r) = self.rect else { return };
        if p.x < r.left() as f32
            || p.x >= r.right() as f32
            || p.y < r.top() as f32
            || p.y >= r.bottom() as f32
        {
            return;
        }

        let shape = match self.tool {
            Tool::Select => return,
            Tool::Arrow => Shape::Arrow(p, p),
            Tool::Box => Shape::Box(p, p),
            Tool::Pen => Shape::Pen(vec![p]),
            Tool::Text => Shape::Text(p, String::new()),
        };

        self.draft = Some(Mark {
            shape,
            rgb: self.color(),
            width: self.width,
        });
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }

    pub fn motion(&mut self, p: Point) -> bool {
        if let Some(a) = self.anchor {
            let rect = selection(a, p, self.frame.pixels.width(), self.frame.pixels.height());
            let changed = self.rect != rect;
            self.rect = rect;
            return changed;
        }

        let Some(draft) = &mut self.draft else {
            return false;
        };

        let Some(r) = self.rect else {
            return false;
        };

        let p = Point::new(
            p.x.clamp(r.left() as f32, r.right() as f32),
            p.y.clamp(r.top() as f32, r.bottom() as f32),
        );

        match &mut draft.shape {
            Shape::Arrow(_, b) | Shape::Box(_, b) if *b != p => *b = p,
            Shape::Pen(points) if points.last() != Some(&p) => points.push(p),
            _ => return false,
        }
        self.draft_revision = self.draft_revision.wrapping_add(1);
        true
    }

    pub fn release(&mut self, p: Point) {
        self.motion(p);
        if self.anchor.take().is_some() && self.rect.is_some() {
            self.tool = Tool::Arrow;
        }

        if !self.typing() {
            self.finish();
        }
    }

    pub fn typing(&self) -> bool {
        matches!(self.draft.as_ref().map(|m| &m.shape), Some(Shape::Text(..)))
    }

    pub fn text(&mut self) -> Option<&mut String> {
        match &mut self.draft.as_mut()?.shape {
            Shape::Text(_, s) => {
                self.draft_revision = self.draft_revision.wrapping_add(1);
                Some(s)
            }
            _ => None,
        }
    }

    pub fn finish(&mut self) {
        if let Some(mark) = self.draft.take()
            && !matches!(&mark.shape, Shape::Text(_,s) if s.is_empty())
        {
            self.marks.push(mark);
            self.appended_to_revision = Some(self.committed_revision);
            self.committed_revision = next_preview_revision();
        }
    }

    pub fn undo(&mut self) {
        if self.draft.take().is_none() && self.marks.pop().is_some() {
            self.appended_to_revision = None;
            self.committed_revision = next_preview_revision();
        }
    }

    pub fn color(&self) -> [u8; 3] {
        PALETTE[self.color]
    }

    pub fn cancel_draft(&mut self) {
        self.draft = None;
    }

    pub fn draft_bounds(&self, transform: Transform, viewport: Rect) -> Option<(u64, Rect)> {
        Some((
            self.draft_revision,
            self.draft.as_ref()?.bounds(transform, viewport)?,
        ))
    }

    pub fn has_committed_marks(&self) -> bool {
        !self.marks.is_empty()
    }

    pub fn committed_revision(&self) -> u64 {
        self.committed_revision
    }

    pub fn draw_committed(&self, canvas: &mut Pixmap, fonts: &mut Fonts, transform: Transform) {
        for mark in &self.marks {
            mark.draw(&mut canvas.as_mut(), fonts, transform, (0, 0));
        }
    }

    pub(crate) fn draw_appended_mark(
        &self,
        revision: u64,
        canvas: &mut Pixmap,
        fonts: &mut Fonts,
        transform: Transform,
        viewport: Rect,
    ) -> Option<Rect> {
        if self.appended_to_revision != Some(revision) {
            return None;
        }
        let mark = self.marks.last()?;
        let bounds = mark.bounds(transform, viewport)?;
        mark.draw(&mut canvas.as_mut(), fonts, transform, (0, 0));
        Some(bounds)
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

    pub fn export(&mut self, fonts: &mut Fonts) -> Option<Pixmap> {
        self.finish();

        let r = self.rect?;
        let mut image = self.frame.pixels.clone_rect(r)?;

        let transform = Transform::from_translate(-r.x() as f32, -r.y() as f32);
        self.draw_marks(&mut image, fonts, transform);
        Some(image)
    }
}
