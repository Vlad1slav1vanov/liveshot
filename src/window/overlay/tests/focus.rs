use super::*;

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn snapshot_keyboard_navigation_stays_on_the_canvas_until_selection() {
    use crate::settings::ShotAction;
    use crate::window::{KeyOutcome, controls::editor_key};
    use winit::keyboard::NamedKey;

    let mut editor = sample_editor(1120, 700);
    let mut state = Interaction::default();
    let targets: Vec<_> = sample_layout(&editor, 1.).targets().collect();
    for (key, backwards) in [
        (NamedKey::Tab, false),
        (NamedKey::Tab, true),
        (NamedKey::ArrowRight, false),
        (NamedKey::ArrowDown, false),
        (NamedKey::Space, false),
    ] {
        let outcome = editor_key(&targets, &mut state, key, backwards, false);
        assert!(!matches!(outcome, KeyOutcome::Action(_)));
        assert_eq!(state.focus, None);
    }

    editor.after_selection = Some(ShotAction::Copy);
    assert!(editor.selection_key(NamedKey::Enter, Default::default()));
    assert_eq!(editor.rect, IntRect::from_xywh(0, 0, 1120, 700));
    assert_eq!(editor.after_selection, None);
    let mut dragged = sample_editor(1120, 700);
    dragged.press(Point::new(100., 70.), 6.);
    dragged.release(Point::new(780., 410.));
    let full_screen = Editor::new(Capture {
        pixels: Pixmap::new(1120, 700).unwrap(),
        display: None,
        selected: true,
    });
    for selected in [&editor, &dragged, &full_screen] {
        let targets: Vec<_> = sample_layout(selected, 1.).targets().collect();
        let mut state = Interaction::default();
        for group in [Group::Tools, Group::Modes, Group::Output] {
            editor_key(&targets, &mut state, NamedKey::Tab, false, false);
            assert!(
                targets
                    .iter()
                    .any(|t| t.enabled && t.group == Some(group) && Some(t.action) == state.focus)
            );
        }
    }
}

#[test]
fn selected_stroke_width_keeps_its_marker() {
    let mut editor = sample_editor(1024, 680);
    editor.press(Point::new(90., 100.), 6.);
    editor.release(Point::new(700., 480.));
    editor.apply(EditAction::Width);
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(1024, 680).unwrap();
    preview
        .render(&mut canvas, &mut Fonts::default(), &editor, "", 1.)
        .unwrap();
    let selected = preview
        .buttons()
        .find(|button| button.target.group == Some(Group::Popup) && button.selected)
        .unwrap();
    let r = selected.target.bounds;
    let x = center(r).x as u32;
    let bottom = r.bottom() as u32;
    assert_ne!(canvas.pixel(x, bottom - 4), canvas.pixel(x, bottom - 7));
}

#[test]
fn selected_tool_has_an_accent_background_without_a_side_marker() {
    let mut editor = editor();
    editor.press(Point::new(100., 90.), 6.);
    editor.release(Point::new(420., 300.));
    editor.apply(EditAction::Tool(Tool::Pen));
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    preview
        .render(&mut canvas, &mut Fonts::default(), &editor, "", 1.)
        .unwrap();
    let bounds = preview
        .buttons()
        .find(|button| button.target.action == Action::Edit(EditAction::Tool(Tool::Pen)))
        .unwrap()
        .target
        .bounds;
    let pixel = canvas
        .pixel((bounds.left() + 3.) as u32, (bounds.top() + 12.) as u32)
        .unwrap();
    assert_eq!((pixel.red(), pixel.green(), pixel.blue()), (43, 74, 114));
}

