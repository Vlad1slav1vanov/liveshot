use super::{
    Action, CaptureMode, EditAction, Editor, Group, Item, STROKE_WIDTHS, TOOLS, Toolbar,
    commands::commands, place,
};
use tiny_skia::Rect;

fn compact_layout(window: Rect, scale: f32) -> bool {
    window.width() < 850. * scale || window.height() < 450. * scale
}

impl Toolbar {
    pub(in crate::window) fn layout(
        editor: &Editor,
        selection: Option<Rect>,
        drag_origin: Option<Rect>,
        window: Rect,
        scale: f32,
        obstacles: &[Rect],
    ) -> Self {
        use crate::settings::ShotAction;
        if selection.is_some() && !editor.selection_confirmed() {
            return Self::default();
        }
        let scale = scale.min(window.width() / 632.).min(window.height() / 356.);
        let w = window.width();
        let h = window.height();
        let compact = compact_layout(window, scale);
        let items = commands(editor, compact);
        let hint = if selection.is_none() {
            Some(match editor.after_selection {
                Some(ShotAction::Copy) => "Отпустите кнопку, чтобы скопировать · Esc для отмены",
                Some(ShotAction::Save) => "Отпустите кнопку, чтобы сохранить PNG · Esc для отмены",
                _ => "Протяните рамку · Enter для всего экрана · Esc для отмены",
            })
        } else if editor.mode != CaptureMode::Snapshot && editor.has_committed_marks() {
            Some("Запишется живой экран без разметки")
        } else {
            None
        };
        let mut toolbar = Self {
            hint,
            scale,
            ..Self::default()
        };
        let gap = (10. * scale).ceil();
        let spacing = |i: usize| {
            if i == 0 {
                0.
            } else if items[i - 1].group != items[i].group {
                16.
            } else {
                4.
            }
        };
        let row: f32 = items
            .iter()
            .enumerate()
            .map(|(i, item)| item.width + spacing(i))
            .sum();
        let line = if hint.is_some() { 28. } else { 0. };
        let width = ((row + 16.).max(if hint.is_some() { 476. } else { 0. }) * scale).round();
        let height = ((52. + line) * scale).round();
        let candidates = if let Some(r) = selection {
            let mut x = r.right() - width;
            // Preserve a free lane for the vertical tools on short displays.
            if compact && editor.mode == CaptureMode::Snapshot && w - width < 108. * scale {
                x = if r.right() > w / 2. {
                    x.max(52. * scale)
                } else {
                    0.
                };
            }
            let above = r.top() - height - gap;
            let below = r.bottom() + gap;
            let keep_above = drag_origin.is_some_and(|start| {
                start.bottom() + gap + height > h && start.top() >= gap + height && above >= 0.
            });
            let outside = if below + height <= h && !keep_above {
                below
            } else {
                above
            };
            let inside = r.bottom() - height - gap;
            let fallback = (x, inside);
            let side = match editor.mode {
                #[cfg(any(windows, target_os = "macos"))]
                CaptureMode::Gif if r.right() + gap + width <= w => {
                    (r.right() + gap, r.bottom() - height)
                }
                #[cfg(any(windows, target_os = "macos"))]
                CaptureMode::Gif if r.left() >= width + gap => {
                    (r.left() - width - gap, r.bottom() - height)
                }
                _ => fallback,
            };
            // The dimension badge may be the only obstacle just above a narrow crop.
            let over_badge = if above >= 0. {
                (x, (above - 36. * scale).max(0.))
            } else {
                side
            };
            let preferred = if outside >= 0. { (x, outside) } else { side };
            [preferred, over_badge, side, fallback, (x, r.top() + gap)]
        } else {
            [((w - width) * 0.5, 24. * scale); 5]
        };
        let output = place(window, (width, height), &candidates, obstacles, 2. * scale)
            .or_else(|| place(window, (width, height), &candidates, &[], 0.));
        let Some(output) = output else { return toolbar };
        toolbar.panels[1] = Some(output);
        let mut left = output.left() + (width - row * scale) * 0.5;
        let top = output.bottom() - 46. * scale;
        for (i, item) in items.iter().enumerate() {
            left += spacing(i) * scale;
            toolbar.add(editor, *item, left, top, 40.);
            left += item.width * scale;
        }

        if let Some(r) = selection.filter(|_| editor.mode == CaptureMode::Snapshot) {
            toolbar.layout_tools(editor, window, r, drag_origin, output, obstacles);
        }
        toolbar
    }

    fn layout_tools(
        &mut self,
        editor: &Editor,
        window: Rect,
        r: Rect,
        drag_origin: Option<Rect>,
        output: Rect,
        obstacles: &[Rect],
    ) {
        let w = window.width();
        let scale = self.scale;
        let compact = compact_layout(window, scale);
        let gap = (10. * scale).ceil();
        let mut reserved = obstacles.to_vec();
        reserved.push(output);
        let side = if compact { 32. } else { 36. };
        let step = side + if compact { 2. } else { 4. };
        let tool_width = (side + 12.) * scale;
        let tool_height = (step * 7. + side + 20.) * scale;
        let keep_left = drag_origin.is_some_and(|start| {
            start.right() + gap + tool_width > w
                && start.left() >= gap + tool_width
                && r.left() >= gap + tool_width
        });
        let x = if r.right() + gap + tool_width <= w && !keep_left {
            r.right() + gap
        } else if r.left() >= tool_width + gap {
            r.left() - tool_width - gap
        } else {
            r.right() - tool_width - gap
        };
        let y = r.bottom() - tool_height;
        let candidates = [
            (x, y),
            (x, output.top() - gap - tool_height),
            (x, output.bottom() + gap),
            (w - tool_width - gap, y),
            (gap, y),
        ];
        let tools = place(
            window,
            (tool_width, tool_height),
            &candidates,
            &reserved,
            2. * scale,
        )
        .or_else(|| {
            place(
                window,
                (tool_width, tool_height),
                &candidates,
                &[output],
                0.,
            )
        });
        let Some(tools) = tools else { return };
        self.panels[0] = Some(tools);
        for (i, action) in TOOLS.into_iter().enumerate() {
            let y = 6. + step * i as f32 + if i >= 5 { 8. } else { 0. };
            self.add(
                editor,
                Item {
                    action,
                    label: "",
                    width: side,
                    group: Group::Tools,
                },
                tools.left() + 6. * scale,
                tools.top() + y * scale,
                side,
            );
        }

        if editor.choosing_width {
            reserved.push(tools);
            self.layout_width(editor, window, tools, &reserved);
        }
    }

    fn layout_width(&mut self, editor: &Editor, window: Rect, tools: Rect, reserved: &[Rect]) {
        let scale = self.scale;
        let gap = (10. * scale).ceil();
        let (ww, hh) = (224. * scale, 68. * scale);
        let at = [
            (tools.right() + gap, tools.bottom() - hh),
            (tools.left() - gap - ww, tools.bottom() - hh),
        ];
        if let Some(popup) = place(window, (ww, hh), &at, reserved, 3. * scale) {
            self.popup = Some(popup);
            for (i, (width, label)) in STROKE_WIDTHS
                .into_iter()
                .zip(["2", "3", "5", "8"])
                .enumerate()
            {
                let item = Item {
                    action: Action::Edit(EditAction::SetWidth(width)),
                    label,
                    group: Group::Popup,
                    width: 50.,
                };
                self.add(
                    editor,
                    item,
                    popup.left() + (6. + 54. * i as f32) * scale,
                    popup.top() + 6. * scale,
                    56.,
                );
            }
        }
    }
}
