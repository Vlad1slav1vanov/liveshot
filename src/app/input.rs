use super::App;
use crate::{
    editor::Editor,
    model::Point,
    window::{
        Action,
        interaction_trace::{InputKind, InputTime},
    },
};
use anyhow::Result;
use winit::{
    event::{ElementState, Ime, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
};

impl App {
    fn key(&mut self, el: &ActiveEventLoop, event: winit::event::KeyEvent) -> Result<()> {
        if event.state != ElementState::Pressed || self.busy {
            return Ok(());
        }

        if self.recording.is_some() {
            return self.record_binding(event);
        }

        let key = &event.logical_key;
        let shortcut = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };

        let Some(editor) = &mut self.editor else {
            if key == &Key::Named(NamedKey::Escape) {
                self.close();
            }
            return Ok(());
        };

        match key {
            Key::Character(c)
                if shortcut
                    && (c.eq_ignore_ascii_case("s")
                        || event.physical_key == PhysicalKey::Code(KeyCode::KeyS)) =>
            {
                return self.action(el, Action::Save);
            }
            Key::Character(c)
                if shortcut
                    && (c.eq_ignore_ascii_case("z")
                        || event.physical_key == PhysicalKey::Code(KeyCode::KeyZ)) =>
            {
                editor.undo()
            }
            Key::Named(NamedKey::Escape) if editor.typing() => {
                editor.cancel_draft();
            }
            Key::Named(NamedKey::Escape) => self.close(),
            Key::Named(NamedKey::Enter) if editor.typing() => editor.finish(),
            Key::Named(NamedKey::Backspace) if editor.typing() => {
                if let Some(text) = editor.text() {
                    text.pop();
                }
            }
            _ if !shortcut => {
                if let (Some(s), Some(t)) = (editor.text(), event.text.as_ref()) {
                    s.extend(t.chars().filter(|c| !c.is_control()));
                }
            }
            _ => {}
        }

        self.redraw();
        Ok(())
    }

    pub(super) fn window_input(&mut self, el: &ActiveEventLoop, event: WindowEvent) -> Result<()> {
        let Some(ui) = &mut self.ui else {
            return Ok(());
        };

        match event {
            WindowEvent::CloseRequested => {
                if !self.busy {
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
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(el, event)?,
            WindowEvent::Ime(Ime::Commit(s)) => {
                if let Some(text) = self.editor.as_mut().and_then(Editor::text) {
                    text.push_str(&s);
                    self.redraw();
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = Point::new(position.x as f32, position.y as f32);
                if self.pressed
                    && let Some(editor) = &mut self.editor
                {
                    let time = ui.trace.as_ref().map(|_| InputTime::now());
                    let point = ui.view(editor).image(self.pointer);
                    let changed = editor.motion(point);
                    if let Some(trace) = &mut ui.trace
                        && let Some(time) = time
                    {
                        trace.input(time, InputKind::Motion, point, changed);
                    }
                    if changed {
                        self.redraw();
                    }
                }
            }

            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if !self.busy => {
                if state == ElementState::Pressed
                    && let Some(a) = ui.hit(self.pointer)
                {
                    self.action(el, a)?;
                    return Ok(());
                }

                if let Some(editor) = &mut self.editor {
                    let time = ui.trace.as_ref().map(|_| InputTime::now());
                    let view = ui.view(editor);
                    let point = view.image(self.pointer);
                    let had_selection = editor.rect.is_some();

                    let kind = if state == ElementState::Pressed {
                        editor.press(point, 6. * ui.window.scale_factor() as f32 / view.scale);
                        self.pressed = true;
                        Some(InputKind::Press)
                    } else if self.pressed {
                        editor.release(point);
                        self.pressed = false;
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

                    if had_selection || editor.rect.is_some() {
                        self.redraw();
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