#[test]
fn keyboard_popovers_trap_focus_and_expose_each_width_and_hex() {
    use crate::window::{KeyOutcome, PaletteAction, controls::editor_key};
    use winit::keyboard::NamedKey;
    let mut editor = sample_editor(1024, 680);
    editor.press(Point::new(90., 100.), 6.);
    editor.release(Point::new(700., 480.));
    let mut state = Interaction::default();
    for open in [EditAction::Width, EditAction::Color] {
        editor.apply(open);
        let mut layout = sample_layout(&editor, 1.);
        let targets: Vec<_> = layout.targets().collect();
        state.keyboard_focus(Some(Action::Edit(open)));
        layout.update_controls(
            &mut state,
            &targets,
            None,
            Instant::now(),
            &mut Fonts::default(),
            &Default::default(),
        );
        let mut visited = Vec::new();
        for _ in 0..10 {
            let focus = state.focus.unwrap();
            visited.push(focus);
            assert!(
                targets
                    .iter()
                    .any(|t| t.group == Some(Group::Popup) && t.action == focus)
            );
            assert_eq!(
                editor_key(&targets, &mut state, NamedKey::Enter, false, true),
                KeyOutcome::Consumed
            );
            assert_eq!(
                editor_key(&targets, &mut state, NamedKey::Tab, false, false),
                KeyOutcome::Redraw
            );
        }
        if open == EditAction::Color {
            assert!(visited.contains(&Action::Palette(PaletteAction::Hex)));
        } else {
            for width in crate::editor::STROKE_WIDTHS {
                assert!(visited.contains(&Action::Edit(EditAction::SetWidth(width))));
            }
        }
        editor.close_palette();
    }
}

#[test]
fn focus_hover_tooltip_and_surface_restoration_match_full_paint() {
    use crate::window::controls::editor_key;
    use std::time::Duration;
    use winit::keyboard::NamedKey;

    let mut editor = editor();
    editor.press(Point::new(80., 70.), 6.);
    editor.release(Point::new(845., 460.));
    editor.apply(EditAction::Tool(Tool::Pen));
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    let mut controls = Interaction::default();
    let mut targets = Vec::new();
    let now = Instant::now();
    let pen = Action::Edit(EditAction::Tool(Tool::Pen));
    let text = Action::Edit(EditAction::Tool(Tool::Text));
    let mut render = |preview: &mut Preview,
                      targets: &mut Vec<Target>,
                      controls: &mut Interaction,
                      pointer,
                      ms| {
        let now = now + Duration::from_millis(ms);
        let mut full = Pixmap::new(canvas.width(), canvas.height()).unwrap();
        let damage = preview
            .render_with_controls(
                &mut canvas,
                &mut fonts,
                &editor,
                targets,
                FrameOptions {
                    notice: "",
                    scale: 1.5,
                    controls: &mut *controls,
                    pointer,
                    now,
                },
            )
            .unwrap();
        assert!(
            Preview::default()
                .render_with_controls(
                    &mut full,
                    &mut fonts,
                    &editor,
                    &mut Vec::new(),
                    FrameOptions {
                        notice: "",
                        scale: 1.5,
                        controls,
                        pointer,
                        now,
                    }
                )
                .unwrap()
                .full
        );
        assert_same_pixels(&canvas, &full);
        damage
    };

    assert!(render(&mut preview, &mut targets, &mut controls, None, 0).full);
    let target = |action| {
        targets
            .iter()
            .copied()
            .find(|target| target.action == action)
            .unwrap()
    };
    let (pen_target, text_target) = (target(pen), target(text));
    assert_eq!(
        editor_key(&targets, &mut controls, NamedKey::Tab, false, false),
        crate::window::KeyOutcome::Redraw
    );
    assert_eq!(
        controls.focus,
        Some(Action::Edit(EditAction::Tool(Tool::Select)))
    );
    for _ in 0..3 {
        editor_key(&targets, &mut controls, NamedKey::ArrowDown, false, false);
    }
    assert_eq!(controls.focus, Some(pen));
    assert!(!render(&mut preview, &mut targets, &mut controls, None, 1).full);
    assert_eq!(
        editor_key(&targets, &mut controls, NamedKey::ArrowDown, false, false),
        crate::window::KeyOutcome::Redraw
    );
    assert_eq!(controls.focus, Some(text));
    assert_eq!(
        editor_key(&targets, &mut controls, NamedKey::Space, false, false),
        crate::window::KeyOutcome::Action(text)
    );
    assert_eq!(
        editor_key(&targets, &mut controls, NamedKey::Space, false, true),
        crate::window::KeyOutcome::Consumed
    );
    assert!(!render(&mut preview, &mut targets, &mut controls, None, 2).full);
    let layout = preview.layout.as_ref().unwrap();
    assert!(
        layout
            .toolbar
            .buttons()
            .any(|button| button.target.action == pen && button.selected)
    );
    assert!(
        layout
            .toolbar
            .buttons()
            .any(|button| button.target.action == text && button.visual.focused)
    );
    assert!(layout.tooltip.is_some());

    controls.keyboard_focus(None);
    controls.pointer_moved(Some(pen_target), now + Duration::from_millis(10), true);
    let pen_point = center(pen_target.bounds);
    assert!(
        !render(
            &mut preview,
            &mut targets,
            &mut controls,
            Some(pen_point),
            120
        )
        .full
    );
    assert!(preview.layout.as_ref().unwrap().tooltip.is_none());

    controls.pointer_moved(Some(text_target), now + Duration::from_millis(130), true);
    let text_point = center(text_target.bounds);
    let damage = render(
        &mut preview,
        &mut targets,
        &mut controls,
        Some(text_point),
        240,
    );
    assert!(!damage.full);
    assert_eq!(damage.regions.len(), 2);
    assert!(damage.regions.contains(&pen_target.bounds.round().unwrap()));
    assert!(
        damage
            .regions
            .contains(&text_target.bounds.round().unwrap())
    );

    assert!(
        !render(
            &mut preview,
            &mut targets,
            &mut controls,
            Some(text_point),
            630
        )
        .full
    );
    assert!(preview.layout.as_ref().unwrap().tooltip.is_some());
    preview.layout = None;
    assert!(
        render(
            &mut preview,
            &mut targets,
            &mut controls,
            Some(text_point),
            631
        )
        .full
    );
    controls.canvas_active(true);
    assert!(
        !render(
            &mut preview,
            &mut targets,
            &mut controls,
            Some(text_point),
            632
        )
        .full
    );
    assert!(preview.layout.as_ref().unwrap().tooltip.is_none());
}

