use crate::controls::NativeKeys;
use winit::keyboard::{Key, NamedKey, PhysicalKey};

pub(in crate::app) struct ShortcutEdit {
    pub(super) index: usize,
    pub(super) typed: Option<String>,
    pub(super) preview: String,
}

impl ShortcutEdit {
    pub(in crate::app) fn label(&self) -> (usize, &str, bool) {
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
pub(super) enum EditInput {
    Pending,
    Cancel,
    Commit(String),
}

impl ShortcutEdit {
    pub(super) fn input(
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

    pub(super) fn modifiers_changed(&mut self, state: winit::keyboard::ModifiersState) {
        self.preview = NativeKeys::modifier_preview(state);
    }
}

pub(super) fn normalize_manual(text: &str) -> String {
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
