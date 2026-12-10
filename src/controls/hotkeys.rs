use crate::{
    app::Event,
    model::Command,
    settings::{SHORTCUT_COUNT, SHORTCUTS},
};
use anyhow::{Context, Result};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::fmt;
use winit::event_loop::EventLoopProxy;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum BindingConflict {
    Command,
    System,
}

impl fmt::Display for BindingConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Command => "Это сочетание уже назначено другой команде",
            Self::System => "Сочетание занято другой программой",
        })
    }
}

impl std::error::Error for BindingConflict {}

pub struct NativeKeys {
    manager: GlobalHotKeyManager,
    keys: [Option<HotKey>; SHORTCUT_COUNT],
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct PressedKeys(std::collections::HashSet<u32>);

#[cfg(target_os = "macos")]
impl PressedKeys {
    fn pressed(&mut self, event: GlobalHotKeyEvent) -> bool {
        match event.state {
            HotKeyState::Pressed => self.0.insert(event.id),
            HotKeyState::Released => {
                self.0.remove(&event.id);
                false
            }
        }
    }
}

impl NativeKeys {
    pub fn new(proxy: EventLoopProxy<Event>) -> Result<Self> {
        let manager = GlobalHotKeyManager::new()?;

        #[cfg(target_os = "macos")]
        let held = std::sync::Mutex::new(PressedKeys::default());
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            #[cfg(target_os = "macos")]
            let pressed = held.lock().is_ok_and(|mut held| held.pressed(event));
            // The Windows backend registers MOD_NOREPEAT with RegisterHotKey.
            #[cfg(not(target_os = "macos"))]
            let pressed = event.state == HotKeyState::Pressed;
            if pressed {
                let _ = proxy.send_event(Event::Hotkey(event.id));
            }
        }));

        Ok(Self {
            manager,
            keys: [None; SHORTCUT_COUNT],
        })
    }

    pub fn bind(
        &mut self,
        index: usize,
        value: &str,
        persist: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        change_registration(
            &mut self.keys,
            index,
            value,
            |key| self.manager.register(key),
            |key| self.manager.unregister(key),
            persist,
        )
    }

    pub fn action(&self, id: u32) -> Option<Command> {
        self.keys
            .iter()
            .position(|k| k.is_some_and(|k| k.id() == id))
            .map(|i| SHORTCUTS[i].command())
    }

    pub fn is_bound(&self, index: usize) -> bool {
        self.keys[index].is_some()
    }

    pub fn label(&self, index: usize) -> String {
        self.keys[index]
            .map(shortcut_label)
            .unwrap_or_else(|| "Не назначено".into())
    }
}

fn shortcut_label(key: HotKey) -> String {
    let value = key.to_string();
    if cfg!(windows) {
        value
            .split('+')
            .map(|word| match word {
                "control" => "Ctrl",
                "alt" => "Alt",
                "shift" => "Shift",
                "meta" => "Win",
                name => name
                    .strip_prefix("Key")
                    .or_else(|| name.strip_prefix("Digit"))
                    .unwrap_or(name),
            })
            .collect::<Vec<_>>()
            .join("+")
    } else {
        value
    }
}

fn replacement(keys: &[Option<HotKey>], index: usize, value: &str) -> Result<Option<HotKey>> {
    let candidate = value.parse::<HotKey>().context("Недопустимое сочетание")?;
    if keys
        .iter()
        .enumerate()
        .any(|(i, &key)| i != index && key == Some(candidate))
    {
        return Err(BindingConflict::Command.into());
    }
    Ok((keys[index] != Some(candidate)).then_some(candidate))
}