#[test]
fn undo_is_available_for_drafts_and_committed_marks_only() {
    let mut editor = editor();
    editor.press(Point::new(80., 70.), 6.);
    editor.release(Point::new(600., 400.));
    let window = IntRect::from_xywh(0, 0, 860, 480).unwrap();
    let view = View::fit(&editor.frame.pixels, 860, 480);
    let undo = |editor: &Editor| {
        Layout::new(editor, view, window, 1.)
            .targets()
            .find(|target| target.action == Action::Edit(EditAction::Undo))
            .unwrap()
            .enabled
    };
    assert!(!undo(&editor));
    editor.apply(EditAction::Tool(Tool::Text));
    editor.press(Point::new(125., 130.), 6.);
    editor.release(Point::new(125., 130.));
    editor.insert_text("Подпись");
    assert!(undo(&editor));
    editor.undo();
    assert!(!undo(&editor));
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(125., 130.), 6.);
    editor.release(Point::new(170., 220.));
    assert!(undo(&editor));
    editor.undo();
    assert!(!undo(&editor));
}

#[test]
fn a_pen_drag_ending_on_close_does_not_dispatch_a_button_click() {
    use crate::window::Press;

    let mut editor = editor();
    editor.press(Point::new(8., 8.), 6.);
    editor.release(Point::new(852., 472.));
    editor.apply(EditAction::Tool(Tool::Pen));
    let window = IntRect::from_xywh(0, 0, 860, 480).unwrap();
    let view = View::fit(&editor.frame.pixels, 860, 480);
    let targets: Vec<_> = Layout::new(&editor, view, window, 1.).targets().collect();
    let close = targets
        .iter()
        .find(|target| target.action == Action::Close)
        .unwrap();
    let mut state = Interaction::default();
    let start = Point::new(700., 220.);
    let end = center(close.bounds);
    assert_eq!(state.press(target_at(&targets, start)), Press::Canvas);
    editor.press(start, 6.);
    editor.motion(Point::new(720., 280.));
    assert_eq!(hit(&targets, end), Some(Action::Close));
    editor.release(end);
    assert_eq!(state.release(hit(&targets, end)), None);
    assert!(editor.has_committed_marks());
}
