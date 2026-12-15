use super::*;
#[cfg(any(windows, target_os = "macos"))]
use crate::model::AudioInput;
use std::path::Path;

#[test]
fn audio_mix_defaults_and_recovers_individual_profile_fields() {
    use crate::settings::AudioMix;
    assert_eq!(Settings::default().audio_mix(), AudioMix::default());
    let older: Settings =
        serde_json::from_str(r#"{"audio":{"microphone":true,"system":false},"directory":"Clips"}"#)
            .unwrap();
    assert_eq!(older.audio_mix(), AudioMix::default());
    assert!(older.audio.microphone && !older.audio.system);
    assert_eq!(older.directory.as_deref(), Some(Path::new("Clips")));
    for bad in ["0", "101", "15", "null", "false", "\"40\"", "60.5"] {
        let text = format!(
            r#"{{"mic_cleanup":false,"mic_volume":{},"system_volume":40,"area":"Ctrl+Alt+F8"}}"#,
            bad
        );
        let settings: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(
            settings.audio_mix(),
            AudioMix {
                cleanup: false,
                microphone: 100,
                system: 40
            }
        );
        assert_eq!(settings.area, "Ctrl+Alt+F8");
    }
    let path = tempfile::tempdir().unwrap();
    let profile = path.path().join("settings.json");
    let mut settings = older;
    settings
        .update(&profile, |s| {
            s.mic_volume = 10;
            s.mic_cleanup = false;
        })
        .unwrap();
    assert!(settings.update(path.path(), |s| s.mic_volume = 90).is_err());
    assert_eq!(settings, Settings::load(&profile).unwrap());
    assert_eq!(settings.mic_volume, 10);
}

#[test]
fn save_dialog_creates_and_uses_the_default_folder() {
    let pictures = tempfile::tempdir().unwrap();
    let default = pictures.path().join("Liveshot");
    let settings = Settings::default();

    assert_eq!(
        settings.save_dialog_folder(Some(pictures.path().into())),
        Some(default.clone())
    );
    assert!(default.is_dir());
    assert_eq!(
        settings.save_dialog_folder(Some(pictures.path().into())),
        Some(default)
    );
}

#[test]
fn save_dialog_prefers_the_configured_folder() {
    let pictures = tempfile::tempdir().unwrap();
    let configured = tempfile::tempdir().unwrap();
    let settings = Settings {
        directory: Some(configured.path().into()),
        ..Default::default()
    };

    assert_eq!(
        settings.save_dialog_folder(Some(pictures.path().into())),
        Some(configured.path().into())
    );
    assert!(!pictures.path().join("Liveshot").exists());
}

#[test]
fn save_dialog_does_not_recreate_a_missing_configured_folder() {
    let pictures = tempfile::tempdir().unwrap();
    let configured = pictures.path().join("Custom");
    let settings = Settings {
        directory: Some(configured.clone()),
        ..Default::default()
    };

    assert_eq!(
        settings.save_dialog_folder(Some(pictures.path().into())),
        Some(pictures.path().into())
    );
    assert!(!configured.exists());
    assert!(!pictures.path().join("Liveshot").exists());
}

#[test]
fn save_dialog_uses_pictures_if_the_default_folder_cannot_be_created() {
    let pictures = tempfile::tempdir().unwrap();
    std::fs::write(pictures.path().join("Liveshot"), b"Existing file").unwrap();

    assert_eq!(
        Settings::default().save_dialog_folder(Some(pictures.path().into())),
        Some(pictures.path().into())
    );
}

#[test]
fn save_dialog_leaves_the_folder_to_the_system_if_pictures_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let pictures = dir.path().join("Pictures");
    std::fs::write(&pictures, b"Existing file").unwrap();
    let settings = Settings::default();

    assert_eq!(settings.save_dialog_folder(Some(pictures)), None);
    assert_eq!(settings.save_dialog_folder(None), None);
}

