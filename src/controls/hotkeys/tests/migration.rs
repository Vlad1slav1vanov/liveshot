use super::*;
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
    for (index, binding) in settings.shortcut_bindings() {
        if let Err(error) = registry.bind(&mut keys, index, binding, || Ok(())) {
            errors.push((SHORTCUTS[index].command(), error));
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
        for (index, binding) in settings.shortcut_bindings() {
            let result = registry.bind(&mut keys, index, binding, || Ok(()));
            if SHORTCUTS[index].command() != Command::PickColor {
                result.unwrap();
                assert_eq!(keys[index], Some(binding.parse().unwrap()));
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
    for (index, binding) in settings.shortcut_bindings() {
        let result = registry.bind(&mut keys, index, binding, || Ok(()));
        if SHORTCUTS[index].command() == Command::Video {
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
    for (index, binding) in profile.shortcut_bindings() {
        let result = registry.bind(&mut registered, index, binding, || Ok(()));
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
    let gif = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == Command::Gif)
        .unwrap();
    for (index, binding) in legacy.shortcut_bindings() {
        let result = registry.bind(&mut keys, index, binding, || Ok(()));
        if index == gif {
            assert!(result.unwrap_err().is::<BindingConflict>());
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

    let replacement = "Command+Shift+F9";
    registry
        .bind(&mut keys, gif, replacement, || {
            legacy.update(&file, |next| next.gif = replacement.into())
        })
        .unwrap();
    let saved = Settings::load(&file).unwrap();
    let registry = Registrations::default();
    let mut restarted = [None; SHORTCUT_COUNT];
    for (index, binding) in saved.shortcut_bindings() {
        registry
            .bind(&mut restarted, index, binding, || Ok(()))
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
fn video_area_registers_only_after_assignment_and_dispatches_after_reload() {
    use crate::settings::Shortcut;

    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("settings.json");
    let new_profile = Settings::load(&file).unwrap();
    let index = SHORTCUTS
        .iter()
        .position(|&shortcut| shortcut == Shortcut::VideoArea)
        .unwrap();
    assert_eq!(new_profile.video_area, None);
    assert!(!new_profile.shortcut_bindings().any(|(i, _)| i == index));

    std::fs::write(
        &file,
        serde_json::json!({
            "directory": directory.path(),
            "area": "Ctrl+Alt+F6",
            "video": "Ctrl+Alt+F7"
        })
        .to_string(),
    )
    .unwrap();
    let mut legacy = Settings::load(&file).unwrap();
    assert_eq!(legacy.video_area, None);
    assert!(!legacy.shortcut_bindings().any(|(i, _)| i == index));
    let previous_bindings = legacy
        .shortcut_bindings()
        .map(|(i, value)| (i, value.to_owned()))
        .collect::<Vec<_>>();
    let region = "Ctrl+Alt+F8";
    legacy
        .update(&file, |next| {
            Shortcut::VideoArea.set_binding(next, region.into())
        })
        .unwrap();

    let reloaded = Settings::load(&file).unwrap();
    assert_eq!(reloaded.directory.as_deref(), Some(directory.path()));
    assert!(
        reloaded.shortcut_bindings().eq(previous_bindings
            .iter()
            .map(|(i, value)| (*i, value.as_str()))
            .chain([(index, region)]))
    );
    let registry = Registrations::default();
    let mut keys = [None; SHORTCUT_COUNT];
    for (i, binding) in reloaded.shortcut_bindings() {
        registry.bind(&mut keys, i, binding, || Ok(())).unwrap();
    }
    let region: HotKey = region.parse().unwrap();
    let video: HotKey = reloaded.video.parse().unwrap();
    assert_eq!(command_for_id(&keys, region.id()), Some(Command::VideoArea));
    assert_eq!(command_for_id(&keys, video.id()), Some(Command::Video));
}

#[test]
fn video_area_rebinding_preserves_other_shortcuts_on_conflict_and_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("settings.json");
    let mut settings = Settings {
        video_area: Some("Ctrl+Alt+F8".into()),
        ..Settings::default()
    };
    settings.write(&file).unwrap();
    let registry = Registrations::default();
    let reserved = "Ctrl+Alt+F9".parse().unwrap();
    registry.register(reserved).unwrap();
    let mut keys = [None; SHORTCUT_COUNT];
    for (i, binding) in settings.shortcut_bindings() {
        registry.bind(&mut keys, i, binding, || Ok(())).unwrap();
    }
    let before = keys;
    let index = SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.command() == Command::VideoArea)
        .unwrap();
    for (binding, conflict) in [
        (settings.video.as_str(), BindingConflict::Command),
        ("Ctrl+Alt+F9", BindingConflict::System),
    ] {
        let error = registry
            .bind(&mut keys, index, binding, || {
                panic!("conflict must not be saved")
            })
            .unwrap_err();
        assert_eq!(error.downcast_ref(), Some(&conflict));
        assert_eq!(keys, before);
        assert_eq!(Settings::load(&file).unwrap(), settings);
    }

    let replacement = "Ctrl+Alt+F10";
    registry
        .bind(&mut keys, index, replacement, || {
            settings.update(&file, |next| {
                SHORTCUTS[index].set_binding(next, replacement.into())
            })
        })
        .unwrap();
    assert_eq!(keys[index], Some(replacement.parse().unwrap()));
    assert!(!registry.0.borrow().contains(&before[index].unwrap()));
    keys[index] = before[index];
    assert_eq!(keys, before);
    assert_eq!(Settings::load(&file).unwrap(), settings);
}
