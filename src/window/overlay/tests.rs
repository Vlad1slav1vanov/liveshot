use super::*;
use tiny_skia::{PixmapPaint, Transform};

#[cfg(target_os = "linux")]
mod wayland;
use crate::{
    editor::{EditAction, Tool},
    model::Capture,
    window::{Action, hit},
};

fn editor() -> Editor {
    let mut pixels = Pixmap::new(860, 480).unwrap();
    for (index, rgba) in pixels
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        rgba.copy_from_slice(&[(index % 113) as u8, (index % 53) as u8, 201, 255]);
    }
    Editor::new(Capture {
        pixels,
        display: None,
        selected: false,
    })
}

fn compare(
    preview: &mut Preview,
    canvas: &mut Pixmap,
    fonts: &mut Fonts,
    editor: &Editor,
    scale: f64,
) -> Damage {
    let damage = preview.render(canvas, fonts, editor, "", scale).unwrap();
    let mut full = Pixmap::new(canvas.width(), canvas.height()).unwrap();
    assert!(
        Preview::default()
            .render(&mut full, fonts, editor, "", scale)
            .unwrap()
            .full
    );
    assert_same_pixels(canvas, &full);
    damage
}

fn assert_same_pixels(canvas: &Pixmap, full: &Pixmap) {
    if let Some((index, (actual, expected))) = canvas
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(full.data().as_chunks::<4>().0)
        .enumerate()
        .find(|(_, (a, b))| a != b)
    {
        let w = canvas.width() as usize;
        panic!(
            "pixel ({}, {}): got {actual:?}, expected {expected:?}",
            index % w,
            index / w
        );
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn recording_actions_show_the_registered_stop_key_and_keep_the_same_selection() {
    let mut editor = sample_editor(1120, 680);
    editor.press(Point::new(124., 80.), 6.);
    editor.release(Point::new(870., 520.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(300., 330.), 6.);
    editor.release(Point::new(485., 207.));
    let mut fonts = Fonts::default();
    let mut canvas = Pixmap::new(1120, 680).unwrap();
    let mut preview = Preview {
        stop_keys: [Some("F7".into()), Some("F8".into())],
        ..Default::default()
    };
    for (mode, action, key, name) in [
        (
            CaptureMode::Gif,
            Action::StartRecording,
            "F7",
            "editor-gif.png",
        ),
        (
            CaptureMode::Video,
            Action::RecordVideo,
            "F8",
            "editor-video.png",
        ),
    ] {
        editor.apply(EditAction::Mode(mode));
        let mut state = Interaction::default();
        state.keyboard_focus(Some(action));
        preview
            .render_with_controls(
                &mut canvas,
                &mut fonts,
                &editor,
                &mut Vec::new(),
                FrameOptions {
                    notice: "",
                    scale: 1.,
                    controls: &mut state,
                    pointer: None,
                    now: Instant::now(),
                },
            )
            .unwrap();
        let layout = preview.layout.as_ref().unwrap();
        let tooltip = layout.tooltip.as_ref().unwrap();
        assert!(tooltip.text.ends_with(key));
        assert!(
            layout.toolbar.panels[1]
                .unwrap()
                .intersect(&tooltip.bounds)
                .is_none()
        );
        assert_eq!(editor.rect, IntRect::from_xywh(124, 80, 746, 440));
        if let Ok(dir) = std::env::var("LIVESHOT_EDITOR_PREVIEWS") {
            canvas
                .save_png(std::path::Path::new(&dir).join(name))
                .unwrap();
        }
    }
}

#[test]
fn loaded_size_glyphs_replace_the_initial_badge_without_reshaping_while_dragging() {
    let mut editor = sample_editor(860, 480);
    let mut preview = Preview {
        awaiting_fonts: true,
        ..Preview::default()
    };
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(150., 70.), 6.);
    editor.motion(Point::new(610., 360.));
    preview
        .render(&mut canvas, &mut fonts, &editor, "", 1.)
        .unwrap();
    assert!(preview.digits.is_none());
    assert_eq!(fonts.shaping_count, 0);
    preview.awaiting_fonts = false;
    let damage = compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert!(!damage.full);
    assert_eq!(damage.regions.len(), 1);
    let baseline = fonts.shaping_count;
    editor.motion(Point::new(629., 461.));
    preview
        .render(&mut canvas, &mut fonts, &editor, "", 1.)
        .unwrap();
    assert_eq!(fonts.shaping_count, baseline);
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
fn icon_blending_matches_full_paint_when_clipped_at_each_edge() {
    let mut icon = Pixmap::new(20, 20).unwrap();
    for (index, rgba) in icon
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let alpha = (index % 256) as u8;
        rgba.copy_from_slice(&[alpha, alpha / 2, alpha / 3, alpha]);
    }
    let mut base = Pixmap::new(32, 32).unwrap();
    base.fill(Color::from_rgba8(32, 38, 48, 255));
    let mut expected = base.clone();
    expected.draw_pixmap(
        8,
        8,
        icon.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    for bounds in [
        IntRect::from_xywh(0, 0, 32, 32).unwrap(),
        IntRect::from_xywh(0, 20, 32, 12).unwrap(),
        IntRect::from_xywh(20, 0, 12, 32).unwrap(),
        IntRect::from_xywh(0, 0, 20, 32).unwrap(),
        IntRect::from_xywh(0, 0, 32, 20).unwrap(),
    ] {
        let mut actual = base.clone_rect(bounds).unwrap();
        Patch {
            pixels: actual.as_mut(),
            bounds,
        }
        .icon(&icon, (8, 8));
        assert_same_pixels(&actual, &expected.clone_rect(bounds).unwrap());
    }
}

#[test]
fn selection_patches_match_full_paint_in_both_directions_and_when_resized() {
    for (w, h, scale) in [(860, 480, 1.), (710, 391, 1.25)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut fonts = Fonts::default();
        for (start, path) in [
            (
                Point::new(121., 100.),
                [
                    Point::new(360., 230.),
                    Point::new(402., 350.),
                    Point::new(370., 470.),
                ],
            ),
            (
                Point::new(610., 330.),
                [
                    Point::new(410., 280.),
                    Point::new(191., 211.),
                    Point::new(39., 121.),
                ],
            ),
        ] {
            editor.apply(EditAction::Tool(Tool::Select));
            editor.press(start, 6.);
            for point in path {
                editor.motion(point);
                let damage = compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);
                assert!(!damage.regions.is_empty() || damage.full);
            }
            editor.release(path[2]);
            compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);

            editor.apply(EditAction::Tool(Tool::Select));
            editor.press(path[2], 6.);
            let moved = Point::new(path[2].x - 11., path[2].y - 21.);
            editor.motion(moved);
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
            editor.release(moved);
        }
    }
}

#[test]
fn the_first_selection_reuses_the_dimmed_frame() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    assert!(compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);

    editor.press(Point::new(110., 50.), 0.);
    editor.motion(Point::new(115., 60.));
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
}

