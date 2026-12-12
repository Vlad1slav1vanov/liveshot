use super::input::normalize_manual;
use super::*;
use crate::controls::BindingConflict;
use crate::model::Command;
use winit::keyboard::{Key, NamedKey, PhysicalKey};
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
