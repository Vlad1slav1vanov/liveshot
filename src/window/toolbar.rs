use super::{
    Action,
    controls::{Group, Target, Visual},
};
use crate::editor::{EditAction, Editor, Tool};
use tiny_skia::{Pixmap, Rect};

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
    #[cfg(any(windows, target_os = "macos"))]
    Action::RecordVideo,
    Action::Close,
];
const BUTTON_COUNT: usize = TOOLS.len() + OUTPUTS.len();

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Button {
    pub target: Target,
    pub selected: bool,
    pub swatch: [u8; 3],
    pub width: f32,
    pub visual: Visual,
}

#[derive(Default, PartialEq)]
pub(super) struct Toolbar {
    pub panels: [Option<Rect>; 2],
    pub slots: [Option<Button>; BUTTON_COUNT],
    pub radius: f32,
}

#[derive(Default)]
pub(super) struct ToolbarIcons([Option<(IconKey, Pixmap)>; BUTTON_COUNT]);

#[derive(Clone, Copy, PartialEq, Eq)]
struct IconKey {
    side: u32,
    action: Action,
    enabled: bool,
}

impl ToolbarIcons {
    pub(super) fn update(&mut self, toolbar: &Toolbar, scale: f32) {
        for (slot, &button) in self.0.iter_mut().zip(&toolbar.slots) {
            let Some(button) = button else { continue };
            let key = IconKey {
                side: (20. * scale)
                    .min(button.target.bounds.width() * 0.625)
                    .round()
                    .max(1.) as u32,
                action: button.target.action,
                enabled: button.target.enabled,
            };
            if slot.as_ref().is_some_and(|(previous, _)| *previous == key) {
                continue;
            }
            *slot = icon_mask(key.action)
                .and_then(|mask| raster_icon(mask, key.side, key.enabled))
                .map(|icon| (key, icon));
        }
    }

    pub(super) fn images(&self) -> impl Iterator<Item = Option<&Pixmap>> {
        self.0
            .iter()
            .map(|slot| slot.as_ref().map(|(_, icon)| icon))
    }
}

fn icon_mask(action: Action) -> Option<&'static [u8]> {
    macro_rules! mask {
        ($name:literal) => {
            include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".mask"))
        };
    }
    Some(match action {
        Action::Edit(EditAction::Tool(Tool::Arrow)) => mask!("move-up-right"),
        Action::Edit(EditAction::Tool(Tool::Box)) => mask!("rectangle-horizontal"),
        Action::Edit(EditAction::Tool(Tool::Pen)) => mask!("pencil"),
        Action::Edit(EditAction::Tool(Tool::Text)) => mask!("type"),
        Action::Edit(EditAction::Undo) => mask!("undo-2"),
        #[cfg(windows)]
        Action::Copy => mask!("copy"),
        Action::Save => mask!("save"),
        Action::Close => mask!("x"),
        _ => return None,
    })
}

fn raster_icon(masks: &[u8], side: u32, enabled: bool) -> Option<Pixmap> {
    let mut offset = 0;
    let mut source = 40;
    for size in [20_usize, 25, 30, 40] {
        source = size;
        if size >= side as usize || size == 40 {
            break;
        }
        offset += size * size;
    }
    let mask = masks.get(offset..offset + source * source)?;
    let mut pixmap = Pixmap::new(side, side)?;
    let rgb = if enabled {
        [239, 244, 250]
    } else {
        [131, 142, 157]
    };
    for (index, pixel) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let n = side as usize;
        let sample = |x: usize, y: usize| {
            let coord = |value| {
                ((value as f32 + 0.5) * source as f32 / n as f32 - 0.5)
                    .clamp(0., source as f32 - 1.)
            };
            let (x, y) = (coord(x), coord(y));
            let (i, j) = (x as usize, y as usize);
            let lerp = |a: u8, b: u8, t: f32| f32::from(a) * (1. - t) + f32::from(b) * t;
            let right = (i + 1).min(source - 1);
            let bottom = (j + 1).min(source - 1);
            let top = lerp(mask[j * source + i], mask[j * source + right], x.fract());
            let lower = lerp(
                mask[bottom * source + i],
                mask[bottom * source + right],
                x.fract(),
            );
            (top * (1. - y.fract()) + lower * y.fract()).round() as u16
        };
        let alpha = sample(index % n, index / n);
        for (channel, value) in pixel[..3].iter_mut().zip(rgb) {
            *channel = ((value * alpha + 127) / 255) as u8;
        }
        pixel[3] = alpha as u8;
    }
    Some(pixmap)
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
        Self {
            panels: [layout.tool_panel, layout.output_panel],
            radius: (layout.side / 4.).min(8.) * scale,
            slots: std::array::from_fn(|index| {
                let (action, group, bounds) = if index < TOOLS.len() {
                    (TOOLS[index], Group::Tools, layout.tool(index)?)
                } else {
                    let output = index - TOOLS.len();
                    (OUTPUTS[output], Group::Output, layout.output(output)?)
                };
                Some(Button {
                    target: Target::button(
                        bounds,
                        action,
                        group,
                        action != Action::Edit(EditAction::Undo) || editor.can_undo(),
                    ),
                    selected: action == Action::Edit(EditAction::Tool(editor.tool)),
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
                    visual: Visual::default(),
                })
            }),
        }
    }

    pub(super) fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.slots.iter().flatten()
    }

    pub(super) fn targets(&self) -> impl Iterator<Item = Target> {
        self.panels
            .into_iter()
            .flatten()
            .map(|rect| Target::pointer(rect, Action::PanelBackground))
            .chain(self.buttons().map(|button| button.target))
    }
}

