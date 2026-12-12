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
    for (index, shortcut) in SHORTCUTS.iter().enumerate() {
        if let Err(error) = registry.bind(&mut keys, index, shortcut.binding(&settings), || Ok(()))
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
            let result = registry.bind(&mut keys, index, shortcut.binding(&settings), || Ok(()));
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
        let result = registry.bind(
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
