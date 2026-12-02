use super::{
    Action,
    widgets::{ACCENT, INK, LIGHT},
};
use crate::editor::{EditAction, Editor, Tool};
use tiny_skia::{Color, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

const TOOLS: [Action; 7] = [
    Action::Edit(EditAction::Tool(Tool::Arrow)),
    Action::Edit(EditAction::Tool(Tool::Box)),
    Action::Edit(EditAction::Tool(Tool::Pen)),
    Action::Edit(EditAction::Tool(Tool::Text)),
    Action::Edit(EditAction::Color),
    Action::Edit(EditAction::Width),
    Action::Edit(EditAction::Undo),
];
const OUTPUTS: &[Action] = &[
    #[cfg(windows)]
    Action::Copy,
    Action::Save,
    Action::Close,
];

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Button {
    pub bounds: Rect,
    pub action: Action,
    color: [u8; 3],
    swatch: [u8; 3],
    width: f32,
}

impl Button {
    fn icon(&self, side: u32) -> Option<Pixmap> {
        let mut pixels = Pixmap::new(side, side)?;
        pixels.fill(Color::from_rgba8(
            self.color[0],
            self.color[1],
            self.color[2],
            255,
        ));
        let mut path = PathBuilder::new();
        match self.action {
            #[cfg(windows)]
            Action::Copy => {
                line(
                    &mut path,
                    &[(5., 6.), (14., 6.), (14., 15.), (5., 15.), (5., 6.)],
                );
                line(&mut path, &[(10., 4.), (16., 4.), (16., 11.)]);
            }
            Action::Save => {
                line(
                    &mut path,
                    &[
                        (4., 4.),
                        (14., 4.),
                        (16., 6.),
                        (16., 16.),
                        (4., 16.),
                        (4., 4.),
                    ],
                );
                line(&mut path, &[(7., 4.), (7., 8.), (13., 8.), (13., 4.)]);
                line(&mut path, &[(7., 16.), (7., 11.), (13., 11.), (13., 16.)]);
            }
            Action::Close => {
                line(&mut path, &[(5., 5.), (15., 15.)]);
                line(&mut path, &[(15., 5.), (5., 15.)]);
            }
            Action::Edit(EditAction::Tool(Tool::Arrow)) => {
                line(&mut path, &[(4., 15.), (15., 5.), (9., 5.)]);
                line(&mut path, &[(15., 5.), (15., 11.)]);
            }
            Action::Edit(EditAction::Tool(Tool::Box)) => {
                line(
                    &mut path,
                    &[(4., 5.), (16., 5.), (16., 15.), (4., 15.), (4., 5.)],
                );
            }
            Action::Edit(EditAction::Tool(Tool::Pen)) => {
                line(
                    &mut path,
                    &[
                        (4., 16.),
                        (6., 11.),
                        (13., 4.),
                        (16., 7.),
                        (9., 14.),
                        (4., 16.),
                    ],
                );
                line(&mut path, &[(11., 6.), (14., 9.)]);
            }
            Action::Edit(EditAction::Tool(Tool::Text)) => {
                line(&mut path, &[(5., 5.), (15., 5.)]);
                line(&mut path, &[(10., 5.), (10., 15.)]);
                line(&mut path, &[(7., 15.), (13., 15.)]);
            }
            Action::Edit(EditAction::Undo) => {
                line(&mut path, &[(8., 4.), (4., 8.), (8., 12.)]);
                path.move_to(4., 8.);
                path.line_to(12., 8.);
                path.cubic_to(19., 8., 18., 16., 11., 16.);
            }
            Action::Edit(EditAction::Color) => path.push_circle(10., 10., 5.5),
            Action::Edit(EditAction::Width) => line(&mut path, &[(5., 10.), (15., 10.)]),
            _ => return Some(pixels),
        }
        let path = path.finish()?;
        let scale = side as f32 / 20.;
        let transform = Transform::from_scale(scale, scale);
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        if self.action == Action::Edit(EditAction::Color) {
            paint.set_color_rgba8(self.swatch[0], self.swatch[1], self.swatch[2], 255);
            pixels.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, None);
        }
        paint.set_color_rgba8(LIGHT[0], LIGHT[1], LIGHT[2], 255);
        let width = if self.action == Action::Edit(EditAction::Width) {
            self.width / 2. + 0.6
        } else {
            1.35
        };
        pixels.stroke_path(
            &path,
            &paint,
            &Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            },
            transform,
            None,
        );
        Some(pixels)
    }
}

fn line(path: &mut PathBuilder, points: &[(f32, f32)]) {
    let Some((&(x, y), tail)) = points.split_first() else {
        return;
    };
    path.move_to(x, y);
    for &(x, y) in tail {
        path.line_to(x, y);
    }
}

#[derive(Default, PartialEq)]
pub(super) struct Toolbar([Option<Button>; TOOLS.len() + OUTPUTS.len()]);

#[derive(Default)]
pub(super) struct ToolbarIcons([Option<(Button, Pixmap)>; TOOLS.len() + OUTPUTS.len()]);

