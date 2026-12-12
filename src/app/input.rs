use super::App;
use crate::{editor::Editor, settings::ShotAction};
use crate::{
    editor::HANDLE_RADIUS,
    model::Point,
    window::{
        Action, KeyOutcome, PaletteAction, Press,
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

// Motion already produced a tentative rectangle. Only release confirms it,
// and the first confirmed selection consumes the automatic action exactly once.
pub(super) fn release_canvas(editor: &mut Editor, point: Point) -> Option<ShotAction> {
    editor.release(point);
    if editor.can_export() {
        editor.after_selection.take()
    } else {
        None
    }
}

impl App {
    fn key(&mut self, el: &ActiveEventLoop, event: winit::event::KeyEvent) -> Result<()> {
        if event.state != ElementState::Pressed
            || self.busy
            || event.repeat && event.logical_key == Key::Named(NamedKey::Escape)
        {
            return Ok(());
        }

        if self.shortcut_edit.is_some() {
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

        if self.editor.is_none() {
            return self.settings_key(el, &event);
        }
        self.editor_key(el, &event)
    }

    pub(super) fn shortcut_modifier(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        }
    }

    pub(super) fn navigation_key(&mut self, event: &winit::event::KeyEvent) -> KeyOutcome {
        if self.shortcut_modifier() || self.modifiers.alt_key() {
            return KeyOutcome::Ignored;
        }
        let Key::Named(key) = event.logical_key else {
            return KeyOutcome::Ignored;
        };
        let Some(ui) = &mut self.ui else {
            return KeyOutcome::Ignored;
        };
        if self.editor.is_some() {
            ui.editor_key(key, self.modifiers.shift_key(), event.repeat)
        } else {
            ui.settings_key(key, self.modifiers.shift_key(), event.repeat)
        }
    }

    pub(super) fn apply_key_outcome(
        &mut self,
        el: &ActiveEventLoop,
        outcome: KeyOutcome,
    ) -> Result<()> {
        match outcome {
            KeyOutcome::Ignored | KeyOutcome::Consumed => Ok(()),
            KeyOutcome::Redraw => {
                self.redraw();
                Ok(())
            }
            KeyOutcome::Action(action) => self.action(el, action),
        }
    }

    fn settings_key(&mut self, el: &ActiveEventLoop, event: &winit::event::KeyEvent) -> Result<()> {
        if self.shortcut_modifier()
            && event.physical_key == PhysicalKey::Code(KeyCode::KeyC)
            && self.copy_selected_path()
        {
            return Ok(());
        }
        if event.logical_key == Key::Named(NamedKey::Escape) {
            if self.ui.as_mut().is_some_and(|ui| ui.close_settings_popup()) {
                self.redraw();
                return Ok(());
            }
            self.close();
            return Ok(());
        }
        let outcome = self.navigation_key(event);
        self.apply_key_outcome(el, outcome)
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
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                self.update_binding_preview();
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
            } if !self.busy => self.pointer_button(el, state)?,
            _ => {}
        }
        Ok(())
    }

    fn pointer_moved(&mut self, el: &ActiveEventLoop) {
        let Some(ui) = &mut self.ui else {
            return;
        };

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

    fn pointer_button(&mut self, el: &ActiveEventLoop, state: ElementState) -> Result<()> {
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
            let had_selection = editor.rect.is_some();
            let mut automatic = None;

            let kind = if state == ElementState::Pressed {
                editor.press(
                    point,
                    HANDLE_RADIUS * ui.window.scale_factor() as f32 / view.scale,
                );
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
            } else if had_selection || editor.rect.is_some() {
                self.redraw();
            }
        }

        Ok(())
    }
}
