use super::*;
#[cfg(any(windows, target_os = "macos"))]
use crate::model::AudioInput;
use std::path::Path;

#[test]
fn new_preferences_are_independent_and_applied_only_after_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let defaults = Settings::load(&file).unwrap();
    assert_eq!(defaults.area_action, ShotAction::Edit);
    assert_eq!(defaults.full_action, ShotAction::Save);
    assert_eq!(defaults.countdown, 0);
    assert_eq!(defaults.theme, Theme::System);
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
