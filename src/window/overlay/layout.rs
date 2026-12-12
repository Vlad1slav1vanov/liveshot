use super::{
    Action, Editor, Field, Fonts, Group, Handle, Interaction, Layout, PaletteLayout, Point,
    SizeBadge, Target, Toolbar, Tooltip, View, place, target_at,
};
use std::time::Instant;
use tiny_skia::{IntRect, Rect};

impl Layout {
    pub(super) fn new(editor: &Editor, view: View, window: IntRect, scale: f32) -> Self {
        let to_screen = |rect: IntRect| {
            let start = view.screen(Point::new(rect.left() as f32, rect.top() as f32));
            let end = view.screen(Point::new(rect.right() as f32, rect.bottom() as f32));
            Rect::from_ltrb(start.x, start.y, end.x, end.y)
        };
        let selection = editor.rect.and_then(to_screen);
        let handles = Handle::ALL.map(|handle| {
            let at = view.screen(handle.center(editor.rect?));
            let radius = (4. * scale).round().max(2.);
            Rect::from_xywh(at.x - radius, at.y - radius, 2. * radius, 2. * radius)
        });
        let text = editor.text_field().and_then(|(point, value, edit, size)| {
            Field::caption(
                window,
                view.screen(point),
                value,
                edit,
                (size * view.scale).max(12. * scale),
            )
        });
        let mut occupied: Vec<_> = handles
            .into_iter()
            .flatten()
            .chain(text.as_ref().map(|field| field.bounds))
            .collect();
        let size = selection.zip(editor.rect).and_then(|(selection, source)| {
            let mut size = SizeBadge::new(source, selection, window, scale)?;
            let r = size.bounds;
            size.bounds = place(
                window.to_rect(),
                (r.width(), r.height()),
                &[
                    (r.x(), r.y()),
                    (r.x(), selection.bottom() + 8. * scale),
                    (selection.right() + 8. * scale, r.y()),
                ],
                &occupied,
                3. * scale,
            )
            .unwrap_or(r);
            Some(size)
        });
        occupied.extend(size.as_ref().map(|size| size.bounds));
        let toolbar = Toolbar::layout(
            editor,
            selection,
            editor.selection_before_drag().and_then(to_screen),
            window.to_rect(),
            scale,
            &occupied,
        );
        occupied.extend(toolbar.panels.into_iter().flatten());
        let palette = editor.palette.as_ref().and_then(|palette| {
            let color = toolbar
                .buttons()
                .find(|b| b.target.action == Action::Edit(crate::editor::EditAction::Color))?;
            PaletteLayout::new(
                palette,
                editor.color(),
                color.target.bounds,
                window,
                scale,
                &occupied,
            )
        });
        Self {
            window,
            scale,
            selection,
            handles,
            size,
            toolbar,
            dark: true,
            mode: editor.mode,
            draft: if text.is_some() {
                None
            } else {
                editor.draft_bounds(view.transform(), window.to_rect())
            },
            text,
            palette,
            notice: None,
            tooltip: None,
        }
    }

    pub(super) fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        self.text
            .iter()
            .map(|field| Target::pointer(field.bounds, Action::TextField))
            .chain(self.toolbar.targets())
            .chain(self.palette.iter().flat_map(PaletteLayout::hits))
            .chain(
                self.notice
                    .iter()
                    .map(|n| Target::pointer(n.bounds, Action::PanelBackground)),
            )
    }

    pub(super) fn occupied(&self) -> Vec<Rect> {
        self.handles
            .into_iter()
            .chain(self.toolbar.panels)
            .chain([
                self.toolbar.popup,
                self.palette.as_ref().map(|p| p.bounds),
                self.size.as_ref().map(|s| s.bounds),
                self.text.as_ref().map(|f| f.bounds),
                self.notice.as_ref().map(|n| n.bounds),
            ])
            .flatten()
            .collect()
    }

    pub(super) fn update_controls(
        &mut self,
        state: &mut Interaction,
        targets: &[Target],
        pointer: Option<Point>,
        now: Instant,
        fonts: &mut Fonts,
        stop_keys: &[Option<String>; 2],
    ) {
        state.reconcile(targets);
        state.sync_hover(pointer.and_then(|point| target_at(targets, point)), now);
        let popup = targets
            .iter()
            .filter(|target| target.group == Some(Group::Popup));
        if let Some(first) = popup.clone().next()
            && !popup
                .clone()
                .any(|target| Some(target.action) == state.focus)
        {
            state.focus = Some(first.action);
        }
        if let Some(palette) = &mut self.palette {
            palette.focus_target = state.focus;
        }
        for button in self.toolbar.slots.iter_mut().flatten() {
            button.visual = state.visual(button.target, now);
        }
        self.tooltip = state.tooltip(now).and_then(|action| {
            let target = targets
                .iter()
                .copied()
                .find(|target| target.enabled && target.action == action)?;
            Tooltip::new(
                target,
                self.window,
                self.scale,
                fonts,
                &self.occupied(),
                stop_keys,
            )
        });
    }

    pub(super) fn shades(&self) -> [Option<Rect>; 4] {
        let w = self.window.width() as f32;
        let h = self.window.height() as f32;
        let Some(selection) = self.selection else {
            return [Some(self.window.to_rect()), None, None, None];
        };
        let (left, top, right, bottom) = (
            selection.left(),
            selection.top(),
            selection.right(),
            selection.bottom(),
        );
        [
            (0., 0., w, top),
            (0., bottom, w, h),
            (0., top, left, bottom),
            (right, top, w, bottom),
        ]
        .map(|(x0, y0, x1, y1)| Rect::from_ltrb(x0, y0, x1, y1))
    }
}
pub(super) fn borders(selection: Rect, scale: f32) -> [Option<Rect>; 4] {
    let (left, top, right, bottom) = (
        selection.left(),
        selection.top(),
        selection.right(),
        selection.bottom(),
    );
    let thickness = scale.round().max(1.);
    let x = thickness.min(right - left);
    let y = thickness.min(bottom - top);
    [
        (left, top, right - left, y),
        (left, bottom - y, right - left, y),
        (left, top, x, bottom - top),
        (right - x, top, x, bottom - top),
    ]
    .map(|(x, y, w, h)| Rect::from_xywh(x, y, w, h))
}
