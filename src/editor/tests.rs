use super::*;
use winit::keyboard::NamedKey;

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
    assert_eq!(editor.marks.len(), 2);
    assert!(matches!(&editor.marks[1].shape, Shape::Text(_, text) if text=="Тест"));
    editor.undo();
    assert!(matches!(&editor.marks[0].shape, Shape::Pen(points) if points[0]==Point::new(60.,80.)));
}

#[test]
fn text_input_revision_changes_only_when_the_field_changes() {
    let mut e = editor();
    e.rect = IntRect::from_xywh(0, 0, 700, 500);
    e.apply(EditAction::Tool(Tool::Text));
    e.press(Point::new(80., 80.), 4.);
    e.release(Point::new(80., 80.));
    e.insert_text("Я");
    let revision = e.input_revision();
    assert!(!e.text_key(&Key::Named(NamedKey::F2), ModifiersState::empty()));
    assert!(e.text_key(&Key::Named(NamedKey::End), ModifiersState::empty()));
    e.insert_text("\n\t");
    assert_eq!(e.input_revision(), revision);
    assert!(e.text_key(&Key::Named(NamedKey::ArrowLeft), ModifiersState::empty()));
    assert_ne!(e.input_revision(), revision);
    let revision = e.input_revision();
    e.insert_text("Ю");
    assert_ne!(e.input_revision(), revision);
    assert_eq!(e.text_field().unwrap().1, "ЮЯ");
}

#[test]
fn hex_input_revision_tracks_content_caret_and_validation_changes() {
    let mut e = editor();
    e.rect = IntRect::from_xywh(0, 0, 700, 500);
    e.apply(EditAction::Color);
    e.focus_hex(0);
    let revision = e.input_revision();
    assert!(e.hex_key(&Key::Named(NamedKey::F2), ModifiersState::empty(), None));
    assert_eq!(e.input_revision(), revision);
    e.insert_hex("#G");
    let revision = e.input_revision();
    e.hex_key(&Key::Named(NamedKey::Enter), ModifiersState::empty(), None);
    assert_ne!(e.input_revision(), revision);
    let revision = e.input_revision();
    e.hex_key(&Key::Named(NamedKey::Enter), ModifiersState::empty(), None);
    assert_eq!(e.input_revision(), revision);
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
    assert_eq!(editor.cursor(inside, 6.), CursorIcon::Move);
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
    assert_eq!(editor.cursor(handle, 6.), CursorIcon::EwResize);
    editor.press(handle, 6.);
    editor.release(Point::new(350., 90.));
    assert_eq!(editor.rect, IntRect::from_xywh(40, 50, 310, 100));
    assert!(!editor.has_committed_marks());
}

#[test]
fn a_tool_stays_active_for_repeated_strokes_until_clicked_again() {
    let mut editor = editor();
    editor.press(Point::new(30., 40.), 6.);
    editor.release(Point::new(230., 140.));
    let inside = Point::new(60., 80.);
    assert_eq!(editor.cursor(inside, 6.), CursorIcon::Move);
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(inside, 6.);
    editor.release(Point::new(110., 110.));
    assert_eq!(editor.tool, Tool::Arrow);
    editor.apply(EditAction::Tool(Tool::Pen));
    assert_eq!(editor.tool, Tool::Pen);
    editor.apply(EditAction::Tool(Tool::Pen));
    assert_eq!(editor.cursor(inside, 6.), CursorIcon::Move);
}

#[test]
fn palette_synchronizes_gradient_presets_and_hex_without_changing_previous_marks() {
    use winit::keyboard::NamedKey;

    let mut editor = editor();
    editor.press(Point::new(30., 40.), 6.);
    editor.release(Point::new(230., 140.));
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(60., 80.), 6.);
    editor.release(Point::new(110., 110.));
    editor.apply(EditAction::Color);

    editor.choose_gradient(Some(2. / 3.), Some((1., 1.)));
    assert_eq!(editor.palette.as_ref().unwrap().hex, "#0000FF");
    editor.choose_preset(2);
    assert_eq!(editor.palette.as_ref().unwrap().hex, "#2CC084");

    let enter = Key::Named(NamedKey::Enter);
    editor.focus_hex(0);
    editor.insert_hex("#G");
    assert!(editor.hex_key(&enter, ModifiersState::empty(), None));
    assert!(editor.palette.as_ref().unwrap().invalid);
    assert_eq!(editor.color(), PALETTE[2]);

    let select = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    editor.hex_key(&Key::Character("a".into()), select, None);
    editor.insert_hex("#2d7ff9");
    editor.hex_key(&enter, ModifiersState::empty(), None);
    assert_eq!(editor.palette.as_ref().unwrap().hex, "#2D7FF9");
    editor.close_palette();
    editor.press(Point::new(95., 100.), 6.);
    editor.release(Point::new(95., 125.));
    assert_eq!(editor.marks[0].rgb, PALETTE[0]);
    assert_eq!(editor.marks[1].rgb, [45, 127, 249]);
}