#[test]
fn size_badge_uses_source_pixels_and_stays_visible_at_the_top_edge() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(710, 391).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(100., 0.), 6.);
    editor.motion(Point::new(600., 200.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.5);
    let layout = preview.layout.as_ref().unwrap();
    let size = layout.size.as_ref().unwrap();
    assert_eq!(size.text, "500 × 200");
    assert!(layout.window.to_rect().intersect(&size.bounds) == Some(size.bounds));
    assert!(layout.handles.iter().all(Option::is_some));
    editor.release(Point::new(600., 200.));
    editor.press(Point::new(180., 50.), 6.);
    editor.motion(Point::new(190., 60.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.5);
}

#[test]
fn toolbar_hits_follow_the_toolbar_to_the_other_side_of_the_selection() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(100., 100.), 6.);
    editor.motion(Point::new(530., 320.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert_eq!(preview.buttons().count(), 0);
    editor.release(Point::new(530., 320.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    let before = preview
        .buttons()
        .find(|button| button.target.action == Action::Save)
        .unwrap()
        .target
        .bounds;
    let tools: Vec<_> = preview
        .buttons()
        .filter(|b| b.target.group == Some(Group::Tools))
        .collect();
    assert!(tools.iter().all(|b| b.target.bounds.left() > 530.));
    assert!(
        tools
            .windows(2)
            .all(|pair| pair[0].target.bounds.bottom() < pair[1].target.bounds.top())
    );

    editor.press(Point::new(530., 320.), 6.);
    editor.motion(Point::new(530., 470.));
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
    assert!(
        preview
            .buttons()
            .any(|button| button.target.action == Action::Save && !button.target.enabled)
    );
    editor.release(Point::new(530., 470.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    let after = preview
        .buttons()
        .find(|button| button.target.action == Action::Save)
        .unwrap()
        .target
        .bounds;
    let hits: Vec<_> = preview.buttons().map(|button| button.target).collect();
    assert!(after.bottom() < 100. && before.top() > 320.);
    assert_eq!(
        hit(&hits, Point::new(before.left() + 1., before.top() + 1.)),
        None
    );
    assert_eq!(
        hit(&hits, Point::new(after.left() + 1., after.top() + 1.)),
        Some(Action::Save)
    );
}

#[test]
fn panels_fit_near_the_corner_and_the_gap_blocks_the_canvas() {
    for scale in [1., 1.5] {
        let mut editor = editor();
        editor.press(Point::new(120., 60.), 6.);
        editor.release(Point::new(850., 470.));
        let window = IntRect::from_xywh(0, 0, 860, 480).unwrap();
        let view = View::fit(&editor.frame.pixels, 860, 480);
        let layout = Layout::new(&editor, view, window, scale);
        let targets: Vec<_> = layout.targets().collect();
        let selection = layout.selection.unwrap();
        let [tools, output] = layout.toolbar.panels.map(Option::unwrap);
        assert!(tools.right() < selection.right());
        assert!(output.bottom() < selection.bottom());
        assert!(tools.intersect(&output).is_none());
        for rect in [tools, output] {
            assert_eq!(window.to_rect().intersect(&rect), Some(rect));
        }
        let button = |action| {
            targets
                .iter()
                .find(|target| target.action == action)
                .unwrap()
                .bounds
        };
        let pen = button(Action::Edit(EditAction::Tool(Tool::Pen)));
        assert_eq!(
            hit(&targets, center(pen)),
            Some(Action::Edit(EditAction::Tool(Tool::Pen)))
        );
        assert_eq!(
            hit(&targets, center(button(Action::Save))),
            Some(Action::Save)
        );
        let text = button(Action::Edit(EditAction::Tool(Tool::Text)));
        let swatch = button(Action::Edit(EditAction::Color));
        let gap = Point::new(center(text).x, (text.bottom() + swatch.top()) / 2.);
        assert_eq!(hit(&targets, gap), Some(Action::PanelBackground));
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
    controls.keyboard_focus(Some(pen));
    assert!(!render(&mut preview, &mut targets, &mut controls, None, 1).full);
    assert_eq!(
        editor_key(&targets, &mut controls, NamedKey::ArrowDown, false, false),
        crate::window::KeyOutcome::Redraw
    );
    assert_eq!(controls.focus, Some(text));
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

fn center(rect: Rect) -> Point {
    Point::new(
        (rect.left() + rect.right()) / 2.,
        (rect.top() + rect.bottom()) / 2.,
    )
}

#[test]
fn draft_patches_match_full_paint_when_drawing_and_cancelling() {
    for (w, h, scale) in [(860, 480, 1.), (710, 391, 1.25)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(45., 32.), 6.);
        editor.release(Point::new(776., 438.));
        editor.apply(EditAction::Tool(Tool::Arrow));
        editor.press(Point::new(125., 130.), 6.);
        editor.release(Point::new(225., 195.));
        editor.apply(EditAction::Tool(Tool::Select));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, scale);

        for tool in [Tool::Arrow, Tool::Box, Tool::Pen] {
            editor.apply(EditAction::Tool(tool));
            editor.press(Point::new(185.1, 200.6), 6.);
            editor.motion(Point::new(265.2, 178.6));
            editor.motion(Point::new(276.6, 244.1));
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);

            assert!(editor.motion(Point::new(920., 178.)));
            assert!(!editor.motion(Point::new(930., 178.)));
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);

            editor.cancel_draft();
            assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, scale).full);
        }
    }
}

#[test]
fn release_updates_the_changed_mark_over_committed_annotations() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(45., 32.), 6.);
    editor.release(Point::new(776., 438.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    for (a, b) in [
        (Point::new(130., 190.), Point::new(190., 240.)),
        (Point::new(245., 330.), Point::new(420., 160.)),
    ] {
        editor.press(a, 6.);
        editor.release(b);
    }
    editor.apply(EditAction::Tool(Tool::Select));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);

    for tool in [Tool::Arrow, Tool::Box, Tool::Pen] {
        editor.apply(EditAction::Tool(tool));
        editor.press(Point::new(150., 140.), 6.);
        editor.motion(Point::new(160., 210.));
        editor.motion(Point::new(270., 240.));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        editor.release(Point::new(289., 177.));
        assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
        editor.undo();
        assert!(compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
    }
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
fn palette_targets_follow_the_visible_picker_and_close_without_leaving_pixels() {
    use crate::window::PaletteAction;

    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(140., 70.), 6.);
    editor.release(Point::new(720., 380.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    editor.apply(EditAction::Color);
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    let palette = preview.layout.as_ref().unwrap().palette.as_ref().unwrap();
    let hits: Vec<_> = palette.hits().collect();
    let action = Action::Palette(PaletteAction::Hex);
    let hex = hits
        .iter()
        .find(|target| target.action == action)
        .unwrap()
        .bounds;
    assert_eq!(
        hit(&hits, Point::new(hex.left() + 2., hex.top() + 2.)),
        Some(action)
    );
    editor.choose_gradient(None, Some((0.3, 0.6)));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    editor.close_palette();
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25).full);
}

#[test]
fn pen_preview_matches_full_rasterization_at_crossings_and_joins() {
    for (width, height) in [(860, 480), (710, 391)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(width, height).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(25., 20.), 6.);
        editor.release(Point::new(830., 460.));
        editor.apply(EditAction::Tool(Tool::Pen));
        editor.apply(EditAction::SetWidth(5));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);

        editor.press(Point::new(388.4, 223.1), 0.);
        for i in 1..=192 {
            let t = i as f32 * 0.09;
            editor.motion(Point::new(
                388.4 + (t * 2.).sin() * 260.,
                223.1 + (t * 3.).sin() * 170.,
            ));
            if i % 4 == 0 {
                assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25).full);
            }
        }
        editor.release(Point::new(375.3, 140.1));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.25);
    }
}

