use super::*;
use tiny_skia::Transform;
use winit::keyboard::Key;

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
fn palette_synchronizes_gradient_presets_and_hex_without_changing_previous_marks() {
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
    assert_eq!(editor.history.marks[0].rgb, PALETTE[0]);
    assert_eq!(editor.history.marks[1].rgb, [45, 127, 249]);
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
