mod annotation;
mod line_edit;
mod palette;
mod selection;
mod view;

#[cfg(test)]
mod tests;

pub(crate) use annotation::{PALETTE, Tool};
pub(crate) use line_edit::LineEdit;
pub(crate) use palette::{Palette, hue_rgb, shade_rgb};
pub(crate) use selection::{HANDLE_RADIUS, Handle};
pub(crate) use view::View;

use self::annotation::{Mark, Shape};
use self::selection::{Gesture, contains};
use crate::{
    fonts::Fonts,
    model::{Capture, Point},
};
use std::sync::atomic::{AtomicU64, Ordering};
use tiny_skia::{IntRect, Pixmap, PixmapMut, Rect, Transform};
use winit::{
    keyboard::{Key, ModifiersState},
    window::CursorIcon,
};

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
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) gif_selection: bool,
    selection_confirmed: bool,
    pub tool: Tool,
    color: [u8; 3],
    pub(crate) palette: Option<Palette>,
    pub width: f32,
    marks: Vec<Mark>,
    committed_revision: u64,
    appended_to_revision: Option<u64>,
    removed_from_revision: Option<(u64, Mark)>,
    draft: Option<Mark>,
    draft_revision: u64,
    text_edit: LineEdit,
    gesture: Option<Gesture>,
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
            #[cfg(any(windows, target_os = "macos"))]
            gif_selection: false,
            selection_confirmed: rect.is_some(),
            tool: Tool::Select,
            color: PALETTE[0],
            palette: None,
            width: 3.,
            marks: vec![],
            committed_revision: next_preview_revision(),
            appended_to_revision: None,
            removed_from_revision: None,
            draft: None,
            draft_revision: 0,
            text_edit: LineEdit::default(),
            gesture: None,
        }
    }

    pub fn apply(&mut self, action: EditAction) {
        if action != EditAction::Color {
            self.close_palette();
        }
        match action {
            EditAction::Tool(tool) => {
                self.finish();
                self.tool = if self.tool == tool {
                    Tool::Select
                } else {
                    tool
                };
            }
            EditAction::Undo => self.undo(),
            EditAction::Color => {
                self.finish();
                if !self.close_palette() {
                    self.palette = Some(Palette::new(self.color));
                }
            }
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
        self.gesture = None;

        let Some(rect) = self.rect else {
            self.gesture = Some(Gesture::Create(p));
            return;
        };
        if let Some(handle) = Handle::pick(rect, p, tolerance) {
            self.gesture = Some(Gesture::Resize {
                rect,
                start: p,
                handle,
            });
            return;
        }
        let inside = contains(rect, p);
        if self.tool == Tool::Select {
            self.gesture = Some(if inside {
                Gesture::Move { rect, start: p }
            } else {
                Gesture::Create(p)
            });
            self.motion(p);
            return;
        }
        if !inside {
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
        self.text_edit = LineEdit::default();
        self.gesture = Some(Gesture::Draw);
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }

    pub fn cursor(&self, point: Point, radius: f32) -> CursorIcon {
        match self.gesture {
            Some(Gesture::Move { .. }) => return CursorIcon::Move,
            Some(Gesture::Resize { handle, .. }) => return handle.cursor(),
            Some(_) => return CursorIcon::Crosshair,
            None => {}
        }
        if let Some(rect) = self.rect {
            if let Some(handle) = Handle::pick(rect, point, radius) {
                return handle.cursor();
            }
            if self.tool == Tool::Select && contains(rect, point) {
                return CursorIcon::Move;
            }
        }
        CursorIcon::Crosshair
    }

    pub fn motion(&mut self, p: Point) -> bool {
        let Some(gesture) = self.gesture else {
            return false;
        };
        if !matches!(gesture, Gesture::Draw) {
            let rect = gesture.selection(p, self.frame.pixels.width(), self.frame.pixels.height());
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
        if matches!(self.gesture, Some(Gesture::Create(_))) && self.rect.is_some() {
            self.selection_confirmed = true;
        }
        self.gesture = None;

        if !self.typing() {
            self.finish();
        }
    }

    pub(crate) fn cancel_gesture(&mut self) {
        match self.gesture.take() {
            Some(Gesture::Draw) => self.cancel_draft(),
            Some(Gesture::Move { rect, .. } | Gesture::Resize { rect, .. }) => {
                self.rect = Some(rect);
            }
            Some(Gesture::Create(_)) if !self.selection_confirmed => self.rect = None,
            _ => {}
        }
    }

    pub fn selection_confirmed(&self) -> bool {
        self.selection_confirmed
    }

    pub(crate) fn waiting_for_selection(&self) -> bool {
        self.rect.is_none() && self.gesture.is_none()
    }

    pub fn typing(&self) -> bool {
        matches!(self.draft.as_ref().map(|m| &m.shape), Some(Shape::Text(..)))
    }

    pub(crate) fn text_field(&self) -> Option<(Point, &str, LineEdit, f32)> {
        let draft = self.draft.as_ref()?;
        let Shape::Text(point, text) = &draft.shape else {
            return None;
        };
        Some((*point, text, self.text_edit, 16. + draft.width * 2.))
    }

    pub(crate) fn text_key(&mut self, key: &Key, modifiers: ModifiersState) -> bool {
        let Some(Mark {
            shape: Shape::Text(_, text),
            ..
        }) = &mut self.draft
        else {
            return false;
        };
        let previous = (self.text_edit, text.len());
        let handled = self.text_edit.key(text, key, modifiers);
        if previous != (self.text_edit, text.len()) {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
        handled
    }

    pub(crate) fn input_revision(&self) -> u64 {
        self.draft_revision
    }

    pub(crate) fn insert_text(&mut self, input: &str) {
        if let Some(Mark {
            shape: Shape::Text(_, text),
            ..
        }) = &mut self.draft
            && self.text_edit.insert(text, input)
        {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
    }

    pub(crate) fn place_text_caret(&mut self, index: usize) {
        if self
            .text_field()
            .is_some_and(|(_, text, ..)| text.is_char_boundary(index))
        {
            self.text_edit = LineEdit::at(index);
        }
    }

    pub fn finish(&mut self) {
        if let Some(mark) = self.draft.take()
            && !matches!(&mark.shape, Shape::Text(_,s) if s.is_empty())
        {
            self.marks.push(mark);
            self.removed_from_revision = None;
            self.appended_to_revision = Some(self.committed_revision);
            self.committed_revision = next_preview_revision();
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.draft.is_some() || !self.marks.is_empty()
    }

    pub fn undo(&mut self) {
        if self.draft.take().is_none()
            && let Some(mark) = self.marks.pop()
        {
            self.removed_from_revision =
                matches!(mark.shape, Shape::Text(..)).then_some((self.committed_revision, mark));
            self.appended_to_revision = None;
            self.committed_revision = next_preview_revision();
        }
    }

    pub fn color(&self) -> [u8; 3] {
        self.color
    }

    pub(crate) fn close_palette(&mut self) -> bool {
        self.palette.take().is_some()
    }

    pub(crate) fn choose_preset(&mut self, index: usize) {
        if let Some(palette) = &mut self.palette
            && let Some(&rgb) = PALETTE.get(index)
        {
            *palette = Palette::new(rgb);
            self.color = rgb;
        }
    }

    pub(crate) fn choose_gradient(&mut self, hue: Option<f32>, shade: Option<(f32, f32)>) {
        if let Some(palette) = &mut self.palette {
            self.color = palette.choose_gradient(hue, shade);
        }
    }

    pub(crate) fn focus_hex(&mut self, index: usize) {
        if let Some(palette) = &mut self.palette {
            palette.focus_hex(index);
        }
    }

    pub(crate) fn hex_key(
        &mut self,
        key: &Key,
        modifiers: ModifiersState,
        text: Option<&str>,
    ) -> bool {
        let Some(palette) = self
            .palette
            .as_mut()
            .filter(|palette| palette.edit.is_some())
        else {
            return false;
        };
        let (rgb, changed) = palette.key(key, modifiers, text);
        if changed {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
        if let Some(rgb) = rgb {
            self.color = rgb;
        }
        true
    }

    pub(crate) fn insert_hex(&mut self, text: &str) -> bool {
        let Some(palette) = self
            .palette
            .as_mut()
            .filter(|palette| palette.edit.is_some())
        else {
            return false;
        };
        if palette.insert(text) {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
        true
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
        let bounds = mark.rendered_bounds(transform, viewport, fonts)?;
        mark.draw(&mut canvas.as_mut(), fonts, transform, (0, 0));
        Some(bounds)
    }

    pub(crate) fn removed_mark_bounds(
        &self,
        revision: u64,
        fonts: &mut Fonts,
        transform: Transform,
        viewport: Rect,
    ) -> Option<Rect> {
        let (previous, mark) = self.removed_from_revision.as_ref()?;
        if *previous != revision || !matches!(mark.shape, Shape::Text(..)) {
            return None;
        }
        mark.rendered_bounds(transform, viewport, fonts)
    }

    pub(crate) fn draw_committed_region(
        &self,
        canvas: &mut PixmapMut<'_>,
        fonts: &mut Fonts,
        transform: Transform,
        bounds: IntRect,
    ) {
        for mark in &self.marks {
            if mark
                .rendered_bounds(transform, bounds.to_rect(), fonts)
                .is_some_and(|area| area.intersect(&bounds.to_rect()).is_some())
            {
                mark.draw(canvas, fonts, transform, (0, 0));
            }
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
