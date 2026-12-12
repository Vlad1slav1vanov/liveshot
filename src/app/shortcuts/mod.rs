mod conflicts;
mod input;
#[cfg(test)]
mod tests;

use super::{App, Event};
#[cfg(target_os = "linux")]
use crate::{capture, platform::linux::portals};
use crate::{
    controls::NativeKeys,
    settings::{SHORTCUTS, Settings},
    window::Action,
};
use anyhow::{Context, Result};
use conflicts::{ShortcutRoute, assignment_error, leave_edit, route_hotkey};
use input::EditInput;
pub(super) use input::ShortcutEdit;
use winit::{event::KeyEvent, event_loop::ActiveEventLoop};

impl App {
    pub(super) fn initialize_shortcuts(&mut self) {
        #[cfg(target_os = "linux")]
        if capture::is_wayland() {
            let proxy = self.proxy.clone();
            self.portal = Some(portals::spawn(move |event| {
                let _ = proxy.send_event(Event::Portal(event));
            }));
            return;
        }

        let proxy = self.proxy.clone();
        match NativeKeys::new(move |id| {
            let _ = proxy.send_event(Event::Hotkey(id));
        }) {
            Ok(mut keys) => {
                for (i, shortcut) in SHORTCUTS.iter().enumerate() {
                    let value = shortcut.binding(&self.settings);
                    if let Err(e) = keys.bind(i, value, || Ok(())) {
                        eprintln!("Сочетание {value} недоступно: {e:#}");
                        self.binding_errors[i] =
                            Some(assignment_error(None, keys.owner(value), value, &e));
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

        let active = self.shortcut_edit.as_ref().and_then(|edit| {
            self.keys
                .as_ref()
                .filter(|keys| keys.is_bound(edit.index))
                .map(|_| self.labels[edit.index].as_str())
        });
        match route_hotkey(self.shortcut_edit.as_ref(), command, active) {
            ShortcutRoute::Dispatch(command) => self.command(el, command, false),
            ShortcutRoute::Conflict(index, message) => self.fail_binding(index, message),
            ShortcutRoute::Cancel => self.cancel_binding(),
        }
    }

    pub(super) fn start_binding(&mut self, index: usize) {
        if let Some(keys) = &self.keys {
            self.shortcut_edit = Some(ShortcutEdit {
                index,
                typed: None,
                preview: NativeKeys::modifier_preview(self.modifiers),
            });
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

    pub(super) fn update_binding_preview(&mut self) {
        if let Some(edit) = &mut self.shortcut_edit
            && edit.typed.is_none()
        {
            edit.modifiers_changed(self.modifiers);
            self.redraw();
        }
    }

    pub(super) fn manual_binding(&mut self, index: usize) {
        self.start_binding(index);
        if let Some(edit) = &mut self.shortcut_edit {
            edit.typed = Some(String::new());
        }
    }

    pub(super) fn reset_binding(&mut self, index: usize) {
        self.cancel_binding();
        if let Some(ui) = &mut self.ui {
            ui.focus_control(Action::Key(index));
        }
        let value = SHORTCUTS[index].binding(&Settings::default()).to_owned();
        if let Err(error) = self.change_binding(index, value) {
            self.fail_binding(index, error.to_string());
        }
    }

    pub(super) fn cancel_binding(&mut self) {
        leave_edit(&mut self.shortcut_edit, &mut self.binding_errors, |i| {
            self.keys.as_ref().is_some_and(|keys| keys.is_bound(i))
        });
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
        let result = keys.bind(i, &value, || {
            self.settings
                .update(&self.config, |next| {
                    SHORTCUTS[i].set_binding(next, value.clone())
                })
                .context("Не удалось сохранить сочетание")
        });
        self.labels[i] = keys.label(i);
        match result {
            Ok(()) => {
                self.binding_errors[i] = None;
                self.cancel_binding();
            }
            Err(error) => {
                eprintln!("{error:#}");
                let active = keys.is_bound(i).then_some(self.labels[i].as_str());
                let message = assignment_error(active, keys.owner(&value), &value, &error);
                self.fail_binding(i, message);
            }
        }
        Ok(())
    }

    pub(super) fn record_binding(&mut self, event: KeyEvent) -> Result<()> {
        let Some(recording) = &mut self.shortcut_edit else {
            return Ok(());
        };
        let index = recording.index;
        match recording.input(
            &event.logical_key,
            event.physical_key,
            event.text.as_deref(),
            self.modifiers,
        ) {
            EditInput::Pending => self.redraw(),
            EditInput::Cancel => self.cancel_binding(),
            EditInput::Commit(value) => {
                // A physical key already registered by Liveshot also arrives
                // via the global queue. Leave editing active for that event,
                // or it would start capture after a conflicting assignment.
                if recording.typed.is_none()
                    && self
                        .keys
                        .as_ref()
                        .and_then(|keys| keys.owner(&value))
                        .is_some()
                {
                    return Ok(());
                }
                return self.change_binding(index, value);
            }
        }
        Ok(())
    }
}
