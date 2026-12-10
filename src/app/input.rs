use super::App;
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
        #[cfg(any(windows, target_os = "macos"))]
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.gif_selection)
        {
            if event.logical_key == Key::Named(NamedKey::Escape) {
                self.close();
                return Ok(());
            }
            let outcome = if self.pressed {
                KeyOutcome::Ignored
            } else {
                self.navigation_key(&event)
            };
            return self.apply_key_outcome(el, outcome);
        }
        self.editor_key(el, &event)
    }

    fn shortcut_modifier(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        }
    }

    fn navigation_key(&mut self, event: &winit::event::KeyEvent) -> KeyOutcome {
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

    fn apply_key_outcome(&mut self, el: &ActiveEventLoop, outcome: KeyOutcome) -> Result<()> {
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
        if event.logical_key == Key::Named(NamedKey::Escape) {
            self.close();
            return Ok(());
        }
        let outcome = self.navigation_key(event);
        self.apply_key_outcome(el, outcome)
    }

    fn editor_key(&mut self, el: &ActiveEventLoop, event: &winit::event::KeyEvent) -> Result<()> {
        let key = &event.logical_key;
        let shortcut = self.shortcut_modifier();
        let Some(editor) = &mut self.editor else {
            return Ok(());
        };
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
        let before = editor.input_revision();
        if editor.hex_key(field_key, self.modifiers, typed) {
            if editor.input_revision() != before {
                self.redraw();
            }
            return Ok(());
        }

        if !self.pressed && !editor.typing() {
            let outcome = self.navigation_key(event);
            if outcome != KeyOutcome::Ignored {
                return self.apply_key_outcome(el, outcome);
            }
        }
        let Some(editor) = &mut self.editor else {
            return Ok(());
        };

        let before = editor.input_revision();
        let mut changed = true;
        match key {
            Key::Character(c)
                if shortcut
                    && (c.eq_ignore_ascii_case("z")
                        || event.physical_key == PhysicalKey::Code(KeyCode::KeyZ)) =>
            {
                if !editor.can_undo() {
                    return Ok(());
                }
                editor.undo();
            }
            Key::Named(NamedKey::Escape) if editor.typing() => {
                editor.cancel_draft();
            }
            Key::Named(NamedKey::Escape) => {
                self.close();
                return Ok(());
            }
            Key::Named(NamedKey::Enter) if editor.typing() => editor.finish(),
            _ => {
                if !editor.text_key(field_key, self.modifiers) {
                    let Some(text) = typed.filter(|text| !text.is_empty() && editor.typing())
                    else {
                        return Ok(());
                    };
                    editor.insert_text(text);
                }
                changed = editor.input_revision() != before;
            }
        }

        if changed {
            self.redraw();
        }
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

        let pointer_changed = ui.pointer != Some(self.pointer);
        let controls_changed = ui.move_pointer(self.pointer, self.editor.is_some());
        let mut changed = false;
        if let Some(editor) = &mut self.editor {
            changed = pointer_changed && editor.waiting_for_selection();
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
            let was_waiting = editor.waiting_for_selection();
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

            if was_waiting != editor.waiting_for_selection()
                || had_selection
                || editor.rect.is_some()
            {
                self.redraw();
            }
        }

        Ok(())
    }
}
