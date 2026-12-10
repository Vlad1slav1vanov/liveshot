use std::ops::Range;
use winit::keyboard::{Key, ModifiersState, NamedKey};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineEdit {
    caret: usize,
    anchor: usize,
}

impl LineEdit {
    pub(crate) fn at(index: usize) -> Self {
        Self {
            caret: index,
            anchor: index,
        }
    }

    pub(crate) fn all(len: usize) -> Self {
        Self {
            caret: len,
            anchor: 0,
        }
    }

    pub(crate) fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub(crate) fn caret(&self) -> usize {
        self.caret
    }

    pub(crate) fn insert(&mut self, text: &mut String, input: &str) -> bool {
        let input: String = input.chars().filter(|ch| !ch.is_control()).collect();
        if !input.is_empty() {
            let changed = text[self.selected()] != input
                || *self != Self::at(self.selected().start + input.len());
            self.replace(text, self.selected(), &input);
            return changed;
        }
        false
    }

    pub(crate) fn key(&mut self, text: &mut String, key: &Key, modifiers: ModifiersState) -> bool {
        let shortcut = if cfg!(target_os = "macos") {
            modifiers.super_key()
        } else {
            modifiers.control_key()
        };
        let select = modifiers.shift_key();
        let selection = self.selected();
        let before = text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index);
        let after = text[self.caret..]
            .chars()
            .next()
            .map_or(self.caret, |ch| self.caret + ch.len_utf8());
        let destination = match key {
            Key::Character(c) if shortcut && c.eq_ignore_ascii_case("a") => {
                self.anchor = 0;
                self.caret = text.len();
                return true;
            }
            Key::Named(NamedKey::ArrowLeft) if !select && !selection.is_empty() => selection.start,
            Key::Named(NamedKey::ArrowRight) if !select && !selection.is_empty() => selection.end,
            Key::Named(NamedKey::ArrowLeft) => before,
            Key::Named(NamedKey::ArrowRight) => after,
            Key::Named(NamedKey::Home) => 0,
            Key::Named(NamedKey::End) => text.len(),
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                let range = if !selection.is_empty() {
                    selection
                } else if key == &Key::Named(NamedKey::Backspace) {
                    before..self.caret
                } else {
                    self.caret..after
                };
                self.replace(text, range, "");
                return true;
            }
            _ => return false,
        };
        if !select {
            self.anchor = destination;
        }
        self.caret = destination;
        true
    }

    fn replace(&mut self, text: &mut String, range: Range<usize>, value: &str) {
        let caret = range.start + value.len();
        text.replace_range(range, value);
        *self = Self::at(caret);
    }
}
