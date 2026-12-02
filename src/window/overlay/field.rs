use super::Patch;
use crate::{editor::LineEdit, fonts::Fonts, model::Point};
use tiny_skia::{Color, IntRect, Rect};

#[derive(PartialEq)]
pub(super) struct Field {
    pub bounds: Rect,
    value: String,
    edit: Option<LineEdit>,
    size: f32,
    invalid: bool,
}

impl Field {
    pub(super) fn caption(
        window: IntRect,
        at: Point,
        value: &str,
        edit: LineEdit,
        size: f32,
    ) -> Option<Self> {
        let width = (size * (value.chars().count() as f32 + 2.))
            .max(size * 9.)
            .min(window.width() as f32);
        let height = (size * 1.65).min(window.height() as f32);
        let x = (at.x - 6.).clamp(0., window.width() as f32 - width);
        let y = (at.y - 3.).clamp(0., window.height() as f32 - height);
        let bounds = Rect::from_xywh(x.round(), y.round(), width, height)?;
        Some(Self::new(bounds, value, Some(edit), size, false))
    }

    pub(super) fn new(
        bounds: Rect,
        value: &str,
        edit: Option<LineEdit>,
        size: f32,
        invalid: bool,
    ) -> Self {
        Self {
            bounds,
            value: value.to_owned(),
            edit,
            size,
            invalid,
        }
    }

    fn text_origin(&self, fonts: &mut Fonts) -> Point {
        let padding = (self.size * 0.3).round().max(3.);
        let caret = self.edit.map_or(0, |edit| edit.caret());
        let caret_width = fonts.width(&self.value[..caret], self.size);
        let scroll = (caret_width + 1. - (self.bounds.width() - 2. * padding)).max(0.);
        Point::new(
            self.bounds.left() + padding - scroll,
            self.bounds.top() + padding,
        )
    }

    pub(super) fn index_at(&self, x: f32, fonts: &mut Fonts) -> usize {
        let at = self.text_origin(fonts);
        let mut previous = 0;
        let mut previous_width = 0.;
        for (index, ch) in self.value.char_indices() {
            let end = index + ch.len_utf8();
            let next_width = fonts.width(&self.value[..end], self.size);
            if x < at.x + (previous_width + next_width) / 2. {
                return previous;
            }
            previous = end;
            previous_width = next_width;
        }
        previous
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts) {
        let color = match (self.invalid, self.edit.is_some()) {
            (true, _) => Color::from_rgba8(238, 116, 105, 255),
            (_, true) => Color::from_rgba8(121, 183, 244, 255),
            _ => Color::from_rgba8(88, 104, 120, 255),
        };
        patch.fill(Some(self.bounds), color);
        patch.fill(
            self.bounds.inset(1., 1.),
            Color::from_rgba8(24, 31, 40, 255),
        );
        let Some(inner) = self.bounds.inset(3., 2.) else {
            return;
        };
        let Some(clip) = patch.local_bounds(Some(inner)) else {
            return;
        };
        let at = self.text_origin(fonts);
        let x_at = |fonts: &mut Fonts, index| at.x + fonts.width(&self.value[..index], self.size);
        if let Some(edit) = self.edit {
            let selected = edit.selected();
            let x = x_at(fonts, selected.start);
            let right = x_at(fonts, selected.end);
            let highlight = Rect::from_ltrb(x, at.y, right, at.y + self.size * 1.1)
                .and_then(|rect| rect.intersect(&inner));
            patch.fill(highlight, Color::from_rgba8(46, 89, 134, 255));
        }
        fonts.draw_clipped(
            &mut patch.pixels,
            Point::new(
                at.x.round() - patch.bounds.left() as f32,
                at.y.round() - patch.bounds.top() as f32,
            ),
            &self.value,
            self.size,
            [242, 245, 248],
            Some(clip),
        );
        if let Some(edit) = self.edit {
            let x = x_at(fonts, edit.caret());
            let caret = Rect::from_xywh(x.round(), at.y, 1., self.size * 1.1)
                .and_then(|rect| rect.intersect(&inner));
            patch.fill(caret, Color::WHITE);
        }
    }
}