struct Panels {
    scale: f32,
    side: f32,
    padding: f32,
    tools: (f32, f32),
    outputs: (f32, f32),
    tool_panel: Option<Rect>,
    output_panel: Option<Rect>,
}

impl Panels {
    fn new(selection: Rect, w: f32, h: f32, scale: f32) -> Self {
        let (w, h) = (w / scale, h / scale);
        let side = 32_f32.min(w / 5.).min(h / 10.);
        let padding = (side / 8.).min(4.);
        let step = side + padding;
        let gap = (side / 4.).min(8.);
        let short = side + 2. * padding;
        let tool_height = TOOLS.len() as f32 * step + 3. * padding;
        let output_width = OUTPUTS.len() as f32 * step + padding;
        let left = selection.left() / scale;
        let right = selection.right() / scale;
        let top = selection.top() / scale;
        let bottom = selection.bottom() / scale;
        let place = |start: f32, end: f32, extent| {
            if end + gap + short <= extent {
                end + gap
            } else if start >= gap + short {
                start - gap - short
            } else {
                (end - gap - short).clamp(0., (extent - short).max(0.))
            }
        };
        let mut tools = (
            place(left, right, w),
            (bottom - tool_height).clamp(0., (h - tool_height).max(0.)),
        );
        let mut outputs = (
            (right - output_width).clamp(0., (w - output_width).max(0.)),
            place(top, bottom, h),
        );
        if tools.0 < outputs.0 + output_width
            && tools.0 + short > outputs.0
            && tools.1 < outputs.1 + short
            && tools.1 + tool_height > outputs.1
        {
            if outputs.1 >= tool_height + gap {
                tools.1 = outputs.1 - tool_height - gap;
            } else if outputs.1 + short + gap + tool_height <= h {
                tools.1 = outputs.1 + short + gap;
            } else if tools.0 >= output_width + gap {
                outputs.0 = tools.0 - output_width - gap;
            } else if tools.0 + short + gap + output_width <= w {
                outputs.0 = tools.0 + short + gap;
            }
        }
        Self {
            scale,
            side,
            padding,
            tools,
            outputs,
            tool_panel: physical(tools.0, tools.1, short, tool_height, scale),
            output_panel: physical(outputs.0, outputs.1, output_width, short, scale),
        }
    }

    fn tool(&self, index: usize) -> Option<Rect> {
        let gap = if index >= 4 { 2. * self.padding } else { 0. };
        physical(
            self.tools.0 + self.padding,
            self.tools.1 + self.padding + (self.side + self.padding) * index as f32 + gap,
            self.side,
            self.side,
            self.scale,
        )
    }

    fn output(&self, index: usize) -> Option<Rect> {
        physical(
            self.outputs.0 + self.padding + (self.side + self.padding) * index as f32,
            self.outputs.1 + self.padding,
            self.side,
            self.side,
            self.scale,
        )
    }
}

fn physical(x: f32, y: f32, w: f32, h: f32, scale: f32) -> Option<Rect> {
    Rect::from_ltrb(
        (x * scale).round(),
        (y * scale).round(),
        ((x + w) * scale).round(),
        ((y + h) * scale).round(),
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn recording_at_each_screen_corner_accepts_click_enter_and_space() {
        use crate::model::{Capture, Point};
        use crate::window::controls::{Interaction, Press, editor_key, target_at};
        use winit::keyboard::NamedKey;

        let editor = Editor::new(Capture {
            pixels: Pixmap::new(600, 400).unwrap(),
            display: None,
            selected: true,
        });
        for (x, y) in [(0., 0.), (1320., 0.), (0., 680.), (1320., 680.)] {
            let selection = Rect::from_xywh(x, y, 600., 400.);
            let bar = Toolbar::layout(&editor, selection, 1920., 1080., 1.5);
            let targets: Vec<_> = bar.targets().collect();
            let button = targets
                .iter()
                .find(|t| t.action == Action::RecordVideo)
                .unwrap();
            let r = button.bounds;
            assert!(r.left() >= 0. && r.top() >= 0. && r.right() <= 1920. && r.bottom() <= 1080.);
            let point = Point::new(r.x() + r.width() / 2., r.y() + r.height() / 2.);
            let mut state = Interaction::default();
            let hit = target_at(&targets, point).unwrap();
            assert!(matches!(state.press(Some(hit)), Press::Control));
            assert_eq!(state.release(Some(hit.action)), Some(Action::RecordVideo));
            state.keyboard_focus(Some(Action::Save));
            editor_key(&targets, &mut state, NamedKey::ArrowRight, false, false);
            for key in [NamedKey::Enter, NamedKey::Space] {
                assert_eq!(
                    editor_key(&targets, &mut state, key, false, false),
                    crate::window::KeyOutcome::Action(Action::RecordVideo)
                );
                assert_eq!(
                    editor_key(&targets, &mut state, key, false, true),
                    crate::window::KeyOutcome::Consumed
                );
            }
        }
    }

    #[test]
    fn embedded_masks_render_each_requested_size() {
        let masks: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/copy.mask"));
        for size in [16, 20, 25, 28, 30, 40, 50] {
            let image = raster_icon(masks, size, true).unwrap();
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() == 0));
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() > 200));
        }
    }
}
