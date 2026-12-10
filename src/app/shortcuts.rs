use super::App;
#[cfg(target_os = "linux")]
use crate::{capture, portals};
use crate::{
    controls::{BindingConflict, NativeKeys},
    settings::SHORTCUTS,
    window::Action,
};
use anyhow::{Context, Result};
use winit::{
    event::KeyEvent,
    event_loop::ActiveEventLoop,
    keyboard::{Key, NamedKey, PhysicalKey},
};

pub(super) struct ShortcutEdit {
    index: usize,
    typed: Option<String>,
}

impl ShortcutEdit {
    pub(super) fn label(&self) -> (usize, &str) {
        (
            self.index,
            self.typed.as_deref().unwrap_or("Нажмите сочетание…"),
        )
    }
}

impl App {
    pub(super) fn initialize_shortcuts(&mut self) {
        #[cfg(target_os = "linux")]
        if capture::is_wayland() {
            self.portal = Some(portals::spawn(self.proxy.clone()));
            return;
        }

        match NativeKeys::new(self.proxy.clone()) {
            Ok(mut keys) => {
                for (i, shortcut) in SHORTCUTS.iter().enumerate() {
                    let value = shortcut.binding(&self.settings);
                    if let Err(e) = keys.bind(i, value, || Ok(())) {
                        eprintln!("Сочетание {value} недоступно: {e:#}");
                        self.binding_errors[i] = Some(e.to_string());
                    }
                    self.labels[i] = keys.label(i);
                }
                self.keys = Some(keys);
            }
            Err(e) => self.notice = format!("Глобальные сочетания недоступны: {e}"),
        }
    }

    pub(super) fn hotkey(&mut self, el: &ActiveEventLoop, id: u32) {
        let Some(command) = self.keys.as_ref().and_then(|keys| keys.action(id)) else {
            return;
        };

        if let Some(recording) = &self.shortcut_edit {
            if command == SHORTCUTS[recording.index].command() {
                self.cancel_binding();
            } else {
                self.fail_binding(recording.index, BindingConflict::Command.to_string());
            }
            return;
        }

        self.command(el, command, false);
    }

    pub(super) fn start_binding(&mut self, index: usize) {
        if let Some(keys) = &self.keys {
            self.shortcut_edit = Some(ShortcutEdit { index, typed: None });
            if keys.is_bound(index) {
                self.binding_errors[index] = None;
            }
            if let Some(ui) = &mut self.ui {
                ui.focus_control(Action::Key(index));
            }
        }

        #[cfg(target_os = "linux")]
        if let Some(tx) = &self.portal {
            let _ = tx.send(());
        }
    }

    pub(super) fn cancel_binding(&mut self) {
        if let Some(recording) = self.shortcut_edit.take()
            && self
                .keys
                .as_ref()
                .is_some_and(|keys| keys.is_bound(recording.index))
        {
            self.binding_errors[recording.index] = None;
        }
        self.redraw();
    }

    fn fail_binding(&mut self, index: usize, message: String) {
        self.shortcut_edit = None;
        self.binding_errors[index] = Some(message);
        self.redraw();
    }

    fn change_binding(&mut self, i: usize, value: String) -> Result<()> {
        let keys = self
            .keys
            .as_mut()
            .context("Глобальные сочетания недоступны")?;
        let mut next = self.settings.clone();
        let result = keys.bind(i, &value, || {
            SHORTCUTS[i].set_binding(&mut next, value.clone());
            next.write(&self.config)
                .context("Не удалось сохранить сочетание")?;
            self.settings = next;
            Ok(())
        });
        self.labels[i] = keys.label(i);
        match result {
            Ok(()) => self.cancel_binding(),
            Err(error) => {
                eprintln!("{error:#}");
                self.fail_binding(i, error.to_string());
            }
        }
        Ok(())
    }

    pub(super) fn record_binding(&mut self, event: KeyEvent) -> Result<()> {
        let Some(recording) = &mut self.shortcut_edit else {
            return Ok(());
        };
        let index = recording.index;
        let key = &event.logical_key;

        if key == &Key::Named(NamedKey::Escape) {
            self.cancel_binding();
            return Ok(());
        }

        if key == &Key::Named(NamedKey::Enter) {
            if let Some(value) = recording.typed.clone() {
                return self.change_binding(index, value);
            }

            recording.typed = Some(String::new());
            self.redraw();
            return Ok(());
        }

        if let Some(value) = &mut recording.typed {
            if key == &Key::Named(NamedKey::Backspace) {
                value.pop();
            } else if let Some(text) = event.text {
                value.extend(text.chars().filter(char::is_ascii_graphic));
            }

            self.redraw();
            return Ok(());
        }

        if matches!(
            key,
            Key::Named(
                NamedKey::Control
                    | NamedKey::Shift
                    | NamedKey::Alt
                    | NamedKey::Super
                    | NamedKey::Meta
            )
        ) {
            return Ok(());
        }

        let PhysicalKey::Code(code) = event.physical_key else {
            return Ok(());
        };

        let mut value = String::new();
        for (enabled, prefix) in [
            (self.modifiers.control_key(), "Control+"),
            (self.modifiers.alt_key(), "Alt+"),
            (self.modifiers.shift_key(), "Shift+"),
            (self.modifiers.super_key(), "Super+"),
        ] {
            if enabled {
                value.push_str(prefix);
            }
        }

        value.push_str(&format!("{code:?}"));

        self.change_binding(index, value)
    }
}
