use super::*;

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn snapshot_can_start_on_the_former_toolbar_button_and_padding() {
    let assert_clear = |editor: &Editor| {
        let layout = sample_layout(editor, 1.);
        assert!(layout.toolbar.surfaces().iter().all(Option::is_none));
        assert!(layout.toolbar.buttons().next().is_none());
        assert!(layout.targets().next().is_none());
    };
    for y in [78, 26] {
        let mut editor = editor();
        let start = Point::new(430., y as f32);
        assert_clear(&editor);
        editor.press(start, 6.);
        assert_clear(&editor);
        editor.release(start);
        assert_clear(&editor);

        editor.press(start, 6.);
        let end = Point::new(630., start.y + 120.);
        editor.motion(end);
        assert_clear(&editor);
        editor.release(end);
        assert_eq!(editor.rect, IntRect::from_xywh(430, y, 200, 120));
        assert!(
            sample_layout(&editor, 1.)
                .targets()
                .any(|t| t.action == Action::Save && t.enabled)
        );
    }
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
    editor.press(Point::new(100., 210.), 6.);
    editor.motion(Point::new(530., 280.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    assert_eq!(preview.buttons().count(), 0);
    editor.release(Point::new(530., 280.));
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

    editor.press(Point::new(530., 280.), 6.);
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
    assert!(after.bottom() < 210. && before.top() > 280.);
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
fn dragging_a_selection_keeps_panels_on_their_original_sides_while_space_remains() {
    let mut editor = sample_editor(1120, 800);
    editor.press(Point::new(700., 300.), 6.);
    editor.release(Point::new(1100., 780.));
    editor.press(Point::new(900., 440.), 6.);
    for delta in [0., 30., 80., 100.] {
        editor.motion(Point::new(900. - delta, 440. - delta));
        let layout = sample_layout(&editor, 1.);
        assert!(layout.toolbar.panels[0].unwrap().right() < 700. - delta);
        assert!(layout.toolbar.panels[1].unwrap().bottom() < 300. - delta);
    }
}
