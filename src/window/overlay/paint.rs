use super::{
    Content, Fonts, Layout, Patch,
    buttons::{self, ink, paint_toolbar_button, panel_bounds},
    layout::borders,
    paint_panel,
};
use tiny_skia::{Color, Rect};

impl Layout {
    pub(super) fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, content: &Content<'_>) {
        let Content {
            editor,
            source,
            view,
            icons,
            digits,
        } = *content;
        let draft_visible = self
            .draft
            .is_some_and(|(_, bounds)| patch.intersects(bounds));
        if draft_visible {
            editor.draw_draft(
                &mut patch.pixels,
                fonts,
                view.transform(),
                (patch.bounds.left(), patch.bounds.top()),
            );
        }
        let shades = self.shades();
        if editor.has_committed_marks() || draft_visible {
            for rect in shades.into_iter().flatten() {
                patch.restore(rect, source);
            }
        }
        for rect in shades {
            patch.shade(rect);
        }
        if let Some(selection) = self.selection {
            for (index, border) in borders(selection, self.scale).into_iter().enumerate() {
                if let Some(border) = border {
                    patch.dashes(border, index < 2, (5. * self.scale).round().max(2.) as i32);
                }
            }
        }
        for handle in self.handles.into_iter().flatten() {
            patch.fill(Some(handle), Color::from_rgba8(25, 30, 38, 255));
            patch.fill(handle.inset(1., 1.), Color::WHITE);
        }
        if let Some(size) = &self.size
            && patch.intersects(size.bounds)
        {
            size.paint(patch, digits);
        }
        if let Some(text) = &self.text
            && patch.intersects(text.bounds)
        {
            text.paint(patch, fonts);
        }

        let scale = self.toolbar.scale;
        for panel in self.toolbar.surfaces().into_iter().flatten() {
            paint_panel(patch, panel, scale, self.dark);
        }
        if let Some(hint) = self.toolbar.hint {
            if let Some(warning) = self.toolbar.warning {
                if patch.intersects(warning) {
                    paint_warning(patch, fonts, warning, hint, scale, ink(self.dark));
                }
            } else if self.selection.is_none()
                && let Some(row) = self.toolbar.panels[1]
                && let Some(r) =
                    Rect::from_xywh(row.left(), row.top() + 3. * scale, row.width(), 26. * scale)
            {
                buttons::center_text(patch, fonts, r, hint, 13. * scale, ink(self.dark));
            }
        }
        for (&button, icon) in self.toolbar.slots.iter().zip(icons.images()) {
            if let Some(button) = button
                && patch.intersects(button.target.bounds)
            {
                paint_toolbar_button(patch, fonts, button, icon, self.toolbar.scale, self.dark);
            }
        }
        if let Some(palette) = &self.palette
            && patch.intersects(panel_bounds(palette.bounds, self.scale))
        {
            palette.paint(patch, fonts, self.scale, self.dark);
        }
        if let Some(notice) = &self.notice
            && patch.intersects(panel_bounds(notice.bounds, self.scale))
        {
            notice.paint(patch, fonts, self.scale, self.dark);
        }
        if let Some(tooltip) = &self.tooltip
            && patch.intersects(tooltip.bounds)
        {
            tooltip.paint(patch, fonts, self.scale);
        }
    }
}

fn paint_warning(
    patch: &mut Patch<'_>,
    fonts: &mut Fonts,
    bounds: Rect,
    text: &str,
    scale: f32,
    ink: [u8; 3],
) {
    let size = 13. * scale;
    if fonts.width(text, size) > bounds.width() - 16. * scale
        && let Some((at, _)) = text
            .match_indices(' ')
            .min_by_key(|(i, _)| i.abs_diff(text.len() / 2))
    {
        let h = bounds.height() / 2.;
        let (first, last) = text.split_at(at);
        for (i, line) in [first, last.trim_start()].into_iter().enumerate() {
            if let Some(r) = Rect::from_xywh(
                bounds.left(),
                bounds.top() + i as f32 * h,
                bounds.width(),
                h,
            ) {
                buttons::center_text(patch, fonts, r, line, 11. * scale, ink);
            }
        }
    } else {
        buttons::center_text(patch, fonts, bounds, text, size, ink);
    }
}
