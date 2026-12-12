use super::App;
#[cfg(target_os = "linux")]
use crate::{capture, portals};
use crate::{
    controls::{BindingConflict, NativeKeys},
    settings::{SHORTCUTS, Settings},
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
    preview: String,
}

impl ShortcutEdit {
    pub(super) fn label(&self) -> (usize, &str, bool) {
        (
            self.index,
            self.typed.as_deref().unwrap_or_else(|| {
                if self.preview.is_empty() {
                    "Нажмите сочетание…"
                } else {
                    &self.preview
                }
            }),
            self.typed.is_some(),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
enum EditInput {
    Pending,
    Cancel,
    Commit(String),
}

impl ShortcutEdit {
    fn input(
        &mut self,
        key: &Key,
        physical: PhysicalKey,
        text: Option<&str>,
        modifiers: winit::keyboard::ModifiersState,
    ) -> EditInput {
        if *key == Key::Named(NamedKey::Escape) {
            return EditInput::Cancel;
        }
        if *key == Key::Named(NamedKey::Tab) && modifiers.is_empty() {
            if self.typed.is_some() {
                return EditInput::Cancel;
            }
            self.typed = Some(String::new());
            return EditInput::Pending;
        }
        if let Some(value) = &mut self.typed {
            if key == &Key::Named(NamedKey::Enter) {
                return EditInput::Commit(normalize_manual(value));
            }
            if key == &Key::Named(NamedKey::Backspace) {
                value.pop();
            } else if let Some(text) = text {
                value.extend(
                    text.chars()
                        .filter(|c| !c.is_control())
                        .take(64usize.saturating_sub(value.chars().count())),
                );
            }
            return EditInput::Pending;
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
            return EditInput::Pending;
        }
        let PhysicalKey::Code(code) = physical else {
            return EditInput::Pending;
        };
        let mut value = String::new();
        for (enabled, prefix) in [
            (modifiers.control_key(), "Control+"),
            (modifiers.alt_key(), "Alt+"),
            (modifiers.shift_key(), "Shift+"),
            (modifiers.super_key(), "Super+"),
        ] {
            if enabled {
                value.push_str(prefix);
            }
        }
        value.push_str(&format!("{code:?}"));
        EditInput::Commit(value)
    }

    fn modifiers_changed(&mut self, state: winit::keyboard::ModifiersState) {
        self.preview = NativeKeys::modifier_preview(state);
    }
}

fn assignment_error(
    previous: Option<&str>,
    owner: Option<usize>,
    value: &str,
    error: &anyhow::Error,
) -> String {
    let reason = match (error.downcast_ref::<BindingConflict>(), owner) {
        (Some(BindingConflict::Command), Some(index)) => {
            format!("Занято командой «{}».", SHORTCUTS[index].label())
        }
        _ => format!("{error}."),
    };
    let candidate = NativeKeys::display_name(value)
        .map(|name| format!("{name} · "))
        .unwrap_or_default();
    let status = previous
        .map(|old| format!("Действует {old}."))
        .unwrap_or_else(|| "Не назначено. Команда доступна в меню.".into());
    format!("{candidate}{reason} {status}")
}

#[derive(Debug, PartialEq, Eq)]
enum ShortcutRoute {
    Dispatch(crate::model::Command),
    Conflict(usize, String),
    Cancel,
}

fn route_hotkey(
    edit: Option<&ShortcutEdit>,
    command: crate::model::Command,
    active: Option<&str>,
) -> ShortcutRoute {
    let Some(edit) = edit else {
        return ShortcutRoute::Dispatch(command);
    };
    let index = edit.index;
    let owner = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == command);
    if owner == Some(index) {
        ShortcutRoute::Cancel
    } else {
        ShortcutRoute::Conflict(
            index,
            assignment_error(active, owner, "", &BindingConflict::Command.into()),
        )
    }
}

fn leave_edit(
    edit: &mut Option<ShortcutEdit>,
    errors: &mut [Option<String>],
    bound: impl FnOnce(usize) -> bool,
) {
    if let Some(recording) = edit.take()
        && bound(recording.index)
    {
        errors[recording.index] = None;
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

fn normalize_manual(text: &str) -> String {
    let value = text
        .trim()
        .replace('⇧', "Shift+")
        .replace('⌘', "Cmd+")
        .replace('⌃', "Ctrl+")
        .replace('⌥', "Alt+");
    value
        .split('+')
        .map(|s| match s.trim() {
            s if s.eq_ignore_ascii_case("win") => "Meta",
            "←" => "Left",
            "→" => "Right",
            "↑" => "Up",
            "↓" => "Down",
            "Пробел" | "пробел" => "Space",
            s => s,
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Command;
    use winit::keyboard::{KeyCode, ModifiersState as Mods};

    fn recorder() -> ShortcutEdit {
        ShortcutEdit {
            index: 1,
            typed: None,
            preview: String::new(),
        }
    }

    #[test]
    fn modifiers_are_live_and_physical_keys_survive_russian_layout() {
        let mut edit = recorder();
        let shift = Mods::SHIFT;
        edit.modifiers_changed(shift);
        assert_eq!(
            edit.label().1,
            if cfg!(target_os = "macos") {
                "⇧"
            } else {
                "Shift"
            }
        );
        edit.modifiers_changed(shift | Mods::SUPER);
        if cfg!(target_os = "macos") {
            assert_eq!(edit.label().1, "⇧⌘");
        }
        let physical = PhysicalKey::Code(KeyCode::KeyR);
        for text in ["R", "К", "к"] {
            assert_eq!(
                edit.input(
                    &Key::Character(text.into()),
                    physical,
                    Some(text),
                    shift | Mods::SUPER
                ),
                EditInput::Commit("Shift+Super+KeyR".into())
            );
        }
        edit.modifiers_changed(Mods::empty());
        assert_eq!(edit.label().1, "Нажмите сочетание…");
        assert_eq!(
            edit.input(
                &Key::Named(NamedKey::Escape),
                PhysicalKey::Code(KeyCode::Escape),
                None,
                Mods::empty()
            ),
            EditInput::Cancel
        );
    }

    #[test]
    fn manual_mode_is_explicit_and_commits_only_on_enter() {
        let mut edit = recorder();
        let mut press =
            |key, code, text| edit.input(&key, PhysicalKey::Code(code), text, Mods::empty());
        assert_eq!(
            press(Key::Named(NamedKey::Enter), KeyCode::Enter, None),
            EditInput::Commit("Enter".into())
        );
        assert_eq!(
            press(Key::Named(NamedKey::Tab), KeyCode::Tab, None),
            EditInput::Pending
        );
        assert_eq!(
            press(
                Key::Character("x".into()),
                KeyCode::KeyX,
                Some("Ctrl+Alt+F7")
            ),
            EditInput::Pending
        );
        press(Key::Named(NamedKey::Backspace), KeyCode::Backspace, None);
        press(Key::Character("8".into()), KeyCode::Digit8, Some("8"));
        assert_eq!(
            press(Key::Named(NamedKey::Enter), KeyCode::Enter, None),
            EditInput::Commit("Ctrl+Alt+F8".into())
        );
    }

    #[test]
    fn native_event_while_editing_never_launches_capture_and_identifies_owner() {
        let edit = recorder();
        assert_eq!(
            route_hotkey(Some(&edit), Command::Full, Some("F7")),
            ShortcutRoute::Cancel
        );
        assert_eq!(
            route_hotkey(Some(&edit), Command::Area, Some("F7")),
            ShortcutRoute::Conflict(1, "Занято командой «Снять область». Действует F7.".into())
        );
        assert_eq!(
            route_hotkey(None, Command::Area, None),
            ShortcutRoute::Dispatch(Command::Area)
        );
        let external = assignment_error(Some("F7"), None, "F8", &BindingConflict::System.into());
        assert_eq!(
            external,
            "F8 · Сочетание занято другой программой. Действует F7."
        );
        let unavailable = assignment_error(None, None, "F8", &BindingConflict::System.into());
        assert!(unavailable.contains("Не назначено. Команда доступна в меню."));
    }

    #[test]
    fn esc_focus_loss_and_page_change_discard_pending_input_and_keep_startup_errors() {
        for bound in [true, false] {
            let mut input = Some(ShortcutEdit {
                typed: Some("Ctrl+".into()),
                ..recorder()
            });
            let mut errors = [None, Some("Занято".to_owned())];
            leave_edit(&mut input, &mut errors, |index| index == 1 && bound);
            assert!(input.is_none());
            assert_eq!(errors[1].is_none(), bound);
            assert_eq!(
                route_hotkey(input.as_ref(), Command::Area, None),
                ShortcutRoute::Dispatch(Command::Area)
            );
        }
    }

    #[test]
    fn manual_and_physical_input_use_the_same_registration_values() {
        for (manual, physical) in [
            ("⇧⌘G", "Super+Shift+KeyG"),
            ("Ctrl + Alt + F8", "Control+Alt+F8"),
            ("Win + ←", "Super+ArrowLeft"),
            ("Alt+Пробел", "Alt+Space"),
        ] {
            assert_eq!(
                NativeKeys::display_name(&normalize_manual(manual)).unwrap(),
                NativeKeys::display_name(physical).unwrap()
            );
        }
    }
}
