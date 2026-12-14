use super::export::selected_png;
use super::*;
use crate::model::Point;
use crate::storage;
use tiny_skia::Pixmap;

#[test]
fn cancellation_and_failed_automatic_save_preserve_exact_pixels_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(selected_png(None).unwrap(), None);
    let frame = capture();
    let unavailable = dir.path().join("скрытая").join("нет");
    assert!(storage::save(&unavailable, &frame.pixels).is_err());
    let plan = Plan {
        mode: CaptureMode::Snapshot,
        full: true,
        automatic: None,
    };
    let editor = plan.editor(frame);
    let image = editor
        .export(&mut crate::graphics::fonts::Fonts::default())
        .unwrap();
    assert_eq!(image.data(), editor.frame.pixels.data());
    assert!(editor.after_selection.is_none());
    let named = dir.path().join("Файл");
    let (png, replace) = selected_png(Some(named.clone())).unwrap().unwrap();
    assert!(!replace);
    storage::save_selected(&png, replace, &image).unwrap();
    assert_eq!(
        selected_png(Some(named)).unwrap().unwrap(),
        (png.clone(), false)
    );
    assert_eq!(
        selected_png(Some(png.clone())).unwrap().unwrap(),
        (png, true)
    );
    assert!(selected_png(Some(dir.path().join("Файл.jpg"))).is_err());
    let a = storage::save(dir.path(), &image).unwrap();
    let b = storage::save(dir.path(), &image).unwrap();
    assert_ne!(a, b);
    assert!(a.is_file() && b.is_file());
}

#[test]
fn drag_motion_before_mouse_up_never_swallows_or_repeats_an_automatic_action() {
    use super::super::input::release_canvas;
    for action in [ShotAction::Save, ShotAction::Copy] {
        let profile = Settings {
            area_action: action,
            ..Default::default()
        };
        let mut editor = Plan::new(Command::Area, &profile).editor(capture());
        let start = Point::new(1., 1.);
        editor.press(start, 4.);
        assert_eq!(release_canvas(&mut editor, start), None);
        editor.press(start, 4.);
        editor.motion(Point::new(303., 205.));
        assert!(editor.rect.is_some() && !editor.selection_confirmed());
        assert_eq!(
            release_canvas(&mut editor, Point::new(501., 201.)),
            Some(action)
        );
        assert_eq!(editor.rect.unwrap().width(), 500);
        editor.press(Point::new(50., 50.), 4.);
        editor.motion(Point::new(51., 51.));
        assert_eq!(release_canvas(&mut editor, Point::new(51., 51.)), None);
    }
}

fn capture() -> Capture {
    Capture {
        pixels: Pixmap::new(700, 500).unwrap(),
        display: None,
        selected: false,
    }
}

#[test]
fn one_shot_action_is_frozen_at_launch_and_never_follows_a_mode_change() {
    for action in [ShotAction::Edit, ShotAction::Save, ShotAction::Copy] {
        let mut profile = Settings {
            area_action: action,
            full_action: action,
            ..Default::default()
        };
        let area = Plan::new(Command::Area, &profile);
        let full = Plan::new(Command::Full, &profile);
        profile.area_action = ShotAction::Edit;
        profile.full_action = ShotAction::Copy;
        let expected = (action != ShotAction::Edit).then_some(action);
        let desktop = full.editor(capture());
        assert!(desktop.can_export());
        assert_eq!(desktop.rect.unwrap().width(), desktop.frame.pixels.width());
        assert_eq!(
            desktop.rect.unwrap().height(),
            desktop.frame.pixels.height()
        );
        assert_eq!(desktop.after_selection, expected);
        assert!(!desktop.frame.selected);
        let mut region = area.editor(capture());
        region.press(Point::new(2., 2.), 5.);
        region.release(Point::new(2., 2.));
        assert!(!region.can_export());
        assert_eq!(region.after_selection, expected);
        region.press(Point::new(2., 2.), 5.);
        region.motion(Point::new(602., 402.));
        assert!(!region.can_export());
        region.release(Point::new(602., 402.));
        assert!(region.can_export());
        assert_eq!(region.after_selection, expected);
        region.set_mode(CaptureMode::Video);
        region.set_mode(CaptureMode::Snapshot);
        assert!(region.after_selection.is_none());
        assert_eq!(region.rect.unwrap().width(), 600);
        profile.area_action = action;
        for (cmd, mode) in [
            (Command::AreaEdit, CaptureMode::Snapshot),
            (Command::Gif, CaptureMode::Gif),
            (Command::VideoArea, CaptureMode::Video),
        ] {
            let plan = Plan::new(cmd, &profile);
            assert_eq!(plan.mode, mode);
            assert_eq!(plan.automatic, None);
        }
    }
}

#[test]
fn video_area_opens_with_an_empty_frame_selection_and_waits_for_explicit_recording() {
    use super::super::input::release_canvas;
    let settings = Settings {
        area_action: ShotAction::Save,
        ..Settings::default()
    };
    let mut editor = Plan::new(Command::VideoArea, &settings).editor(capture());
    assert_eq!(editor.mode, CaptureMode::Video);
    assert!(editor.rect.is_none());
    assert!(!editor.can_start(CaptureMode::Video));

    editor.press(Point::new(10., 10.), 4.);
    editor.motion(Point::new(410., 310.));
    assert!(!editor.can_start(CaptureMode::Video));
    assert_eq!(release_canvas(&mut editor, Point::new(410., 310.)), None);
    assert!(editor.can_start(CaptureMode::Video));
    let bounds = editor.rect.unwrap();
    assert_eq!((bounds.width(), bounds.height()), (400, 300));
}
