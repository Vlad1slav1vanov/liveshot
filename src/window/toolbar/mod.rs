mod commands;
mod icons;
mod layout;
mod placement;
#[cfg(test)]
mod tests;

use super::{
    Action,
    controls::{Group, Target, Visual},
};
use crate::editor::{CaptureMode, EditAction, Editor, STROKE_WIDTHS, Tool};
#[cfg(any(windows, target_os = "macos"))]
use crate::{model::AudioInput, model::Command};
use commands::Item;
pub(super) use icons::ToolbarIcons;
pub(super) use placement::place;
#[cfg(test)]
use tiny_skia::Pixmap;
use tiny_skia::Rect;

const TOOLS: [Action; 8] = [
    Action::Edit(EditAction::Tool(Tool::Select)),
    Action::Edit(EditAction::Tool(Tool::Arrow)),
    Action::Edit(EditAction::Tool(Tool::Box)),
    Action::Edit(EditAction::Tool(Tool::Pen)),
    Action::Edit(EditAction::Tool(Tool::Text)),
    Action::Edit(EditAction::Color),
    Action::Edit(EditAction::Width),
    Action::Edit(EditAction::Undo),
];

const BUTTON_COUNT: usize = TOOLS.len() + 3 + 4 + STROKE_WIDTHS.len();

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Button {
    pub target: Target,
    pub selected: bool,
    pub swatch: [u8; 3],
    pub width: f32,
    pub label: &'static str,
    pub caption: Option<&'static str>,
    pub visual: Visual,
}

impl Button {
    pub fn primary(self) -> bool {
        match self.target.action {
            #[cfg(any(windows, target_os = "macos"))]
            Action::Copy | Action::RecordVideo => true,
            #[cfg(target_os = "linux")]
            Action::Save => true,
            _ => false,
        }
    }
}

#[derive(Default, PartialEq)]
pub(super) struct Toolbar {
    // Drawing tools and the main row (mode selector or standalone actions).
    pub panels: [Option<Rect>; 2],
    pub menu: Option<Rect>,
    pub slots: [Option<Button>; BUTTON_COUNT],
    pub popup: Option<Rect>,
    pub hint: Option<&'static str>,
    pub scale: f32,
}

impl Toolbar {
    fn add(&mut self, editor: &Editor, item: Item, x: f32, y: f32, height: f32) {
        let Item {
            action,
            label,
            width,
            group,
        } = item;
        let Some(bounds) = Rect::from_ltrb(
            x.round(),
            y.round(),
            (x + width * self.scale).round(),
            (y + height * self.scale).round(),
        ) else {
            return;
        };
        let enabled = match action {
            Action::Edit(EditAction::Undo) => editor.can_undo(),
            Action::Save => editor.can_export(),
            #[cfg(any(windows, target_os = "macos"))]
            Action::Copy => editor.can_export(),
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording | Action::RecordVideo => editor.can_start(editor.mode),
            _ => true,
        };
        let selected = match action {
            Action::Edit(EditAction::Tool(tool)) => tool == editor.tool,
            Action::Edit(EditAction::Color) => editor.palette.is_some(),
            Action::Edit(EditAction::Width) => editor.choosing_width,
            Action::Edit(EditAction::SetWidth(w)) => f32::from(w) == editor.width,
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(EditAction::Mode(mode)) => mode == editor.mode,
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(Command::ToggleAudio(input)) => editor.audio.enabled(input),
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(Command::ToggleHighlight) => editor.highlight_cursor,
            _ => false,
        };
        let caption = match action {
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(Command::ToggleHighlight) if !editor.show_cursor => {
                Some("Подсветка приостановлена")
            }
            _ => None,
        };
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(Button {
                target: Target::button(bounds, action, group, enabled),
                selected,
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
                label,
                caption,
                visual: Visual::default(),
            });
        }
    }

    pub(super) fn surfaces(&self) -> [Option<Rect>; 4] {
        let [tools, row] = self.panels;
        [tools, row, self.menu, self.popup]
    }

    pub(super) fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.slots.iter().flatten()
    }

    pub(super) fn targets(&self) -> impl Iterator<Item = Target> {
        self.surfaces()
            .into_iter()
            .flatten()
            .map(|rect| Target::pointer(rect, Action::PanelBackground))
            .chain(self.buttons().map(|button| button.target))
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
    let editor = Editor::new(crate::capture::Capture {
        pixels: Pixmap::new(1, 1)?,
        display: None,
        selected: true,
    });
    let bar = Toolbar::layout(
        &editor,
        Some(selection),
        None,
        Rect::from_xywh(0., 0., w as f32, h as f32)?,
        scale,
        &[],
    );
    let rect = bar
        .buttons()
        .find(|button| button.target.action == Action::Edit(EditAction::Tool(tool)))?
        .target
        .bounds;
    Some((
        (rect.left() + rect.width() / 2.) as i32,
        (rect.top() + rect.height() / 2.) as i32,
    ))
}
