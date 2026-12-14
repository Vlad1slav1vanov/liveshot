mod input;
mod marks;

#[cfg(any(windows, target_os = "macos"))]
use super::annotation::Shape;
use super::*;
use crate::{graphics::fonts::Fonts, model::Point};
use tiny_skia::Pixmap;
use winit::keyboard::{ModifiersState, NamedKey};

fn editor() -> Editor {
    let mut pixels = Pixmap::new(700, 500).unwrap();
    pixels.fill(tiny_skia::Color::WHITE);
    Editor::new(Capture {
        pixels,
        display: None,
        selected: false,
    })
}

#[test]
fn keyboard_geometry_is_in_source_pixels_and_does_not_trigger_a_quick_action() {
    let mut editor = editor();
    editor.after_selection = Some(crate::settings::ShotAction::Copy);
    let plain = ModifiersState::empty();
    assert!(editor.selection_key(NamedKey::Enter, plain));
    assert_eq!(editor.after_selection, None);
    assert_eq!(editor.rect, IntRect::from_xywh(0, 0, 700, 500));
    assert!(!editor.selection_key(NamedKey::ArrowUp, plain));
    assert!(editor.selection_key(NamedKey::ArrowLeft, ModifiersState::SHIFT));
    assert!(editor.selection_key(NamedKey::ArrowUp, ModifiersState::SHIFT));
    assert!(editor.selection_key(NamedKey::ArrowDown, ModifiersState::ALT));
    assert!(editor.selection_key(NamedKey::ArrowRight, ModifiersState::ALT));
    assert!(editor.selection_key(NamedKey::ArrowLeft, plain));
    assert!(editor.selection_key(NamedKey::ArrowDown, plain));
    assert_eq!(editor.rect, IntRect::from_xywh(0, 2, 698, 498));
    editor.press(Point::new(30., 50.), 6.);
    assert!(!editor.can_export());
    assert!(!editor.selection_key(NamedKey::ArrowRight, plain));
    editor.release(Point::new(30., 50.));
    assert!(editor.can_export());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn recording_modes_share_the_last_region_without_mutating_the_annotation_history() {
    use CaptureMode::*;
    let mut editor = editor();
    editor.after_selection = Some(crate::settings::ShotAction::Save);
    editor.set_mode(Gif);
    editor.set_mode(Snapshot);
    assert_eq!(editor.after_selection, None);
    editor.press(Point::new(20., 20.), 6.);
    editor.release(Point::new(620., 420.));
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(60., 80.), 6.);
    editor.release(Point::new(70., 90.));
    editor.apply(EditAction::Tool(Tool::Text));
    editor.press(Point::new(55., 60.), 6.);
    editor.release(Point::new(55., 60.));
    editor.insert_text("Тест");
    editor.apply(EditAction::Mode(Gif));
    assert!(!editor.can_export());
    assert!(editor.can_start(Gif));
    editor.press(Point::new(620., 420.), 6.);
    editor.motion(Point::new(621., 421.));
    assert!(!editor.can_start(Gif));
    editor.release(Point::new(621., 421.));
    editor.apply(EditAction::Mode(Video));
    assert_eq!(editor.rect, IntRect::from_xywh(20, 20, 601, 401));
    assert!(editor.can_start(Video));
    assert!(!editor.can_start(Gif));
    editor.press(Point::new(70., 80.), 6.);
    editor.release(Point::new(74., 85.));
    editor.apply(EditAction::Mode(Snapshot));
    assert_eq!(editor.rect, IntRect::from_xywh(24, 25, 601, 401));
    assert_eq!(editor.tool, Tool::Text);
    assert_eq!(editor.history.marks.len(), 2);
    assert!(matches!(&editor.history.marks[1].shape, Shape::Text(_, text) if text=="Тест"));
    editor.undo();
    assert!(
        matches!(&editor.history.marks[0].shape, Shape::Pen(stroke) if stroke.visible_points()[0] == Point::new(60., 80.))
    );
}

#[test]
fn selection_clips_resizes_and_exports_only_source_pixels() {
    let mut e = editor();
    let mut fonts = Fonts::default();

    for (a, b) in [((-8., 50.), (600., 450.)), ((600., 450.), (-8., 50.))] {
        e.rect = None;

        e.apply(EditAction::Tool(Tool::Select));
        e.press(Point::new(a.0, a.1), 4.);
        e.release(Point::new(b.0, b.1));

        let out = e.export(&mut fonts).unwrap();
        assert_eq!((out.width(), out.height()), (600, 400));
        assert!(out.data().iter().all(|c| *c == 255));
    }

    e.apply(EditAction::Tool(Tool::Select));
    e.press(Point::new(601., 451.), 4.);
    e.release(Point::new(500., 350.));
    assert_eq!(
        e.rect.unwrap(),
        IntRect::from_xywh(0, 50, 500, 300).unwrap()
    );
}

#[test]
fn moving_a_selection_clamps_its_translation_and_keeps_its_size() {
    let mut editor = editor();
    editor.press(Point::new(40., 50.), 6.);
    editor.release(Point::new(240., 150.));
    let inside = Point::new(100., 100.);
    assert_eq!(editor.cursor(inside, 6.), EditorCursor::Move);
    editor.press(inside, 6.);
    editor.motion(Point::new(200., 180.));
    editor.release(Point::new(920., 720.));
    assert_eq!(editor.rect, IntRect::from_xywh(500, 400, 200, 100));
}

#[test]
fn middle_handle_resizes_one_edge_even_with_pen_selected() {
    let mut editor = editor();
    editor.press(Point::new(40., 50.), 6.);
    editor.release(Point::new(240., 150.));
    editor.apply(EditAction::Tool(Tool::Pen));
    let handle = Point::new(240., 100.);
    assert_eq!(editor.cursor(handle, 6.), EditorCursor::EwResize);
    editor.press(handle, 6.);
    editor.release(Point::new(350., 90.));
    assert_eq!(editor.rect, IntRect::from_xywh(40, 50, 310, 100));
    assert!(!editor.has_committed_marks());
}
