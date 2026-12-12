use crate::graphics::fonts::{Fonts, TextLayout};
use std::cell::OnceCell;

/// A label belongs to exactly one measured row. Its font size, weight and
/// available width are fixed until the layout is discarded. Off-screen rows
/// need no glyphs until the user actually scrolls to them.
pub(in crate::window::settings) struct Label {
    text: String,
    normal: OnceCell<Box<TextLayout>>,
    heading: OnceCell<Option<Box<TextLayout>>>,
}

impl Label {
    pub(super) fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            normal: OnceCell::new(),
            heading: OnceCell::new(),
        }
    }

    #[cfg(test)]
    pub(in crate::window::settings) fn as_str(&self) -> &str {
        &self.text
    }

    pub(in crate::window::settings) fn normal(&self, fonts: &mut Fonts, size: f32) -> &TextLayout {
        self.normal
            .get_or_init(|| Box::new(fonts.line_layout(&self.text, size)))
    }

    // Reserve both weights so selecting a different tab never moves its neighbours.
    pub(super) fn measure_tab(&mut self, fonts: &mut Fonts, size: f32) -> f32 {
        let heading = fonts.heading_layout(&self.text, size);
        let width = self.normal(fonts, size).width().max(heading.width());
        self.heading = OnceCell::from(Some(Box::new(heading)));
        width
    }

    pub(in crate::window::settings) fn heading(
        &self,
        fonts: &mut Fonts,
        size: f32,
        width: f32,
    ) -> Option<&TextLayout> {
        self.heading
            .get_or_init(|| {
                (fonts.width(&self.text, size + 1.) <= width)
                    .then(|| Box::new(fonts.heading_layout(&self.text, size)))
            })
            .as_deref()
    }
}