#[test]
fn selection_tint_matches_tiny_skia_source_over() {
    let mut optimized = Pixmap::new(256, 256).unwrap();
    for (i, pixel) in optimized
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let alpha = (i / 256) as u8;
        let red = (i % 256) as u8;
        pixel.copy_from_slice(&[red.min(alpha), alpha - red.min(alpha), alpha, alpha]);
    }
    let mut reference = optimized.clone();
    fill_rect(
        &mut reference.as_mut(),
        Rect::from_xywh(0., 0., 256., 256.).unwrap(),
        Color::from_rgba8(12, 16, 22, 128),
    );
    shade_pixels(optimized.data_mut());
    assert_eq!(optimized, reference);
}

fn sample_editor(w: u32, h: u32) -> Editor {
    let mut pixels = Pixmap::new(w, h).unwrap();
    for (i, pixel) in pixels
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = (i % w as usize) as f32 / w as f32;
        let y = (i / w as usize) as f32 / h as f32;
        pixel.copy_from_slice(&[
            (98. + 127. * x) as u8,
            (129. + 91. * y) as u8,
            (237. - 90. * x) as u8,
            255,
        ]);
    }
    Editor::new(Capture {
        pixels,
        display: None,
        selected: false,
    })
}

fn sample_layout(editor: &Editor, scale: f32) -> Layout {
    let pixels = &editor.frame.pixels;
    let (w, h) = (pixels.width(), pixels.height());
    Layout::new(
        editor,
        View::fit(pixels, w, h),
        IntRect::from_xywh(0, 0, w, h).unwrap(),
        scale,
    )
}

