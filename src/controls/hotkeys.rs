use crate::{
    app::Event,
    model::Command,
    settings::{SHORTCUT_COUNT, SHORTCUTS},
};
use anyhow::{Context, Result};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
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
        command_for_id(&self.keys, id)
    }

    pub fn is_bound(&self, index: usize) -> bool {
        self.keys[index].is_some()
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn active_label(&self, command: Command) -> Option<String> {
        let index = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.command() == command)?;
        self.keys[index].map(shortcut_label)
    }

    pub(crate) fn owner(&self, binding: &str) -> Option<usize> {
        let key = binding.parse::<HotKey>().ok()?;
        self.keys.iter().position(|k| *k == Some(key))
    }

    pub(crate) fn modifier_preview(state: winit::keyboard::ModifiersState) -> String {
        let mut mods = Modifiers::empty();
        mods.set(Modifiers::CONTROL, state.control_key());
        mods.set(Modifiers::ALT, state.alt_key());
        mods.set(Modifiers::SHIFT, state.shift_key());
        mods.set(Modifiers::META, state.super_key());
        format_chord(mods, None, cfg!(target_os = "macos"), true)
    }

    pub(crate) fn display_name(value: &str) -> Option<String> {
        value.parse::<HotKey>().ok().map(shortcut_label)
    }

    pub fn label(&self, index: usize) -> String {
        self.keys[index]
            .map(shortcut_label)
            .unwrap_or_else(|| "Не назначено".into())
    }
}

fn command_for_id(keys: &[Option<HotKey>; SHORTCUT_COUNT], id: u32) -> Option<Command> {
    keys.iter()
        .position(|k| k.is_some_and(|k| k.id() == id))
        .map(|i| SHORTCUTS[i].command())
}

fn shortcut_label(key: HotKey) -> String {
    format_chord(key.mods, Some(key.key), cfg!(target_os = "macos"), true)
}

