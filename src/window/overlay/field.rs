use super::Patch;
use crate::{
    editor::LineEdit,
    graphics::fonts::{Fonts, TextLayout},
    model::Point,
};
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

    fn text_origin(&self, layout: &TextLayout) -> Point {
        let padding = (self.size * 0.3).round().max(3.);
        let caret = self.edit.map_or(0, |edit| edit.caret());
        let caret_width = layout.caret_x(caret);
        let scroll = (caret_width + 1. - (self.bounds.width() - 2. * padding)).max(0.);
        Point::new(
            self.bounds.left() + padding - scroll,
            self.bounds.top() + padding,
        )
    }

    pub(super) fn index_at(&self, x: f32, fonts: &mut Fonts) -> usize {
        let layout = fonts.line_layout(&self.value, self.size);
        let at = self.text_origin(&layout);
        layout.index_at(x - at.x)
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
        let layout = fonts.line_layout(&self.value, self.size);
        let at = self.text_origin(&layout);
        let x_at = |index| at.x + layout.caret_x(index);
        if let Some(edit) = self.edit {
            let selected = edit.selected();
            let x = x_at(selected.start);
            let right = x_at(selected.end);
            let highlight = Rect::from_ltrb(x, at.y, right, at.y + self.size * 1.1)
                .and_then(|rect| rect.intersect(&inner));
            patch.fill(highlight, Color::from_rgba8(46, 89, 134, 255));
        }
        fonts.draw_layout(
            &mut patch.pixels,
            Point::new(
                at.x.round() - patch.bounds.left() as f32,
                at.y.round() - patch.bounds.top() as f32,
            ),
            &layout,
            [242, 245, 248],
            Some(clip),
        );
        if let Some(edit) = self.edit {
            let x = x_at(edit.caret());
            let caret = Rect::from_xywh(x.round(), at.y, 1., self.size * 1.1)
                .and_then(|rect| rect.intersect(&inner));
            patch.fill(caret, Color::WHITE);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scrolled_caption_uses_one_layout_to_place_the_caret() {
        let mut fonts = Fonts::default();
        for length in [20, 200, 2000] {
            let value = "Подпись".repeat(length);
            let index = value.len() - "ись".len();
            let field = Field::new(
                Rect::from_xywh(10., 20., 180., 40.).unwrap(),
                &value,
                Some(LineEdit::at(value.len())),
                27.5,
                false,
            );
            let layout = fonts.line_layout(&value, field.size);
            let x = field.text_origin(&layout).x + layout.caret_x(index);
            assert!(x > field.bounds.left() && x < field.bounds.right());
            let before = fonts.shaping_count;
            assert_eq!(field.index_at(x, &mut fonts), index);
            assert_eq!(fonts.shaping_count - before, 1);
        }
    }

    #[test]
    fn cluster_hit_testing_returns_valid_utf8_boundaries() {
        let mut fonts = Fonts::default();
        let text = "Прове\u{301}рка ffi";
        let layout = fonts.line_layout(text, 22.);
        for x in -2..220 {
            assert!(text.is_char_boundary(layout.index_at(x as f32)));
        }
    }
}
