mod annotation;
mod gesture;
mod history;
mod line_edit;
mod palette;
mod render;
mod selection;
mod text;
mod view;

#[cfg(test)]
mod tests;

pub(crate) use annotation::{PALETTE, Tool};
pub(crate) use line_edit::LineEdit;
pub(crate) use palette::{Palette, hue_rgb, shade_rgb};
pub(crate) use selection::{EditorCursor, HANDLE_RADIUS, Handle};
pub(crate) use view::View;

#[cfg(all(test, windows))]
pub(crate) use render::take_draft_raster_time;

use crate::capture::Capture;
use annotation::Mark;
use history::History;
use selection::Gesture;
use tiny_skia::IntRect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    Snapshot,
    #[cfg(any(windows, target_os = "macos"))]
    Gif,
    #[cfg(any(windows, target_os = "macos"))]
    Video,
}

pub const STROKE_WIDTHS: [u8; 4] = [2, 3, 5, 8];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditAction {
    #[cfg(any(windows, target_os = "macos"))]
    Mode(CaptureMode),
    Tool(Tool),
    Undo,
    Color,
    Width,
    SetWidth(u8),
}

pub struct Editor {
    pub frame: Capture,
    pub rect: Option<IntRect>,
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) audio: crate::settings::AudioSources,
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) highlight_cursor: bool,
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) show_cursor: bool,
    pub mode: CaptureMode,
    pub after_selection: Option<crate::settings::ShotAction>,
    selection_confirmed: bool,
    pub tool: Tool,
    color: [u8; 3],
    pub(crate) palette: Option<Palette>,
    pub(crate) choosing_width: bool,
    pub width: f32,
    history: History,
    draft: Option<Mark>,
    draft_revision: u64,
    text_edit: LineEdit,
    gesture: Option<Gesture>,
}

impl Editor {
    pub fn new(frame: Capture) -> Self {
        let rect = if frame.selected {
            IntRect::from_xywh(0, 0, frame.pixels.width(), frame.pixels.height())
        } else {
            None
        };

        Self {
            frame,
            rect,
            #[cfg(any(windows, target_os = "macos"))]
            audio: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            highlight_cursor: false,
            #[cfg(any(windows, target_os = "macos"))]
            show_cursor: true,
            mode: CaptureMode::Snapshot,
            after_selection: None,
            selection_confirmed: rect.is_some(),
            tool: Tool::Select,
            color: PALETTE[0],
            palette: None,
            choosing_width: false,
            width: 3.,
            history: History::new(),
            draft: None,
            draft_revision: 0,
            text_edit: LineEdit::default(),
            gesture: None,
        }
    }

    pub fn apply(&mut self, action: EditAction) {
        #[cfg(any(windows, target_os = "macos"))]
        if self.mode != CaptureMode::Snapshot && !matches!(action, EditAction::Mode(_)) {
            return;
        }
        if action != EditAction::Width {
            self.choosing_width = false;
        }
        if action != EditAction::Color {
            self.palette = None;
        }
        match action {
            #[cfg(any(windows, target_os = "macos"))]
            EditAction::Mode(mode) => self.set_mode(mode),
            EditAction::Tool(tool) => {
                self.finish();
                self.tool = if self.tool == tool {
                    Tool::Select
                } else {
                    tool
                };
            }
            EditAction::Undo => self.undo(),
            EditAction::Color => {
                self.finish();
                if !self.close_palette() {
                    self.palette = Some(Palette::new(self.color));
                }
            }
            EditAction::Width => {
                self.finish();
                self.choosing_width = !self.choosing_width;
            }
            EditAction::SetWidth(width) => {
                if STROKE_WIDTHS.contains(&width) {
                    self.width = f32::from(width);
                }
            }
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn set_mode(&mut self, mode: CaptureMode) {
        if self.mode != mode && self.gesture.is_none() {
            self.finish();
            self.close_palette();
            self.mode = mode;
            self.after_selection = None;
        }
    }

    pub fn can_export(&self) -> bool {
        self.can_start(CaptureMode::Snapshot)
    }

    pub(crate) fn waiting_for_selection(&self) -> bool {
        self.rect.is_none() && self.gesture.is_none()
    }

    pub fn can_start(&self, mode: CaptureMode) -> bool {
        self.mode == mode
            && self.selection_confirmed
            && self.rect.is_some()
            && self.gesture.is_none()
    }
}
