use super::{
    Action, CaptureMode, EditAction, Editor, Group, Item, STROKE_WIDTHS, TOOLS, Toolbar,
    commands::{Commands, commands},
    place,
};
use tiny_skia::Rect;

const ROW_WIDTH: f32 = 328.;
const ROW_HEIGHT: f32 = 52.;
const PANEL_GAP: f32 = 6.;
const VIDEO_HEIGHT: f32 = 92.;
const WARNING_HEIGHT: f32 = 28.;

fn compact_layout(window: Rect, scale: f32) -> bool {
    window.width() < 850. * scale || window.height() < 450. * scale
}

fn row_width(items: &[Item]) -> f32 {
    items.iter().map(|item| item.width).sum::<f32>() + 4. * items.len().saturating_sub(1) as f32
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
        let rows = commands(
            editor.mode,
            selection.is_some(),
            compact_layout(window, scale),
        );
        let mut toolbar = Self {
            scale,
            ..Self::default()
        };
        let Some(r) = selection else {
            toolbar.hint = Some(match editor.after_selection {
                Some(ShotAction::Copy) => "Отпустите кнопку, чтобы скопировать · Esc для отмены",
                Some(ShotAction::Save) => "Отпустите кнопку, чтобы сохранить PNG · Esc для отмены",
                _ => "Протяните рамку · Enter для всего экрана · Esc для отмены",
            });
            let actions = [rows.audio, rows.actions].concat();
            let gap = if rows.modes.is_empty() { 0. } else { 16. };
            let width = row_width(rows.modes) + gap + row_width(&actions);
            let w = (width + 16.).max(476.) * scale;
            let at = ((window.width() - w) * 0.5, 24. * scale);
            if let Some(panel) = place(window, (w, 80. * scale), &[at], obstacles, 2. * scale) {
                toolbar.panels[1] = Some(panel);
                let x = panel.left() + (panel.width() - width * scale) * 0.5;
                let y = panel.bottom() - 46. * scale;
                toolbar.add_row(editor, rows.modes, x, y, 40.);
                toolbar.add_row(
                    editor,
                    &actions,
                    x + (row_width(rows.modes) + gap) * scale,
                    y,
                    40.,
                );
            }
            return toolbar;
        };

        let row_height = (ROW_HEIGHT * scale).round();
        let column = |width: f32, height: f32| {
            super::placement::place_stack(window, r, drag_origin, (width, height), obstacles, scale)
        };
        let row = if rows.modes.is_empty() {
            let width = (row_width(rows.actions) + 16.) * scale;
            let Some((row, _)) = column(width, row_height) else {
                return toolbar;
            };
            toolbar.panels[1] = Some(row);
            toolbar.add_centered_row(editor, rows.actions, row, 6., 40.);
            row
        } else {
            // Reserve the largest menu before looking at the selected mode.
            let width = (ROW_WIDTH * scale).round();
            let h = (VIDEO_HEIGHT * scale).round();
            let gap = (PANEL_GAP * scale).round();
            // The warning can sit beside the stack if only the buttons fit below.
            let panels = column(width, row_height + gap + h)
                .and_then(|(stack, above)| {
                    let top = if above {
                        stack.bottom() - row_height
                    } else {
                        stack.top()
                    };
                    let y = if above {
                        top - h - gap
                    } else {
                        top + row_height + gap
                    };
                    Some((
                        Rect::from_xywh(stack.left(), top, width, row_height)?,
                        Rect::from_xywh(stack.left(), y, width, h)?,
                    ))
                })
                .or_else(|| {
                    super::placement::split_stack(window, r, width, row_height, obstacles, scale)
                });
            let Some((row, slot)) = panels else {
                return toolbar;
            };
            toolbar.layout_modes(editor, &rows, row, slot);
            if editor.mode != CaptureMode::Snapshot && editor.has_committed_marks() {
                toolbar.layout_warning(window, obstacles);
            }
            row
        };
        if editor.mode == CaptureMode::Snapshot {
            toolbar.layout_tools(editor, window, r, drag_origin, row, obstacles);
        }
        toolbar
    }

    fn add_row(&mut self, editor: &Editor, items: &[Item], mut x: f32, y: f32, height: f32) {
        for &item in items {
            self.add(editor, item, x, y, height);
            x += (item.width + 4.) * self.scale;
        }
    }

    fn add_centered_row(
        &mut self,
        editor: &Editor,
        items: &[Item],
        panel: Rect,
        top: f32,
        height: f32,
    ) {
        let x = panel.left() + (panel.width() - row_width(items) * self.scale) * 0.5;
        self.add_row(editor, items, x, panel.top() + top * self.scale, height);
    }

    fn layout_modes(&mut self, editor: &Editor, rows: &Commands, row: Rect, slot: Rect) {
        let scale = self.scale;
        self.panels[1] = Some(row);
        self.add_centered_row(editor, rows.modes, row, 6., 40.);
        let y = if slot.top() < row.top() {
            slot.bottom() - row.height()
        } else {
            slot.top()
        };
        let menu = match editor.mode {
            CaptureMode::Snapshot => Rect::from_xywh(row.left(), y, row.width(), row.height()),
            #[cfg(any(windows, target_os = "macos"))]
            CaptureMode::Gif => {
                let w = (100. * scale).round();
                Rect::from_xywh(
                    row.left() + ((row.width() - w) * 0.5).round(),
                    y,
                    w,
                    row.height(),
                )
            }
            #[cfg(any(windows, target_os = "macos"))]
            CaptureMode::Video => {
                let w = (304. * scale).round();
                Rect::from_xywh(row.right() - w, slot.top(), w, slot.height())
            }
        };
        let Some(menu) = menu else { return };
        self.menu = Some(menu);
        if rows.audio.is_empty() {
            self.add_centered_row(editor, rows.actions, menu, 6., 40.);
        } else {
            let height = if menu.height() < (VIDEO_HEIGHT * scale).round() {
                32.
            } else {
                40.
            };
            self.add_centered_row(editor, rows.audio, menu, 4., height);
            self.add_centered_row(editor, rows.actions, menu, height + 8., height);
        }
    }

    fn layout_warning(&mut self, window: Rect, obstacles: &[Rect]) {
        let (Some(row), Some(menu)) = (self.panels[1], self.menu) else {
            return;
        };
        let h = WARNING_HEIGHT * self.scale;
        let gap = PANEL_GAP * self.scale;
        let y = if menu.top() < row.top() {
            menu.top() - h - gap
        } else {
            menu.bottom() + gap
        };
        let mut avoid = obstacles.to_vec();
        avoid.extend([row, menu]);
        self.warning = place(
            window,
            (row.width(), h),
            &[
                (row.left(), y),
                (
                    row.left() - gap - row.width(),
                    row.top() + (row.height() - h) / 2.,
                ),
                (row.right() + gap, row.top() + (row.height() - h) / 2.),
            ],
            &avoid,
            2. * self.scale,
        );
        self.hint = Some("Запишется живой экран без разметки");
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
        reserved.extend(self.surfaces().into_iter().flatten());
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
                &reserved,
                1.,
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
