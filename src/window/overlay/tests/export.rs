use super::*;

#[test]
fn caption_and_hex_controls_use_the_pointer_to_place_the_caret() {
    use crate::window::Press;

    let mut editor = editor();
    let (w, h) = (860, 480);
    let window = IntRect::from_xywh(0, 0, w, h).unwrap();
    let view = View::fit(&editor.frame.pixels, w, h);
    let mut fonts = Fonts::default();
    let mut state = Interaction::default();
    editor.press(Point::new(60., 70.), 6.);
    editor.release(Point::new(550., 380.));
    editor.apply(EditAction::Tool(Tool::Text));
    let point = Point::new(100., 130.);
    editor.press(point, 6.);
    editor.release(point);
    editor.insert_text("Подпись");
    let caption = Layout::new(&editor, view, window, 1.);
    let field = caption.text.as_ref().unwrap();
    let start = Point::new(field.bounds.left(), center(field.bounds).y);
    let targets: Vec<_> = caption.targets().collect();
    assert_eq!(
        state.press(target_at(&targets, start)),
        Press::Position(Action::TextField)
    );
    editor.place_text_caret(field.index_at(start.x, &mut fonts));
    editor.insert_text("Новая ");
    assert_eq!(editor.text_field().unwrap().1, "Новая Подпись");

    editor.apply(EditAction::Color);
    editor.focus_hex(0);
    let color = Layout::new(&editor, view, window, 1.);
    let field = &color.palette.as_ref().unwrap().hex;
    let start = Point::new(field.bounds.left(), center(field.bounds).y);
    let targets: Vec<_> = color.targets().collect();
    assert_eq!(
        state.press(target_at(&targets, start)),
        Press::Position(Action::Palette(crate::window::PaletteAction::Hex))
    );
    editor.focus_hex(field.index_at(start.x, &mut fonts));
    assert_eq!(editor.palette.as_ref().unwrap().edit.unwrap().caret(), 0);
}

#[test]
fn toolbar_and_tooltip_inside_selection_do_not_change_exported_pixels() {
    let mut editor = editor();
    editor.press(Point::new(8., 8.), 6.);
    editor.release(Point::new(852., 472.));
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    let mut controls = Interaction::default();
    controls.keyboard_focus(Some(Action::Save));
    preview
        .render_with_controls(
            &mut canvas,
            &mut fonts,
            &editor,
            &mut Vec::new(),
            FrameOptions {
                notice: "",
                scale: 1.5,
                controls: &mut controls,
                pointer: None,
                now: Instant::now(),
            },
        )
        .unwrap();
    let layout = preview.layout.as_ref().unwrap();
    let selection = layout.selection.unwrap();
    let panel = layout.toolbar.panels[1].unwrap();
    let tooltip = layout.tooltip.as_ref().unwrap().bounds;
    assert_eq!(panel.intersect(&selection), Some(panel));
    #[cfg(any(windows, target_os = "macos"))]
    {
        let menu = layout.toolbar.menu.unwrap();
        assert_eq!(menu.intersect(&selection), Some(menu));
        assert!(menu.intersect(&tooltip).is_none());
    }
    assert_eq!(tooltip.intersect(&selection), Some(tooltip));

    let actual = editor.export(&mut fonts).unwrap();
    let expected = editor
        .frame
        .pixels
        .clone_rect(editor.rect.unwrap())
        .unwrap();
    assert_same_pixels(&actual, &expected);
}

#[test]
fn a_click_in_a_scrolled_caption_inserts_into_the_visible_text() {
    let mut editor = editor();
    editor.press(Point::new(8., 8.), 6.);
    editor.release(Point::new(852., 472.));
    editor.apply(EditAction::Tool(Tool::Text));
    editor.press(Point::new(100., 130.), 0.);
    editor.release(Point::new(100., 130.));
    let value = "Проверка кириллицы ".repeat(12);
    editor.insert_text(&value);
    let window = IntRect::from_xywh(0, 0, 710, 391).unwrap();
    let view = View::fit(&editor.frame.pixels, 710, 391);
    let layout = Layout::new(&editor, view, window, 1.25);
    let field = layout.text.as_ref().unwrap();
    let mut fonts = Fonts::default();
    let index = field.index_at(field.bounds.right() - 25., &mut fonts);
    assert!(index > value.len() / 2 && index < value.len());
    editor.place_text_caret(index);
    editor.insert_text("!");
    let expected = format!("{}!{}", &value[..index], &value[index..]);
    assert_eq!(editor.text_field().unwrap().1, expected);

    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(710, 391).unwrap();
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    editor.finish();
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    let mut full = editor.frame.pixels.clone();
    editor.draw_committed(&mut full, &mut fonts, tiny_skia::Transform::identity());
    assert_eq!(
        editor.export(&mut fonts).unwrap(),
        full.clone_rect(editor.rect.unwrap()).unwrap()
    );
}

