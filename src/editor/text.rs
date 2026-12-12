use super::{Editor, LineEdit, Mark, annotation::Shape};
use crate::model::Point;
use winit::keyboard::{Key, ModifiersState};

impl Editor {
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
}
