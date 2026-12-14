use super::{
    CaptureMode, Editor, EditorCursor, Handle, LineEdit, Mark, Tool,
    annotation::{Extents, PenStroke, Shape},
    selection::{Gesture, contains},
};
use crate::model::Point;
use tiny_skia::IntRect;
use winit::keyboard::{ModifiersState, NamedKey};

impl Editor {
    // Keyboard adjustments operate directly on source pixels, including at fractional DPI.
    pub(crate) fn selection_key(&mut self, key: NamedKey, modifiers: ModifiersState) -> bool {
        if self.gesture.is_some() || self.typing() || self.palette.is_some() || self.choosing_width
        {
            return false;
        }
        let w = self.frame.pixels.width() as i32;
        let h = self.frame.pixels.height() as i32;
        let next = if let Some(r) = self.rect {
            let (dx, dy) = match key {
                NamedKey::ArrowUp => (0, -1),
                NamedKey::ArrowDown => (0, 1),
                NamedKey::ArrowLeft => (-1, 0),
                NamedKey::ArrowRight => (1, 0),
                _ => return false,
            };
            if modifiers.alt_key() {
                IntRect::from_ltrb(
                    (r.left() + dx).clamp(0, r.right() - 1),
                    (r.top() + dy).clamp(0, r.bottom() - 1),
                    r.right(),
                    r.bottom(),
                )
            } else if modifiers.shift_key() {
                IntRect::from_ltrb(
                    r.left(),
                    r.top(),
                    (r.right() + dx).clamp(r.left() + 1, w),
                    (r.bottom() + dy).clamp(r.top() + 1, h),
                )
            } else {
                IntRect::from_xywh(
                    (r.left() + dx).clamp(0, w - r.width() as i32),
                    (r.top() + dy).clamp(0, h - r.height() as i32),
                    r.width(),
                    r.height(),
                )
            }
        } else if key == NamedKey::Enter {
            IntRect::from_ltrb(0, 0, w, h)
        } else {
            return false;
        };
        if self.rect == next {
            return false;
        }
        self.rect = next;
        self.selection_confirmed = next.is_some();
        self.after_selection = None;
        true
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
        if self.tool == Tool::Select || self.mode != CaptureMode::Snapshot {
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
            Tool::Pen => Shape::Pen(PenStroke::new(p)),
            Tool::Text => Shape::Text(p, String::new()),
        };

        self.draft = Some(Mark {
            shape,
            rgb: self.color(),
            width: self.width,
        });
        self.text_edit = LineEdit::default();
        self.gesture = Some(Gesture::Draw(Extents::new(p)));
        self.draft_revision = self.draft_revision.wrapping_add(1);
    }

    pub fn cursor(&self, point: Point, radius: f32) -> EditorCursor {
        match self.gesture {
            Some(Gesture::Move { .. }) => return EditorCursor::Move,
            Some(Gesture::Resize { handle, .. }) => return handle.cursor(),
            Some(_) => return EditorCursor::Crosshair,
            None => {}
        }
        if let Some(rect) = self.rect {
            if let Some(handle) = Handle::pick(rect, point, radius) {
                return handle.cursor();
            }
            if (self.tool == Tool::Select || self.mode != CaptureMode::Snapshot)
                && contains(rect, point)
            {
                return EditorCursor::Move;
            }
        }
        EditorCursor::Crosshair
    }

    pub fn motion(&mut self, p: Point) -> bool {
        let Some(gesture) = &mut self.gesture else {
            return false;
        };
        let Gesture::Draw(extents) = gesture else {
            let rect = gesture.selection(p, self.frame.pixels.width(), self.frame.pixels.height());
            let changed = self.rect != rect;
            self.rect = rect;
            return changed;
        };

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
            Shape::Pen(stroke) => {
                if !stroke.push(p) {
                    return false;
                }
                extents.include(p);
            }
            _ => return false,
        }
        self.draft_revision = self.draft_revision.wrapping_add(1);
        true
    }

    pub(crate) fn set_pen_straight(&mut self, straight: bool) -> bool {
        let Some(Gesture::Draw(_)) = self.gesture else {
            return false;
        };
        let Some(Mark {
            shape: Shape::Pen(stroke),
            ..
        }) = &mut self.draft
        else {
            return false;
        };
        if !stroke.set_straight(straight) {
            return false;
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
            Some(Gesture::Draw(_)) => self.cancel_draft(),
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

    pub(crate) fn selection_before_drag(&self) -> Option<IntRect> {
        match self.gesture {
            Some(Gesture::Move { rect, .. } | Gesture::Resize { rect, .. }) => Some(rect),
            _ => None,
        }
    }
}