#[test]
fn corrected_cyrillic_text_matches_preview_at_export_coordinates() {
    let mut e = editor();
    let mut fonts = Fonts::default();
    e.press(Point::new(30., 40.), 4.);
    e.release(Point::new(630., 440.));

    e.apply(EditAction::Tool(Tool::Text));
    e.press(Point::new(49., 61.), 4.);

    e.insert_text("Снимок 41");
    e.text_key(
        &Key::Named(winit::keyboard::NamedKey::Backspace),
        ModifiersState::empty(),
    );
    e.insert_text("2");

    let mut preview = e.frame.pixels.clone();
    e.draw_marks(&mut preview, &mut fonts, Transform::identity());
    let reference = preview.clone_rect(e.rect.unwrap()).unwrap();

    let exported = e.export(&mut fonts).unwrap();
    let decoded = Pixmap::decode_png(&exported.encode_png().unwrap()).unwrap();
    assert_eq!(decoded, reference);
    assert!(decoded.pixels().iter().any(|p| p.green() < 200));
}

#[test]
fn shapes_and_undo_preserve_source() {
    let mut e = editor();
    let mut fonts = Fonts::default();
    e.press(Point::new(10., 10.), 4.);
    e.release(Point::new(110., 110.));
    for (tool, a, b) in [
        (Tool::Arrow, (15., 20.), (40., 20.)),
        (Tool::Box, (50., 50.), (90., 90.)),
        (Tool::Pen, (55., 95.), (85., 95.)),
    ] {
        e.apply(EditAction::Tool(tool));
        e.press(Point::new(a.0, a.1), 4.);
        e.release(Point::new(b.0, b.1));
    }

    let out = e.export(&mut fonts).unwrap();
    for (x, y) in [(29, 10), (22, 6), (40, 60), (60, 85)] {
        assert!(out.pixel(x, y).unwrap().green() < 180);
    }
    assert_eq!(out.pixel(60, 60).unwrap().green(), 255);

    e.apply(EditAction::Undo);
    e.apply(EditAction::Undo);
    assert_eq!(e.marks.len(), 1);
    assert!(e.frame.pixels.data().iter().all(|&x| x == 255));
}

#[test]
fn switching_tools_commits_the_draft_and_keeps_its_style() {
    let mut editor = editor();
    editor.press(Point::new(0., 0.), 4.);
    editor.release(Point::new(100., 100.));

    editor.apply(EditAction::Color);
    editor.choose_preset(1);
    editor.apply(EditAction::SetWidth(5));
    editor.apply(EditAction::Tool(Tool::Text));
    editor.press(Point::new(10., 10.), 4.);
    editor.insert_text("Текст");

    editor.apply(EditAction::Tool(Tool::Pen));
    editor.apply(EditAction::Color);
    editor.choose_preset(2);
    editor.apply(EditAction::SetWidth(8));

    let [caption] = editor.marks.as_slice() else {
        panic!("expected one committed caption")
    };
    assert!(matches!(&caption.shape, Shape::Text(_, text) if text == "Текст"));
    assert_eq!(caption.rgb, [255, 194, 44]);
    assert_eq!(caption.width, 5.);
    assert_eq!(editor.tool, Tool::Pen);
    assert!(!editor.typing());
}

#[test]
fn pen_keeps_intermediate_motion_and_the_release_point() {
    let mut editor = editor();
    editor.press(Point::new(15., 20.), 6.);
    editor.release(Point::new(100., 100.));
    editor.apply(EditAction::Tool(Tool::Pen));

    let start = Point::new(25., 30.);
    let middle = Point::new(40., 53.);
    let another = Point::new(95., 35.);
    let last = Point::new(100., 30.);
    editor.press(start, 6.);
    assert!(editor.motion(middle));
    assert!(!editor.motion(middle));
    assert!(editor.motion(another));
    editor.release(Point::new(108., 30.));

    let [mark] = editor.marks.as_slice() else {
        panic!("expected one stroke")
    };
    assert!(matches!(&mark.shape, Shape::Pen(points) if points == &[start, middle, another, last]));
}

#[test]
fn cancelling_a_pen_before_its_next_frame_discards_the_in_flight_gesture() {
    let mut editor = editor();
    editor.press(Point::new(15., 20.), 6.);
    editor.release(Point::new(80., 90.));
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(25., 30.), 6.);
    editor.motion(Point::new(40., 53.));
    editor.cancel_draft();
    assert!(!editor.motion(Point::new(65., 55.)));
    editor.release(Point::new(67., 54.));
    assert!(editor.marks.is_empty());
}