fn change_registration(
    keys: &mut [Option<HotKey>],
    index: usize,
    value: &str,
    register: impl FnOnce(HotKey) -> global_hotkey::Result<()>,
    unregister: impl FnOnce(HotKey) -> global_hotkey::Result<()>,
    persist: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let Some(candidate) = replacement(keys, index, value)? else {
        return persist();
    };

    match register(candidate) {
        Ok(()) => {}
        Err(global_hotkey::Error::AlreadyRegistered(_)) => {
            return Err(BindingConflict::System.into());
        }
        Err(error) => return Err(error).context("Не удалось назначить сочетание"),
    }

    // Keep the previous key registered until the new assignment reaches disk.
    if let Err(error) = persist() {
        if let Err(rollback) = unregister(candidate) {
            return Err(error.context(format!("Не удалось освободить новое сочетание: {rollback}")));
        }
        return Err(error);
    }

    if let Some(previous) = keys[index].replace(candidate) {
        unregister(previous).context("Не удалось освободить прежнее сочетание")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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

    #[cfg(windows)]
    #[test]
    fn legacy_settings_keep_the_custom_folder_and_prioritize_existing_shortcuts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{"directory":"C:/Shots","area":"Ctrl+Alt+G","full":"Ctrl+Alt+F9"}"#,
        )
        .unwrap();
        let settings = Settings::load(&file).unwrap();
        assert_eq!(
            settings.directory.as_deref(),
            Some(std::path::Path::new("C:/Shots"))
        );
        let registry = Registrations::default();
        let mut keys = [None; SHORTCUT_COUNT];
        let mut errors = Vec::new();
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            if let Err(error) =
                registry.bind(&mut keys, index, shortcut.binding(&settings), || Ok(()))
            {
                errors.push((shortcut.command(), error));
            }
        }
        let gif = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.command() == Command::Gif)
            .unwrap();
        assert_eq!(keys[gif], None);
        assert_eq!(keys[0], Some(settings.area.parse().unwrap()));
        assert_eq!(keys[1], Some(settings.full.parse().unwrap()));
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, Command::Gif);
        assert!(matches!(
            errors[0].1.downcast_ref(),
            Some(BindingConflict::Command)
        ));
        assert_eq!(shortcut_label(settings.gif.parse().unwrap()), "Ctrl+Alt+G");
    }

    #[cfg(windows)]
    #[test]
    fn picker_default_respects_legacy_and_external_registrations() {
        let legacy: Settings = serde_json::from_str(
            r#"{"directory":"C:/Shots","area":"Ctrl+Alt+C","full":"Ctrl+Alt+F9","gif":"Ctrl+Alt+F8","video":"Ctrl+Alt+F7"}"#,
        ).unwrap();
        let picker = legacy.picker.parse().unwrap();
        assert_eq!(shortcut_label(picker), "Ctrl+Alt+C");
        assert_eq!(
            legacy.directory.as_deref(),
            Some(std::path::Path::new("C:/Shots"))
        );

        for (settings, external, expected) in [
            (legacy, false, Some(BindingConflict::Command)),
            (Settings::default(), true, Some(BindingConflict::System)),
            (Settings::default(), false, None),
        ] {
            let registry = Registrations::default();
            if external {
                registry.register(picker).unwrap();
            }
            let mut keys = [None; SHORTCUT_COUNT];
            for (index, shortcut) in SHORTCUTS.iter().enumerate() {
                let result =
                    registry.bind(&mut keys, index, shortcut.binding(&settings), || Ok(()));
                if shortcut.command() != Command::PickColor {
                    result.unwrap();
                    assert_eq!(
                        keys[index],
                        Some(shortcut.binding(&settings).parse().unwrap())
                    );
                } else if let Some(expected) = &expected {
                    assert_eq!(
                        result.unwrap_err().downcast_ref::<BindingConflict>(),
                        Some(expected)
                    );
                    assert_eq!(keys[index], None);
                } else {
                    result.unwrap();
                    assert_eq!(keys[index], Some(picker));
                }
            }
        }
    }

    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn existing_assignment_has_priority_over_the_video_default() {
        let mut settings = Settings::default();
        settings.area.clone_from(&settings.video);
        let registry = Registrations::default();
        let mut keys = [None; SHORTCUT_COUNT];
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            let result = registry.bind(&mut keys, index, shortcut.binding(&settings), || Ok(()));
            if shortcut.command() == Command::Video {
                assert!(matches!(
                    result.unwrap_err().downcast_ref(),
                    Some(BindingConflict::Command)
                ));
                assert!(keys[index].is_none());
            } else {
                result.unwrap();
            }
        }
        assert_eq!(keys[0], Some(settings.video.parse().unwrap()));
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
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            registry
                .bind(&mut keys, index, shortcut.binding(&settings), || Ok(()))
                .unwrap();
        }
        let index = SHORTCUTS.len() - 1;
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
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            fresh_registry
                .bind(&mut reloaded, index, shortcut.binding(&loaded), || Ok(()))
                .unwrap();
        }
        assert_eq!(reloaded, keys);
        assert_eq!(*fresh_registry.0.borrow(), *registry.0.borrow());
    }
}
