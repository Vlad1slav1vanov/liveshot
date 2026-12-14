mod editor;
mod keyboard;
mod pointer;
use super::App;
use crate::model::Point;
use anyhow::Result;
#[cfg(all(test, any(windows, target_os = "macos")))]
pub(super) use pointer::release_canvas;
use winit::{
    event::{Ime, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
};
impl App {
    pub(super) fn window_input(&mut self, el: &ActiveEventLoop, event: WindowEvent) -> Result<()> {
        let busy = self.busy();
        let Some(ui) = &mut self.ui else {
            return Ok(());
        };

        match event {
            WindowEvent::CloseRequested => {
                if !busy {
                    self.close();
                }
            }
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false) => {
                ui.invalidate_preview_output();
                self.redraw();
            }
            WindowEvent::RedrawRequested => self.draw()?,
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                self.update_binding_preview();
                if let Some(editor) = &mut self.editor
                    && editor.set_pen_straight(self.modifiers.shift_key())
                {
                    self.redraw();
                }
            }
            WindowEvent::Focused(true) if self.editor.is_none() => {
                ui.refresh_preferences();
                self.redraw();
            }
            WindowEvent::MouseWheel { delta, .. } if self.editor.is_none() => {
                ui.scroll_settings(delta);
                self.redraw();
            }
            WindowEvent::ThemeChanged(_) => self.redraw(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(el, event)?,
            WindowEvent::Ime(Ime::Commit(s)) => {
                if let Some(editor) = &mut self.editor {
                    let before = editor.input_revision();
                    if !editor.insert_hex(&s) {
                        editor.insert_text(&s);
                    }
                    if editor.input_revision() != before {
                        self.redraw();
                    }
                }
            }

            WindowEvent::Focused(false) => {
                ui.cancel_press();
                ui.pointer_left();
                ui.canvas_active(false);
                self.modifiers = Default::default();
                if self.shortcut_edit.is_some() {
                    self.cancel_binding();
                }
                if std::mem::take(&mut self.pressed)
                    && let Some(editor) = &mut self.editor
                {
                    editor.cancel_gesture();
                }
                self.redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                ui.pointer_left();
                self.redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = Point::new(position.x as f32, position.y as f32);
                self.pointer_moved(el);
            }

            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if !busy => self.pointer_button(el, state)?,
            _ => {}
        }
        Ok(())
    }
}
