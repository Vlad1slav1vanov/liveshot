use super::App;
use crate::{editor::Editor, settings::ShotAction};
use crate::{
    editor::HANDLE_RADIUS,
    model::Point,
    window::{
        Action, PaletteAction, Press,
        interaction_trace::{InputKind, InputTime},
    },
};
use anyhow::Result;
use winit::{event::ElementState, event_loop::ActiveEventLoop, window::CursorIcon};

// Motion already produced a tentative rectangle. Only release confirms it,
// and the first confirmed selection consumes the automatic action exactly once.
pub(in crate::app) fn release_canvas(editor: &mut Editor, point: Point) -> Option<ShotAction> {
    editor.release(point);
    if editor.can_export() {
        editor.after_selection.take()
    } else {
        None
    }
}

impl App {
    pub(super) fn pointer_moved(&mut self, el: &ActiveEventLoop) {
        let Some(ui) = &mut self.ui else {
            return;
        };

        let pointer_changed = ui.pointer != Some(self.pointer);
        let controls_changed = ui.move_pointer(self.pointer, self.editor.is_some());
        let mut changed = false;
        if let Some(editor) = &mut self.editor {
            let view = ui.view(editor);
            let point = view.image(self.pointer);
            let radius = HANDLE_RADIUS * ui.window.scale_factor() as f32 / view.scale;
            match (!self.pressed).then(|| ui.hit(self.pointer)).flatten() {
                Some(Action::TextField | Action::Palette(PaletteAction::Hex)) => {
                    ui.set_cursor(CursorIcon::Text)
                }
                Some(Action::Palette(PaletteAction::Shade)) => ui.set_pipette_cursor(el),
                Some(Action::PanelBackground | Action::Palette(PaletteAction::Background)) => {
                    ui.set_cursor(CursorIcon::Default);
                }
                Some(_) => ui.set_cursor(CursorIcon::Pointer),
                None => ui.set_cursor(editor.cursor(point, radius).into()),
            }
            if self.pressed {
                let time = ui.trace.as_ref().map(|_| InputTime::now());
                changed = editor.motion(point);
                if let Some(trace) = &mut ui.trace
                    && let Some(time) = time
                {
                    trace.input(time, InputKind::Motion, point, changed);
                }
            } else {
                changed = pointer_changed && editor.waiting_for_selection();
            }
        }
        if changed || controls_changed {
            self.redraw();
        }
    }

    pub(super) fn pointer_button(
        &mut self,
        el: &ActiveEventLoop,
        state: ElementState,
    ) -> Result<()> {
        let Some(ui) = &mut self.ui else {
            return Ok(());
        };

        if !self.pressed {
            match state {
                ElementState::Pressed => match ui.pointer_press() {
                    Press::Position(action) => return self.action(el, action),
                    Press::Control => {
                        self.redraw();
                        return Ok(());
                    }
                    Press::Canvas => {}
                },
                ElementState::Released => {
                    if let Some(action) = ui.pointer_release() {
                        return self.action(el, action);
                    }
                    self.redraw();
                    return Ok(());
                }
            }
        }

        if let Some(editor) = &mut self.editor {
            if state == ElementState::Pressed && editor.close_palette() {
                self.redraw();
                return Ok(());
            }
            let time = ui.trace.as_ref().map(|_| InputTime::now());
            let view = ui.view(editor);
            let point = view.image(self.pointer);
            let mut automatic = None;

            let kind = if state == ElementState::Pressed {
                editor.press(
                    point,
                    HANDLE_RADIUS * ui.window.scale_factor() as f32 / view.scale,
                );
                editor.set_pen_straight(self.modifiers.shift_key());
                self.pressed = true;
                ui.canvas_active(true);
                Some(InputKind::Press)
            } else if self.pressed {
                automatic = release_canvas(editor, point);
                self.pressed = false;
                ui.canvas_active(false);
                Some(InputKind::Release)
            } else {
                None
            };
            if let Some(trace) = &mut ui.trace
                && let Some(time) = time
                && let Some(kind) = kind
            {
                trace.input(time, kind, point, false);
            }

            if let Some(action) = automatic {
                self.after_selection(el, action)?;
            } else {
                self.redraw();
            }
        }

        Ok(())
    }
}