#[test]
fn failed_automatic_action_leaves_a_readable_notice_and_a_reachable_retry() {
    let message = "Не удалось скопировать снимок. Буфер обмена занят.";
    let mut fonts = Fonts::default();
    for (w, h, scale) in [(1920, 1080, 1.), (960, 540, 1.5), (1280, 720, 2.)] {
        let mut editor = sample_editor(w, h);
        editor.press(Point::new(scale, scale), 6. * scale);
        editor.release(Point::new(501. * scale, h as f32 - 62. * scale));
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut controls = Interaction::default();
        controls.keyboard_focus(Some(Action::Save));
        let mut targets = Vec::new();
        let mut render = |preview: &mut Preview, canvas: &mut Pixmap, text: &str| {
            preview
                .render_with_controls(
                    canvas,
                    &mut fonts,
                    &editor,
                    &mut targets,
                    FrameOptions {
                        notice: text,
                        scale: scale.into(),
                        controls: &mut controls,
                        pointer: None,
                        now: Instant::now(),
                    },
                )
                .unwrap()
        };
        render(&mut preview, &mut canvas, "");
        let before = canvas.clone();
        assert!(!render(&mut preview, &mut canvas, message).full);
        let layout = preview.layout.as_ref().unwrap();
        let notice = layout.notice.as_ref().unwrap();
        let bounds = notice.bounds;
        assert_eq!(notice.text.replace('\n', ""), message);
        assert_eq!(layout.window.to_rect().intersect(&bounds), Some(bounds));
        assert!(
            layout
                .toolbar
                .panels
                .iter()
                .flatten()
                .all(|r| r.intersect(&bounds).is_none())
        );
        assert!(
            layout
                .tooltip
                .as_ref()
                .unwrap()
                .bounds
                .intersect(&bounds)
                .is_none()
        );
        assert!(
            layout
                .handles
                .iter()
                .flatten()
                .all(|r| r.intersect(&bounds).is_none())
        );
        let save = layout.targets().find(|t| t.action == Action::Save).unwrap();
        assert!(save.enabled);
        assert_eq!(
            hit(&layout.targets().collect::<Vec<_>>(), center(bounds)),
            Some(Action::PanelBackground)
        );
        assert_ne!(before, canvas);
        let mut full = Pixmap::new(w, h).unwrap();
        render(&mut Preview::default(), &mut full, message);
        assert_same_pixels(&canvas, &full);
        render(&mut preview, &mut canvas, "");
        assert_same_pixels(&before, &canvas);
    }
}

