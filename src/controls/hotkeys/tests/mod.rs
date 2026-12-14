use super::registration::replacement;
use super::*;
use crate::settings::Settings;
use std::{cell::RefCell, collections::HashSet};

#[cfg(target_os = "macos")]
#[test]
fn holding_the_recording_shortcut_dispatches_once_until_release() {
    let mut keys = PressedKeys::default();
    let press = GlobalHotKeyEvent {
        id: 8,
        state: HotKeyState::Pressed,
    };
    assert!(keys.pressed(press));
    assert!(!keys.pressed(press));
    assert!(!keys.pressed(GlobalHotKeyEvent {
        state: HotKeyState::Released,
        ..press
    }));
    assert!(keys.pressed(press));
}

#[derive(Default)]
struct Registrations(RefCell<HashSet<HotKey>>);

impl Registrations {
    fn register(&self, key: HotKey) -> global_hotkey::Result<()> {
        if self.0.borrow_mut().insert(key) {
            Ok(())
        } else {
            Err(global_hotkey::Error::AlreadyRegistered(key))
        }
    }

    fn unregister(&self, key: HotKey) -> global_hotkey::Result<()> {
        if self.0.borrow_mut().remove(&key) {
            Ok(())
        } else {
            Err(global_hotkey::Error::FailedToUnRegister(key))
        }
    }

    fn bind(
        &self,
        keys: &mut [Option<HotKey>],
        index: usize,
        value: &str,
        persist: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        change_registration(
            keys,
            index,
            value,
            |key| self.register(key),
            |key| self.unregister(key),
            persist,
        )
    }
}

#[test]
fn conflicting_shortcut_leaves_both_saved_assignments_available_after_reload() {
    let config = tempfile::tempdir().unwrap();
    let file = config.path().join("settings.json");
    let before = Settings {
        area: "Ctrl+Alt+F8".into(),
        full: "Ctrl+Alt+F9".into(),
        ..Settings::default()
    };
    before.write(&file).unwrap();
    let keys = [
        Some(before.area.parse().unwrap()),
        Some(before.full.parse().unwrap()),
    ];
    assert!(
        replacement(&keys, 0, "Control+Alt+F9")
            .unwrap_err()
            .is::<BindingConflict>()
    );
    let after = Settings::load(&file).unwrap();
    assert_eq!(after.area, before.area);
    assert_eq!(after.full, before.full);
    assert_eq!(replacement(&keys, 0, &before.area).unwrap(), None);
}

#[test]
fn external_conflict_keeps_previous_registration_and_skips_persistence() {
    let registry = Registrations::default();
    let previous = "Ctrl+Alt+F8".parse().unwrap();
    let reserved = "Ctrl+Alt+F9".parse().unwrap();
    registry.register(previous).unwrap();
    registry.register(reserved).unwrap();
    let mut keys = [Some(previous)];
    let error = registry
        .bind(&mut keys, 0, "Ctrl+Alt+F9", || {
            panic!("conflict must not be saved")
        })
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref(),
        Some(BindingConflict::System)
    ));
    assert_eq!(keys[0], Some(previous));
    assert_eq!(*registry.0.borrow(), HashSet::from([previous, reserved]));
}

#[test]
fn failed_save_releases_the_candidate_and_leaves_prior_registrations_available() {
    let registry = Registrations::default();
    let prior = "Ctrl+Alt+F8".parse().unwrap();
    let other = "Ctrl+Alt+F7".parse().unwrap();
    registry.register(prior).unwrap();
    registry.register(other).unwrap();
    let mut keys = [Some(prior), Some(other), None];
    let before = keys;
    let directory = tempfile::tempdir().unwrap();
    let settings = Settings::default();

    for index in [0, 2] {
        assert!(
            registry
                .bind(&mut keys, index, "Ctrl+Alt+F9", || {
                    assert!(registry.0.borrow().contains(&prior));
                    settings.write(directory.path())
                })
                .is_err()
        );
        assert_eq!(keys, before);
        assert_eq!(*registry.0.borrow(), HashSet::from([prior, other]));
    }
}

#[test]
fn successful_rebinding_persists_the_new_key_and_leaves_other_assignments_registered() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let registry = Registrations::default();
    let mut settings = Settings::default();
    let mut keys = [None; SHORTCUT_COUNT];
    for (index, binding) in settings.shortcut_bindings() {
        registry.bind(&mut keys, index, binding, || Ok(())).unwrap();
    }
    let index = keys.iter().rposition(Option::is_some).unwrap();
    let previous = keys[index].unwrap();
    let replacement = "Ctrl+Alt+F9";
    registry
        .bind(&mut keys, index, replacement, || {
            SHORTCUTS[index].set_binding(&mut settings, replacement.into());
            settings.write(&file)
        })
        .unwrap();
    assert!(!registry.0.borrow().contains(&previous));
    let fresh_registry = Registrations::default();
    let loaded = Settings::load(&file).unwrap();
    let mut reloaded = [None; SHORTCUT_COUNT];
    for (index, binding) in loaded.shortcut_bindings() {
        fresh_registry
            .bind(&mut reloaded, index, binding, || Ok(()))
            .unwrap();
    }
    assert_eq!(reloaded, keys);
    assert_eq!(*fresh_registry.0.borrow(), *registry.0.borrow());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn clearing_a_registration_releases_only_that_key() {
    let registry = Registrations::default();
    let area = "Ctrl+Alt+F8".parse().unwrap();
    let video = "Ctrl+Alt+F9".parse().unwrap();
    registry.register(area).unwrap();
    registry.register(video).unwrap();
    let mut slot = Some(area);

    registration::clear_registration(&mut slot, |key| registry.unregister(key)).unwrap();
    assert_eq!(slot, None);
    assert_eq!(*registry.0.borrow(), HashSet::from([video]));
    registration::clear_registration(&mut slot, |_| panic!("empty slot has no key")).unwrap();
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn refused_release_keeps_the_last_confirmed_slot() {
    let key = "Ctrl+Alt+F8".parse().unwrap();
    let mut slot = Some(key);
    let error = registration::clear_registration(&mut slot, |key| {
        Err(global_hotkey::Error::FailedToUnRegister(key))
    })
    .unwrap_err();
    assert_eq!(slot, Some(key));
    assert!(error.to_string().contains("Не удалось освободить"));
}

#[cfg(any(windows, target_os = "macos"))]
mod migration;