impl ToolbarIcons {
    pub(super) fn update(&mut self, toolbar: &Toolbar) {
        for (slot, &button) in self.0.iter_mut().zip(toolbar.buttons()) {
            let side = button.bounds.width().round().max(1.) as u32;
            if slot.as_ref().is_some_and(|(previous, icon)| {
                icon.width() == side
                    && previous.action == button.action
                    && previous.color == button.color
                    && previous.swatch == button.swatch
                    && previous.width == button.width
            }) {
                continue;
            }
            *slot = button.icon(side).map(|icon| (button, icon));
        }
    }

    pub(super) fn images(&self) -> impl Iterator<Item = Option<&Pixmap>> {
        self.0
            .iter()
            .map(|slot| slot.as_ref().map(|(_, icon)| icon))
    }
}

impl Toolbar {
    pub(super) fn layout(
        editor: &Editor,
        selection: Option<Rect>,
        w: f32,
        h: f32,
        scale: f32,
    ) -> Self {
        let Some(selection) = selection.filter(|_| editor.selection_confirmed()) else {
            return Self::default();
        };
        let layout = Panels::new(selection, w, h, scale);
        Self(std::array::from_fn(|index| {
            let (action, bounds) = if index < TOOLS.len() {
                (TOOLS[index], layout.tool(index)?)
            } else {
                let index = index - TOOLS.len();
                (OUTPUTS[index], layout.output(index)?)
            };
            let color = match action {
                Action::Edit(EditAction::Tool(tool)) if tool == editor.tool => ACCENT,
                #[cfg(windows)]
                Action::Copy => [30, 70, 105],
                _ => INK,
            };
            Some(Button {
                action,
                bounds,
                color,
                swatch: if action == Action::Edit(EditAction::Color) {
                    editor.color()
                } else {
                    [0; 3]
                },
                width: if action == Action::Edit(EditAction::Width) {
                    editor.width
                } else {
                    0.
                },
            })
        }))
    }

    pub(super) fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.0.iter().flatten()
    }
}

struct Panels {
    side: f32,
    step: f32,
    tools: (f32, f32),
    outputs: (f32, f32),
}

impl Panels {
    fn new(selection: Rect, w: f32, h: f32, scale: f32) -> Self {
        let side = (30. * scale).round().min(w / 4.).min(h / 10.).max(1.);
        let step = side + (3. * scale).round().min(side * 0.1);
        let gap = (9. * scale).round().min(side / 3.);
        let tool_height = side + step * (TOOLS.len() - 1) as f32;
        let output_width = side + step * (OUTPUTS.len() - 1) as f32;
        let place = |start: f32, end: f32, extent| {
            if end + gap + side <= extent {
                end + gap
            } else if start >= gap + side {
                start - gap - side
            } else {
                (end - gap - side).clamp(0., (extent - side).max(0.))
            }
        };
        let mut tools = (
            place(selection.left(), selection.right(), w),
            (selection.bottom() - tool_height).clamp(0., (h - tool_height).max(0.)),
        );
        let mut outputs = (
            (selection.right() - output_width).clamp(0., (w - output_width).max(0.)),
            place(selection.top(), selection.bottom(), h),
        );
        if tools.0 < outputs.0 + output_width
            && tools.0 + side > outputs.0
            && tools.1 < outputs.1 + side
            && tools.1 + tool_height > outputs.1
        {
            if outputs.1 >= tool_height + gap {
                tools.1 = outputs.1 - tool_height - gap;
            } else if outputs.1 + side + gap + tool_height <= h {
                tools.1 = outputs.1 + side + gap;
            } else if tools.0 >= output_width + gap {
                outputs.0 = tools.0 - output_width - gap;
            } else if tools.0 + side + gap + output_width <= w {
                outputs.0 = tools.0 + side + gap;
            }
        }
        Self {
            side,
            step,
            tools,
            outputs,
        }
    }

    fn tool(&self, index: usize) -> Option<Rect> {
        Rect::from_xywh(
            self.tools.0.round(),
            (self.tools.1 + self.step * index as f32).round(),
            self.side,
            self.side,
        )
    }

    fn output(&self, index: usize) -> Option<Rect> {
        Rect::from_xywh(
            (self.outputs.0 + self.step * index as f32).round(),
            self.outputs.1.round(),
            self.side,
            self.side,
        )
    }
}

#[cfg(all(test, windows))]
pub(crate) fn tool_center(
    selection: Rect,
    w: i32,
    h: i32,
    scale: f32,
    tool: Tool,
) -> Option<(i32, i32)> {
    let index = TOOLS
        .iter()
        .position(|&action| action == Action::Edit(EditAction::Tool(tool)))?;
    let bounds = Panels::new(selection, w as f32, h as f32, scale).tool(index)?;
    Some((
        (bounds.left() + bounds.width() / 2.) as i32,
        (bounds.top() + bounds.height() / 2.) as i32,
    ))
}
