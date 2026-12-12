use super::App;
use crate::window::KeyOutcome;
use anyhow::Result;
use winit::{
    event::ElementState,
    event_loop::ActiveEventLoop,
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
};
impl App {
    pub(super) fn key(
        &mut self,
        el: &ActiveEventLoop,
        event: winit::event::KeyEvent,
    ) -> Result<()> {
        if event.state != ElementState::Pressed
            || self.busy()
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

    pub(in crate::app) fn shortcut_modifier(&self) -> bool {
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
}
