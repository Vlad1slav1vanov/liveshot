use super::App;
#[cfg(target_os = "linux")]
use crate::{capture, portals};
use crate::{
    controls::{BindingConflict, NativeKeys},
    model::Command,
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
                for (i, value) in self.settings.hotkeys().iter().enumerate() {
                    if let Err(e) = keys.bind(i, value) {
                        self.notice = format!("Сочетание {value} недоступно: {e}");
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

        if let Some(recording) = &self.recording {
            if command == [Command::Area, Command::Full][recording.index] {
                self.cancel_binding();
            } else {
                self.show_binding_conflict(recording.index);
            }
            return;
        }

        self.command(el, command, false);
    }

    pub(super) fn start_binding(&mut self, index: usize) {
        if self.keys.is_some() {
            self.recording = Some(ShortcutEdit { index, typed: None });
            self.binding_error = None;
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
        self.recording = None;
        self.binding_error = None;
        self.redraw();
    }

    fn show_binding_conflict(&mut self, index: usize) {
        self.binding_error = Some((index, BindingConflict.to_string()));
        self.redraw();
    }

    fn change_binding(&mut self, i: usize, value: String) -> Result<()> {
        let keys = self
            .keys
            .as_mut()
            .context("Глобальные сочетания недоступны")?;

        if let Err(error) = keys.bind(i, &value) {
            if error.is::<BindingConflict>() {
                self.show_binding_conflict(i);
                return Ok(());
            }
            return Err(error.context("Не удалось назначить сочетание"));
        }

        let mut next = self.settings.clone();
        if i == 0 {
            next.area = value;
        } else {
            next.full = value;
        }

        if let Err(e) = next.write(&self.config) {
            keys.bind(i, self.settings.hotkeys()[i])?;
            return Err(e);
        }

        self.settings = next;
        self.labels[i] = keys.label(i);
        self.cancel_binding();
        Ok(())
    }

    pub(super) fn record_binding(&mut self, event: KeyEvent) -> Result<()> {
        let Some(recording) = &mut self.recording else {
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
            self.binding_error = None;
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