#[test]
fn new_preferences_are_independent_and_applied_only_after_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let defaults = Settings::load(&file).unwrap();
    assert_eq!(defaults.area_action, ShotAction::Edit);
    assert_eq!(defaults.full_action, ShotAction::Save);
    assert_eq!(defaults.countdown, 0);
    assert_eq!(defaults.theme, Theme::System);
    assert!(!defaults.highlight_cursor && !defaults.show_clicks);
    assert!(
        defaults.notifications
            && defaults.show_timer
            && defaults.show_border
            && defaults.show_cursor
    );
    for area in ["Command+Shift+KeyK", "Ctrl+Alt+F9"] {
        let old = serde_json::json!({
            "area": area, "directory":"Снимки и видео",
            "audio":{"system":false, "microphone":true},
            "area_action":"send","full_action":"copy","theme":"custom",
            "notifications":false, "countdown":10, "show_timer":"maybe"
        });
        std::fs::write(&file, old.to_string()).unwrap();
        let mut profile = Settings::load(&file).unwrap();
        assert!(!profile.highlight_cursor && !profile.show_clicks);
        assert_eq!(profile.area, area);
        assert_eq!(
            profile.directory.as_deref(),
            Some(Path::new("Снимки и видео"))
        );
        assert!(!profile.audio.system && profile.audio.microphone);
        assert_eq!(profile.area_action, ShotAction::Edit);
        assert_eq!(profile.full_action, ShotAction::Copy);
        assert!(!profile.notifications && profile.show_timer);
        assert_eq!(profile.theme, Theme::System);
        assert_eq!(profile.countdown, 0);
        profile
            .update(&file, |next| {
                next.area_action = ShotAction::Save;
                next.theme = Theme::Dark;
                next.countdown = 5;
                next.show_cursor = false;
                next.show_border = false;
            })
            .unwrap();
        assert!(
            profile
                .update(dir.path(), |next| next.theme = Theme::Light)
                .is_err()
        );
        assert_eq!(profile.theme, Theme::Dark);
        assert_eq!(profile, Settings::load(&file).unwrap());
    }
}

#[test]
fn malformed_or_absent_effects_fall_back_independently() {
    for (fields, expected) in [
        (r#""highlight_cursor":true"#, (true, false)),
        (r#""show_clicks":true"#, (false, true)),
        (r#""highlight_cursor":true,"show_clicks":1"#, (true, false)),
        (
            r#""show_clicks":true,"highlight_cursor":"yes""#,
            (false, true),
        ),
        (
            r#""show_clicks":null,"highlight_cursor":[]"#,
            (false, false),
        ),
    ] {
        let json = format!(
            r#"{{"area":"F8","directory":"Clips","show_cursor":false,"audio":{{"system":false,"microphone":true}},{fields}}}"#
        );
        let profile: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!((profile.highlight_cursor, profile.show_clicks), expected);
        assert!(!profile.show_cursor && !profile.audio.system && profile.audio.microphone);
        assert_eq!(profile.area, "F8");
        assert_eq!(profile.directory.as_deref(), Some(Path::new("Clips")));
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn recording_effect_changes_are_independent_and_atomic() {
    use ProfileChange::{HighlightCursor, ShowClicks};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let mut profile = Settings {
        area: "F8".into(),
        directory: Some(dir.path().into()),
        show_cursor: false,
        audio: AudioSources {
            system: false,
            microphone: true,
        },
        ..Default::default()
    };
    let mut expected = profile.clone();
    for (change, effects) in [
        (HighlightCursor, (true, false)),
        (ShowClicks, (true, true)),
        (HighlightCursor, (false, true)),
        (ShowClicks, (false, false)),
    ] {
        profile.update(&file, |next| change.apply(next)).unwrap();
        (expected.highlight_cursor, expected.show_clicks) = effects;
        assert_eq!(Settings::load(&file).unwrap(), expected);
        assert!(
            profile
                .update(dir.path(), |next| change.apply(next))
                .is_err()
        );
        assert_eq!(profile, expected);
    }
}

#[test]
fn legacy_profile_and_each_recording_mix_survive_reload() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(
        &file,
        r#"{"directory":"C:/Clips","area":"Ctrl+Alt+F8","full":"Ctrl+Alt+F9"}"#,
    )
    .unwrap();
    let mut settings = Settings::load(&file).unwrap();
    assert_eq!(settings.directory.as_deref(), Some(Path::new("C:/Clips")));
    assert_eq!(
        (&*settings.area, &*settings.full),
        ("Ctrl+Alt+F8", "Ctrl+Alt+F9")
    );
    assert_eq!(
        settings.video,
        if cfg!(target_os = "macos") {
            "Command+Shift+KeyR"
        } else {
            "Control+Alt+KeyR"
        }
    );
    assert_eq!(
        settings.audio,
        AudioSources {
            microphone: false,
            system: true
        }
    );

    for microphone in [false, true] {
        for system in [false, true] {
            settings.audio = AudioSources { microphone, system };
            settings.write(&file).unwrap();
            assert_eq!(Settings::load(&file).unwrap().audio, settings.audio);
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn failed_audio_preference_write_restores_both_sources_and_running_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut profile = Settings::default();
    let running = profile.audio;
    profile
        .update(&path, |s| {
            ProfileChange::Audio(AudioInput::Microphone).apply(s)
        })
        .unwrap();
    assert!(Settings::load(&path).unwrap().audio.microphone);
    assert!(
        profile
            .update(dir.path(), |s| ProfileChange::Audio(AudioInput::System)
                .apply(s))
            .is_err()
    );
    assert_eq!(profile.audio, Settings::load(&path).unwrap().audio);
    assert!(profile.audio.system && profile.audio.microphone);
    assert_eq!(running, AudioSources::default());
}
