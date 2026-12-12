use super::App;
use crate::{
    editor::{CaptureMode, EditAction},
    window::{Action, KeyOutcome, PaletteAction},
};
use anyhow::Result;
use winit::{
    event::KeyEvent,
    event_loop::ActiveEventLoop,
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
};

impl App {
    fn dismiss_editor_popup(&mut self) {
        if let Some(editor) = &mut self.editor {
            let owner = if editor.choosing_width {
                EditAction::Width
            } else {
                EditAction::Color
            };
            editor.close_palette();
            if let Some(ui) = &mut self.ui {
                ui.focus_control(Action::Edit(owner));
            }
            self.redraw();
        }
    }

    pub(super) fn editor_key(&mut self, el: &ActiveEventLoop, event: &KeyEvent) -> Result<()> {
        let shortcut = self.shortcut_modifier();
        let Some(editor) = &mut self.editor else {
            return Ok(());
        };
        let key = &event.logical_key;
        // Holding Undo must not consume the entire history. Shift+Undo is a
        // separate shortcut on both platforms and must never remove a mark.
        let single =
            shortcut && !self.modifiers.shift_key() && !self.modifiers.alt_key() && !event.repeat;
        let command = |physical, latin: &str| {
            single
                && (event.physical_key == PhysicalKey::Code(physical)
                    || matches!(key, Key::Character(c) if c.eq_ignore_ascii_case(latin)))
        };
        let popup = editor.palette.is_some() || editor.choosing_width;

        if key == &Key::Named(NamedKey::Escape) {
            if popup {
                self.dismiss_editor_popup();
            } else if editor.typing() {
                editor.cancel_draft();
                self.redraw();
            } else {
                self.close();
            }
            return Ok(());
        }
        if self.pressed
            || event.repeat
                && matches!(key, Key::Named(NamedKey::Enter | NamedKey::Space))
                && !editor.typing()
        {
            return Ok(());
        }
        #[cfg(any(windows, target_os = "macos"))]
        if single
            && event.physical_key == PhysicalKey::Code(KeyCode::KeyC)
            && !popup
            && !editor.typing()
            && editor.can_export()
        {
            return self.action(el, Action::Copy);
        }
        if command(KeyCode::KeyS, "s") {
            if !popup && editor.can_export() {
                return self.action(el, Action::Save);
            }
            return Ok(());
        }
        let select = Key::Character("a".into());
        let field_key = if command(KeyCode::KeyA, "a") {
            &select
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
            if editor.palette.as_ref().is_some_and(|p| p.edit.is_none()) {
                self.dismiss_editor_popup();
            } else if editor.input_revision() != before {
                self.redraw();
            }
            return Ok(());
        }
        if !popup && command(KeyCode::KeyZ, "z") {
            if editor.mode == CaptureMode::Snapshot && editor.can_undo() {
                editor.undo();
                self.redraw();
            }
            return Ok(());
        }
        if editor.typing() {
            if key == &Key::Named(NamedKey::Enter) {
                editor.finish();
                self.redraw();
                return Ok(());
            }
            if !editor.text_key(field_key, self.modifiers)
                && let Some(s) = typed
            {
                editor.insert_text(s);
            }
            if editor.input_revision() != before {
                self.redraw();
            }
            return Ok(());
        }

        let focus = self.ui.as_ref().and_then(|ui| ui.editor_focus());
        if let Key::Named(named) = key
            && !shortcut
            && focus.is_none()
            && editor.selection_key(*named, self.modifiers)
        {
            self.redraw();
            return Ok(());
        }
        if let (Some(Action::Palette(part)), Key::Named(named)) = (focus, key)
            && matches!(part, PaletteAction::Shade | PaletteAction::Hue)
            && let Some(p) = editor.palette.as_ref()
        {
            let step = match named {
                NamedKey::ArrowUp | NamedKey::ArrowRight => 0.01,
                NamedKey::ArrowDown | NamedKey::ArrowLeft => -0.01,
                _ => 0.,
            };
            if step != 0. {
                if part == PaletteAction::Hue {
                    editor.choose_gradient(Some((p.hue + step).rem_euclid(1.)), None);
                } else {
                    let mut shade = (p.saturation, p.value);
                    let component = if matches!(named, NamedKey::ArrowLeft | NamedKey::ArrowRight) {
                        &mut shade.0
                    } else {
                        &mut shade.1
                    };
                    *component = (*component + step).clamp(0., 1.);
                    editor.choose_gradient(None, Some(shade));
                }
                self.redraw();
                return Ok(());
            }
        }
        let outcome = self.navigation_key(event);
        match outcome {
            KeyOutcome::Action(Action::Palette(part)) => {
                if let Some(editor) = &mut self.editor {
                    match part {
                        PaletteAction::Hex => {
                            editor.focus_hex(0);
                            self.redraw();
                            return Ok(());
                        }
                        PaletteAction::Preset(i) => editor.choose_preset(i),
                        _ => {}
                    }
                }
                self.dismiss_editor_popup();
                Ok(())
            }
            KeyOutcome::Action(Action::Edit(EditAction::SetWidth(width))) => {
                self.dismiss_editor_popup();
                self.action(el, Action::Edit(EditAction::SetWidth(width)))
            }
            _ => self.apply_key_outcome(el, outcome),
        }
    }
}