#[test]
fn palette_and_size_badge_leave_output_actions_accessible() {
    let mut editor = sample_editor(1920, 1080);
    editor.press(Point::new(100., 100.), 6.);
    editor.release(Point::new(700., 600.));
    editor.apply(EditAction::Color);
    let layout = sample_layout(&editor, 1.);
    let palette = layout.palette.as_ref().unwrap();
    let output = layout.toolbar.panels[1].unwrap();
    assert!(palette.bounds.intersect(&output).is_none());
    let targets: Vec<_> = layout.targets().collect();
    let save = targets.iter().find(|t| t.action == Action::Save).unwrap();
    assert_eq!(hit(&targets, center(save.bounds)), Some(Action::Save));
    editor.close_palette();
    editor.press(Point::new(1400., 550.), 6.);
    editor.release(Point::new(1500., 1050.));
    let mut layout = sample_layout(&editor, 1.);
    let mut state = Interaction::default();
    state.keyboard_focus(Some(Action::Save));
    layout.update_controls(
        &mut state,
        &layout.targets().collect::<Vec<_>>(),
        None,
        Instant::now(),
        &mut Fonts::default(),
        &Default::default(),
    );
    let badge = layout.size.unwrap();
    assert_eq!(badge.text, "100 × 500");
    let tooltip = layout.tooltip.unwrap().bounds;
    assert!(badge.bounds.intersect(&tooltip).is_none());
    for r in layout.toolbar.panels.into_iter().flatten() {
        assert!(badge.bounds.intersect(&r).is_none());
        assert!(tooltip.intersect(&r).is_none());
    }
}