fn format_chord(modifiers: Modifiers, key: Option<Code>, mac: bool, symbols: bool) -> String {
    let labels = if mac && symbols {
        ["⌃", "⌥", "⇧", "⌘"]
    } else if mac {
        ["Ctrl", "Option", "Shift", "Cmd"]
    } else {
        [
            "Ctrl",
            "Alt",
            "Shift",
            if cfg!(target_os = "linux") {
                "Meta"
            } else {
                "Win"
            },
        ]
    };
    let mut keys = [
        Modifiers::CONTROL,
        Modifiers::ALT,
        Modifiers::SHIFT,
        Modifiers::META,
    ]
    .into_iter()
    .zip(labels)
    .filter_map(|(flag, label)| modifiers.contains(flag).then_some(label))
    .collect::<Vec<_>>();
    let name;
    if let Some(code) = key {
        name = code.to_string();
        let label = match code {
            Code::ArrowLeft => {
                if symbols {
                    "←"
                } else {
                    "Влево"
                }
            }
            Code::ArrowRight => {
                if symbols {
                    "→"
                } else {
                    "Вправо"
                }
            }
            Code::ArrowUp => {
                if symbols {
                    "↑"
                } else {
                    "Вверх"
                }
            }
            Code::ArrowDown => {
                if symbols {
                    "↓"
                } else {
                    "Вниз"
                }
            }
            Code::Space => "Пробел",
            Code::Escape => "Esc",
            Code::PageUp => "Page Up",
            Code::PageDown => "Page Down",
            Code::PrintScreen => "Print Screen",
            Code::ScrollLock => "Scroll Lock",
            Code::CapsLock => "Caps Lock",
            Code::NumLock => "Num Lock",
            Code::Minus => "-",
            Code::Equal => "=",
            Code::Comma => ",",
            Code::Period => ".",
            Code::Slash => "/",
            Code::Backslash => "\\",
            Code::Quote => "'",
            Code::BracketLeft => "[",
            Code::BracketRight => "]",
            Code::Semicolon => ";",
            Code::Backquote => "\x60",
            Code::NumpadAdd => "Num +",
            Code::NumpadSubtract => "Num -",
            Code::NumpadMultiply => "Num *",
            Code::NumpadDivide => "Num /",
            Code::NumpadDecimal => "Num .",
            Code::NumpadEnter => "Num Enter",
            Code::NumpadEqual => "Num =",
            Code::NumpadComma => "Num ,",
            Code::MediaTrackNext => "Следующий трек",
            Code::MediaTrackPrevious => "Предыдущий трек",
            Code::MediaPlayPause => "Пуск/пауза",
            Code::MediaStop => "Стоп",
            Code::AudioVolumeDown => "Тише",
            Code::AudioVolumeUp => "Громче",
            Code::AudioVolumeMute => "Без звука",
            _ if name.starts_with("Numpad") => {
                let label = format!("Num {}", &name[6..]);
                keys.push(&label);
                return keys.join(if mac && symbols { "" } else { " + " });
            }
            _ => name
                .strip_prefix("Key")
                .or_else(|| name.strip_prefix("Digit"))
                .unwrap_or(&name),
        };
        keys.push(label);
    }
    keys.join(if mac && symbols { "" } else { " + " })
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
        assert_eq!(
            shortcut_label(settings.gif.parse().unwrap()),
            "Ctrl + Alt + G"
        );
    }

    #[cfg(windows)]
    #[test]
    fn picker_default_respects_legacy_and_external_registrations() {
        let legacy: Settings = serde_json::from_str(
            r#"{"directory":"C:/Shots","area":"Ctrl+Alt+C","full":"Ctrl+Alt+F9","gif":"Ctrl+Alt+F8","video":"Ctrl+Alt+F7"}"#,
        ).unwrap();
        let picker = legacy.picker.parse().unwrap();
        assert_eq!(shortcut_label(picker), "Ctrl + Alt + C");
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
    fn physical_keys_have_layout_independent_names_on_both_platforms() {
        for (binding, windows, mac) in [
            ("Control+Alt+KeyR", "Ctrl + Alt + R", "⌃⌥R"),
            ("Shift+Digit9", "Shift + 9", "⇧9"),
            ("Control+Numpad9", "Ctrl + Num 9", "⌃Num 9"),
            ("Alt+ArrowLeft", "Alt + ←", "⌥←"),
            ("Shift+Space", "Shift + Пробел", "⇧Пробел"),
            ("Shift+F8", "Shift + F8", "⇧F8"),
        ] {
            let key: HotKey = binding.parse().unwrap();
            assert_eq!(format_chord(key.mods, Some(key.key), false, true), windows);
            assert_eq!(format_chord(key.mods, Some(key.key), true, true), mac);
        }
        let key: HotKey = "Super+Shift+KeyR".parse().unwrap();
        assert_eq!(format_chord(key.mods, Some(key.key), true, true), "⇧⌘R");
        assert_eq!(
            format_chord(key.mods, Some(key.key), true, false),
            "Shift + Cmd + R"
        );
        assert_eq!(
            format_chord(key.mods, Some(Code::ArrowLeft), true, false),
            "Shift + Cmd + Влево"
        );
        assert_eq!(format_chord(key.mods, None, true, true), "⇧⌘");
        assert_eq!(format_chord(Modifiers::empty(), None, true, true), "");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_gif_conflict_with_another_app_leaves_menu_and_other_keys_intact() {
        let mut profile = Settings::default();
        let registry = Registrations::default();
        let default_gif = profile.gif.parse().unwrap();
        registry.register(default_gif).unwrap();
        let mut registered = [None; SHORTCUT_COUNT];
        let gif = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.command() == Command::Gif)
            .unwrap();
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            let result =
                registry.bind(
                    &mut registered,
                    index,
                    shortcut.binding(&profile),
                    || Ok(()),
                );
            if index == gif {
                assert_eq!(
                    result.unwrap_err().downcast_ref::<BindingConflict>(),
                    Some(&BindingConflict::System)
                );
                assert_eq!(registered[index], None);
            } else {
                result.unwrap();
                assert!(registered[index].is_some());
            }
        }
        let before = registered;
        registry
            .bind(&mut registered, gif, "Command+Shift+F8", || {
                SHORTCUTS[gif].set_binding(&mut profile, "Command+Shift+F8".into());
                Ok(())
            })
            .unwrap();
        assert_eq!(shortcut_label(registered[gif].unwrap()), "⇧⌘F8");
        let rejected = registry.bind(&mut registered, gif, &Settings::default().gif, || {
            panic!("must not save on conflict")
        });
        assert!(rejected.is_err());
        assert_eq!(registered[gif], Some(profile.gif.parse().unwrap()));
        registry.unregister(default_gif).unwrap();
        registry
            .bind(&mut registered, gif, &Settings::default().gif, || Ok(()))
            .unwrap();
        assert_eq!(registered[gif], Some(default_gif));
        assert_eq!(registered[..gif], before[..gif]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_gif_default_is_registered_after_existing_assignments() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("settings.json");
        let folder = home.path().join("Мои снимки");
        std::fs::create_dir(&folder).unwrap();
        let original = serde_json::json!({
            "directory": folder,
            "area": "Command+Shift+F8",
            "video": "Command+Shift+G"
        })
        .to_string();
        std::fs::write(&file, &original).unwrap();
        let mut legacy = Settings::load(&file).unwrap();
        let registry = Registrations::default();
        let mut keys = [None; SHORTCUT_COUNT];
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            let result = registry.bind(&mut keys, index, shortcut.binding(&legacy), || Ok(()));
            if shortcut.command() == Command::Gif {
                assert!(result.unwrap_err().is::<BindingConflict>());
                assert_eq!(index, SHORTCUT_COUNT - 1);
                assert!(keys[index].is_none());
            } else {
                result.unwrap();
            }
        }
        assert_eq!(shortcut_label(legacy.gif.parse().unwrap()), "⇧⌘G");
        let video = legacy.video.parse::<HotKey>().unwrap();
        let area = legacy.area.parse::<HotKey>().unwrap();
        assert_eq!(command_for_id(&keys, video.id()), Some(Command::Video));
        assert_eq!(command_for_id(&keys, area.id()), Some(Command::Area));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        assert_eq!(legacy.folder().as_ref(), Some(&folder));

        let gif = SHORTCUT_COUNT - 1;
        let replacement = "Command+Shift+F9";
        registry
            .bind(&mut keys, gif, replacement, || {
                legacy.update(&file, |next| next.gif = replacement.into())
            })
            .unwrap();
        let saved = Settings::load(&file).unwrap();
        let registry = Registrations::default();
        let mut restarted = [None; SHORTCUT_COUNT];
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            registry
                .bind(&mut restarted, index, shortcut.binding(&saved), || Ok(()))
                .unwrap();
        }
        assert_eq!(keys, restarted);
        let id = replacement.parse::<HotKey>().unwrap().id();
        assert_eq!(command_for_id(&restarted, id), Some(Command::Gif));
        assert_eq!(command_for_id(&restarted, video.id()), Some(Command::Video));
        assert_eq!(command_for_id(&restarted, area.id()), Some(Command::Area));
        assert_eq!(Settings::destination(saved.directory).unwrap(), folder);
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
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
