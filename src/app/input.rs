use super::App;
use crate::{
    editor::HANDLE_RADIUS,
    model::Point,
    window::{
        Action, PaletteAction, Press,
        interaction_trace::{InputKind, InputTime},
    },
};
use anyhow::Result;
use winit::{
    event::{ElementState, Ime, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
    window::CursorIcon,
};

impl App {
    fn key(&mut self, el: &ActiveEventLoop, event: winit::event::KeyEvent) -> Result<()> {
        if event.state != ElementState::Pressed
            || self.busy
            || event.repeat && event.logical_key == Key::Named(NamedKey::Escape)
        {
            return Ok(());
        }

        if self.recording.is_some() {
            return if event.repeat
                && matches!(
                    event.logical_key,
                    Key::Named(NamedKey::Enter | NamedKey::Space)
                ) {
                Ok(())
            } else {
                self.record_binding(event)
            };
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
            } else if let Key::Named(key) = *key
                && let Some(ui) = &mut self.ui
                && !shortcut
                && !self.modifiers.alt_key()
            {
                let (handled, action) =
                    ui.settings_key(key, self.modifiers.shift_key(), event.repeat);
                if let Some(action) = action {
                    return self.action(el, action);
                }
                if handled {
                    self.redraw();
                }
            }
            return Ok(());
        };

        #[cfg(any(windows, target_os = "macos"))]
        if editor.gif_selection {
            if key == &Key::Named(NamedKey::Escape) {
                self.close();
            } else if !self.pressed
                && !shortcut
                && !self.modifiers.alt_key()
                && let Key::Named(key) = *key
                && let Some(ui) = &mut self.ui
            {
                let (handled, action) =
                    ui.editor_key(key, self.modifiers.shift_key(), event.repeat);
                if let Some(action) = action {
                    return self.action(el, action);
                }
                if handled {
                    self.redraw();
                }
            }
            return Ok(());
        }

        if key == &Key::Named(NamedKey::Escape) && editor.close_palette() {
            self.redraw();
            return Ok(());
        }
        if shortcut
            && (event.physical_key == PhysicalKey::Code(KeyCode::KeyS)
                || matches!(key, Key::Character(c) if c.eq_ignore_ascii_case("s")))
        {
            return self.action(el, Action::Save);
        }
        let select_all = Key::Character("a".into());
        let field_key = if shortcut && event.physical_key == PhysicalKey::Code(KeyCode::KeyA) {
            &select_all
        } else {
            key
        };
        let typed = if shortcut {
            None
        } else {
            event.text.as_deref()
        };
        if editor.hex_key(field_key, self.modifiers, typed) {
            self.redraw();
            return Ok(());
        }

        if !self.pressed
            && !editor.typing()
            && !shortcut
            && !self.modifiers.alt_key()
            && let Key::Named(key) = *key
            && let Some(ui) = &mut self.ui
        {
            let (handled, action) = ui.editor_key(key, self.modifiers.shift_key(), event.repeat);
            if handled {
                if let Some(action) = action {
                    return self.action(el, action);
                }
                self.redraw();
                return Ok(());
            }
        }

        match key {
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
            _ => {
                if !editor.text_key(field_key, self.modifiers)
                    && let Some(text) = typed
                {
                    editor.insert_text(text);
                }
            }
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
                if let Some(editor) = &mut self.editor {
                    if !editor.insert_hex(&s) {
                        editor.insert_text(&s);
                    }
                    self.redraw();
                }
            }

            WindowEvent::Focused(false) => {
                ui.cancel_press();
                ui.pointer_left();
                ui.canvas_active(false);
                self.modifiers = Default::default();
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
                        Some(
                            Action::PanelBackground | Action::Palette(PaletteAction::Background),
                        ) => {
                            ui.set_cursor(CursorIcon::Default);
                        }
                        Some(_) => ui.set_cursor(CursorIcon::Pointer),
                        None => ui.set_cursor(editor.cursor(point, radius)),
                    }
                    if self.pressed {
                        let time = ui.trace.as_ref().map(|_| InputTime::now());
                        changed = editor.motion(point);
                        if let Some(trace) = &mut ui.trace
                            && let Some(time) = time
                        {
                            trace.input(time, InputKind::Motion, point, changed);
                        }
                    }
                }
                if changed || controls_changed {
                    self.redraw();
                }
            }

            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if !self.busy => {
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
                    let had_selection = editor.rect.is_some();

                    let kind = if state == ElementState::Pressed {
                        editor.press(
                            point,
                            HANDLE_RADIUS * ui.window.scale_factor() as f32 / view.scale,
                        );
                        self.pressed = true;
                        ui.canvas_active(true);
                        Some(InputKind::Press)
                    } else if self.pressed {
                        editor.release(point);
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
