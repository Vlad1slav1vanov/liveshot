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

        for panel in self
            .toolbar
            .panels
            .into_iter()
            .chain([self.toolbar.popup])
            .flatten()
        {
            paint_panel(patch, panel, self.toolbar.scale, self.dark);
        }
        if let (Some(hint), Some(panel)) = (self.toolbar.hint, self.toolbar.panels[1])
            && let Some(bounds) = Rect::from_xywh(
                panel.left(),
                panel.top() + 3. * self.toolbar.scale,
                panel.width(),
                26. * self.toolbar.scale,
            )
        {
            buttons::center_text(
                patch,
                fonts,
                bounds,
                hint,
                13. * self.toolbar.scale,
                ink(self.dark),
            );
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