#[test]
fn moving_the_crop_clips_marks_and_reveals_them_at_their_original_coordinates() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(90., 90.), 6.);
    editor.release(Point::new(320., 290.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(150., 165.), 6.);
    editor.release(Point::new(280., 165.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    let marked = canvas.pixel(249, 165).unwrap();
    assert_ne!(marked, editor.frame.pixels.pixel(249, 165).unwrap());

    editor.apply(EditAction::Tool(Tool::Select));
    editor.press(Point::new(195., 200.), 6.);
    editor.motion(Point::new(335., 200.));
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
    assert_eq!(
        canvas.pixel(249, 165),
        editor.export(&mut fonts).unwrap().pixel(19, 75)
    );
    let channels = |p: tiny_skia::PremultipliedColorU8| [p.red(), p.green(), p.blue(), p.alpha()];
    let mut expected = channels(editor.frame.pixels.pixel(159, 165).unwrap());
    shade_pixels(&mut expected);
    assert_eq!(channels(canvas.pixel(159, 165).unwrap()), expected);

    editor.motion(Point::new(430., 200.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert_ne!(canvas.pixel(249, 165).unwrap(), marked);
    editor.release(Point::new(195., 200.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert_eq!(canvas.pixel(249, 165).unwrap(), marked);
    editor.undo();
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert_eq!(canvas.pixel(249, 165), editor.frame.pixels.pixel(249, 165));
}

#[test]
fn the_caption_field_is_removed_on_commit_and_cancel() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(60., 70.), 6.);
    editor.release(Point::new(500., 380.));
    editor.apply(EditAction::Tool(Tool::Text));
    let point = Point::new(100., 130.);
    editor.press(point, 6.);
    editor.release(point);
    editor.insert_text("Снимок 42");
    editor.text_key(&Key::Named(NamedKey::ArrowLeft), ModifiersState::empty());
    editor.text_key(&Key::Named(NamedKey::Backspace), ModifiersState::empty());
    editor.insert_text("3");
    assert_eq!(editor.text_field().unwrap().1, "Снимок 32");
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    let field = preview
        .layout
        .as_ref()
        .unwrap()
        .text
        .as_ref()
        .unwrap()
        .bounds;
    let frame_pixel = (field.left() as u32, field.top() as u32);
    let field_color = canvas.pixel(frame_pixel.0, frame_pixel.1);
    editor.finish();
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert!(preview.layout.as_ref().unwrap().text.is_none());
    let exported = editor.export(&mut fonts).unwrap();
    assert_eq!(exported.pixel(65, 75), canvas.pixel(125, 145));
    assert_ne!(canvas.pixel(frame_pixel.0, frame_pixel.1), field_color);

    let at = Point::new(120., 220.);
    editor.press(at, 6.);
    editor.release(at);
    editor.insert_text("Черновик");
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    editor.cancel_draft();
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert!(preview.layout.as_ref().unwrap().text.is_none());
    assert_eq!(editor.export(&mut fonts).unwrap(), exported);
}

#[test]
fn committing_and_undoing_text_over_marks_updates_only_its_pixels() {
    for (width, height, scale, at) in [
        (860, 480, 1., Point::new(280., 170.)),
        (710, 391, 1.25, Point::new(280., 170.)),
        (860, 480, 1., Point::new(810., 450.)),
    ] {
        let mut editor = editor();
        editor.press(Point::new(8., 8.), 6.);
        editor.release(Point::new(852., 472.));
        editor.apply(EditAction::Tool(Tool::Arrow));
        editor.press(Point::new(200., 150.), 0.);
        editor.release(Point::new(580., 260.));
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(width, height).unwrap();
        let mut fonts = Fonts::default();
        compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);

        editor.apply(EditAction::Tool(Tool::Text));
        editor.press(at, 0.);
        editor.release(at);
        editor.insert_text("Йо\u{301} 42");
        compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);
        editor.finish();
        let committed = compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);
        assert!(!committed.full);
        assert!(
            committed
                .regions
                .iter()
                .all(|rect| rect.width() * rect.height() < width * height)
        );

        let mut full = editor.frame.pixels.clone();
        editor.draw_committed(&mut full, &mut fonts, tiny_skia::Transform::identity());
        assert_eq!(
            editor.export(&mut fonts).unwrap(),
            full.clone_rect(editor.rect.unwrap()).unwrap()
        );

        editor.undo();
        let undone = compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);
        assert!(!undone.full);
        assert!(
            undone
                .regions
                .iter()
                .all(|rect| rect.width() * rect.height() < width * height)
        );
        let restored = compare(&mut preview, &mut canvas, &mut fonts, &editor, scale + 0.25);
        assert!(restored.full);
    }
}

#[test]
fn undoing_a_clipped_combining_accent_at_125_percent_restores_preview_and_png() {
    let mut editor = editor();
    let mut fonts = Fonts::default();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    editor.press(Point::new(0., 0.), 0.);
    editor.release(Point::new(860., 480.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(720., 465.), 0.);
    editor.release(Point::new(859., 465.));
    let before = editor.export(&mut fonts).unwrap();
    editor.apply(EditAction::Color);
    editor.choose_preset(2);
    editor.apply(EditAction::Tool(Tool::Text));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    let at = Point::new(815., 451.);
    editor.press(at, 0.);
    editor.release(at);
    editor.insert_text("Йо\u{301} 42");
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    editor.finish();
    for committed in [true, false] {
        if !committed {
            editor.undo();
        }
        let damage = compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
        assert!(!damage.full && !damage.regions.is_empty());
        assert!(
            damage
                .regions
                .iter()
                .all(|r| r.width() * r.height() < canvas.width() * canvas.height() / 2)
        );
        let png = editor.export(&mut fonts).unwrap().encode_png().unwrap();
        let decoded = Pixmap::decode_png(&png).unwrap();
        let mut reference = editor.frame.pixels.clone();
        editor.draw_committed(&mut reference, &mut fonts, Transform::identity());
        assert_same_pixels(&decoded, &reference);
        if committed {
            assert_ne!(decoded, before);
        } else {
            assert_same_pixels(&decoded, &before);
        }
    }
}
