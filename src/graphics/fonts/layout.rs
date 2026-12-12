use cosmic_text::Buffer;
pub(crate) struct TextLayout {
    pub(super) buffer: Option<Buffer>,
}

impl TextLayout {
    pub(crate) fn width(&self) -> f32 {
        self.buffer.as_ref().map_or(0., |buffer| {
            buffer
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0., f32::max)
        })
    }

    pub(crate) fn caret_x(&self, index: usize) -> f32 {
        let Some(run) = self
            .buffer
            .as_ref()
            .and_then(|buffer| buffer.layout_runs().next())
        else {
            return 0.;
        };
        for glyph in run.glyphs {
            if index >= glyph.start && index < glyph.end {
                let cluster = &run.text[glyph.start..glyph.end];
                let before = cluster
                    .char_indices()
                    .take_while(|(offset, _)| glyph.start + offset < index)
                    .count();
                let fraction = before as f32 / cluster.chars().count() as f32;
                return glyph.x
                    + glyph.w
                        * if glyph.level.is_rtl() {
                            1. - fraction
                        } else {
                            fraction
                        };
            }
        }
        run.glyphs.last().map_or(0., |glyph| {
            glyph.x + if glyph.level.is_rtl() { 0. } else { glyph.w }
        })
    }

    pub(crate) fn index_at(&self, x: f32) -> usize {
        self.buffer
            .as_ref()
            .and_then(|buffer| buffer.hit(x, 0.))
            .map_or(0, |cursor| cursor.index)
    }
}