#[test]
fn dragging_a_selection_keeps_panels_on_their_original_sides_while_space_remains() {
    let mut editor = sample_editor(1120, 700);
    editor.press(Point::new(700., 200.), 6.);
    editor.release(Point::new(1100., 680.));
    editor.press(Point::new(900., 440.), 6.);
    for delta in [0., 30., 80., 100.] {
        editor.motion(Point::new(900. - delta, 440. - delta));
        let layout = sample_layout(&editor, 1.);
        assert!(layout.toolbar.panels[0].unwrap().right() < 700. - delta);
        assert!(layout.toolbar.panels[1].unwrap().bottom() < 200. - delta);
    }
}

#[test]
fn compact_layout_keeps_buttons_and_resize_handles_usable_at_every_corner() {
    for scale in [1., 1.25, 1.5, 2.] {
        let (w, h) = ((640. * scale) as u32, (360. * scale) as u32);
        for (x, y, width, height) in [
            (0., 0., 24., 24.),
            (616., 0., 24., 24.),
            (616., 336., 24., 24.),
            (0., 336., 24., 24.),
            (1., 1., 638., 358.),
            (120., 60., 390., 100.),
        ] {
            let mut editor = sample_editor(w, h);
            editor.press(Point::new(x * scale, y * scale), 6. * scale);
            editor.release(Point::new((x + width) * scale, (y + height) * scale));
            for action in [
                EditAction::Tool(Tool::Select),
                EditAction::Color,
                EditAction::Width,
            ] {
                editor.apply(action);
                let layout = sample_layout(&editor, scale);
                let targets: Vec<_> = layout.targets().collect();
                let mut boxes: Vec<_> = layout
                    .toolbar
                    .panels
                    .into_iter()
                    .map(Option::unwrap)
                    .collect();
                if action == EditAction::Color {
                    boxes.push(layout.palette.as_ref().unwrap().bounds);
                }
                if action == EditAction::Width {
                    boxes.push(layout.toolbar.popup.unwrap());
                }
                boxes.push(layout.size.as_ref().unwrap().bounds);
                for (i, r) in boxes.iter().enumerate() {
                    assert_eq!(layout.window.to_rect().intersect(r), Some(*r));
                    assert!(
                        boxes
                            .iter()
                            .skip(i + 1)
                            .all(|other| r.intersect(other).is_none()),
                        "overlap {boxes:?} at {scale}"
                    );
                    assert!(
                        layout
                            .handles
                            .iter()
                            .flatten()
                            .all(|other| r.intersect(other).is_none()),
                        "handle blocked {r:?} by {boxes:?} at {scale}"
                    );
                }
                for button in layout.toolbar.buttons() {
                    let r = button.target.bounds;
                    assert!(r.width() >= 32. * scale && r.height() >= 32. * scale);
                    if button.target.enabled {
                        assert_eq!(hit(&targets, center(r)), Some(button.target.action));
                    }
                }
            }
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn direct_and_local_entries_reuse_the_same_controls_and_hide_annotations_in_recordings() {
    use crate::model::Command;
    for (mode, start) in [
        (CaptureMode::Gif, Action::StartRecording),
        (CaptureMode::Video, Action::RecordVideo),
    ] {
        let mut editor = sample_editor(1000, 700);
        editor.set_mode(mode);
        assert!(
            sample_layout(&editor, 1.)
                .targets()
                .any(|t| t.action == start && !t.enabled)
        );
        editor.press(Point::new(80., 70.), 6.);
        editor.motion(Point::new(680., 470.));
        assert!(
            !sample_layout(&editor, 1.)
                .targets()
                .any(|t| t.action == start && t.enabled)
        );
        editor.release(Point::new(680., 470.));
        let layout = sample_layout(&editor, 1.);
        assert!(layout.targets().any(|t| t.action == start && t.enabled));
        assert_eq!(
            layout
                .targets()
                .any(|t| matches!(t.action, Action::Command(Command::ToggleAudio(_)))),
            mode == CaptureMode::Video
        );
        assert!(layout.toolbar.panels[0].is_none());
        editor.press(Point::new(680., 470.), 6.);
        editor.release(Point::new(681., 471.));
        assert_eq!(editor.rect, IntRect::from_xywh(80, 70, 601, 401));
        editor.apply(EditAction::Mode(CaptureMode::Snapshot));
        editor.apply(EditAction::Tool(Tool::Pen));
        editor.press(Point::new(250., 235.), 6.);
        editor.release(Point::new(350., 235.));
        let mut preview = Preview::default();
        let mut fonts = Fonts::default();
        let mut canvas = Pixmap::new(1000, 700).unwrap();
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        let annotated = canvas.pixel(300, 235);
        assert_ne!(annotated, editor.frame.pixels.pixel(300, 235));
        editor.apply(EditAction::Mode(mode));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        assert_eq!(canvas.pixel(300, 235), editor.frame.pixels.pixel(300, 235));
        assert_eq!(
            preview.layout.as_ref().unwrap().toolbar.hint,
            Some("Запишется живой экран без разметки")
        );
        editor.apply(EditAction::Mode(CaptureMode::Snapshot));
        compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
        assert_eq!(canvas.pixel(300, 235), annotated);
    }
}

#[test]
fn theme_switch_repaints_visible_controls_and_keeps_source_pixels() {
    let mut editor = sample_editor(1120, 680);
    editor.press(Point::new(124., 80.), 6.);
    editor.release(Point::new(870., 520.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(300., 330.), 6.);
    editor.release(Point::new(485., 207.));
    let mut fonts = Fonts::default();
    let original = editor.export(&mut fonts).unwrap();
    let mut canvas = Pixmap::new(1120, 680).unwrap();
    let mut preview = Preview::default();
    let mut state = Interaction::default();
    state.keyboard_focus(Some(Action::Edit(EditAction::Tool(Tool::Pen))));
    let mut previous = None;
    for light in [false, true] {
        preview.light = light;
        let damage = preview
            .render_with_controls(
                &mut canvas,
                &mut fonts,
                &editor,
                &mut Vec::new(),
                FrameOptions {
                    notice: "",
                    scale: 1.,
                    controls: &mut state,
                    pointer: None,
                    now: Instant::now(),
                },
            )
            .unwrap();
        assert!(damage.full);
        assert_eq!(original, editor.export(&mut fonts).unwrap());
        if let Some(old) = previous {
            assert_ne!(old, canvas);
        }
        previous = Some(canvas.clone());
        if let Ok(dir) = std::env::var("LIVESHOT_EDITOR_PREVIEWS") {
            canvas
                .save_png(std::path::Path::new(&dir).join(if light {
                    "editor-light.png"
                } else {
                    "editor-dark.png"
                }))
                .unwrap();
        }
    }
}
