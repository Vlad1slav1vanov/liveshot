use super::*;
use crate::editor::annotation::Shape;
use tiny_skia::Transform;

#[test]
fn a_tool_stays_active_for_repeated_strokes_until_clicked_again() {
    let mut editor = editor();
    editor.press(Point::new(30., 40.), 6.);
    editor.release(Point::new(230., 140.));
    let inside = Point::new(60., 80.);
    assert_eq!(editor.cursor(inside, 6.), EditorCursor::Move);
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(inside, 6.);
    editor.release(Point::new(110., 110.));
    assert_eq!(editor.tool, Tool::Arrow);
    editor.apply(EditAction::Tool(Tool::Pen));
    assert_eq!(editor.tool, Tool::Pen);
    editor.apply(EditAction::Tool(Tool::Pen));
    assert_eq!(editor.cursor(inside, 6.), EditorCursor::Move);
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
    assert_eq!(e.history.marks.len(), 1);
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

    let [caption] = editor.history.marks.as_slice() else {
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

    let [mark] = editor.history.marks.as_slice() else {
        panic!("expected one stroke")
    };
    assert!(
        matches!(&mark.shape, Shape::Pen(stroke) if stroke.visible_points() == [start, middle, another, last])
    );
}

#[test]
fn pen_shift_switches_geometry_and_retains_motion_while_held() {
    let mut editor = editor();
    editor.press(Point::new(15., 20.), 6.);
    editor.release(Point::new(100., 100.));
    editor.apply(EditAction::Tool(Tool::Pen));

    let start = Point::new(25., 35.);
    let bend = Point::new(40., 75.);
    let middle = Point::new(65., 50.);
    let later = Point::new(80., 72.);
    let edge = Point::new(100., 30.);
    let viewport = tiny_skia::Rect::from_xywh(0., 0., 700., 500.).unwrap();
    let draft_points = |editor: &Editor| {
        let Shape::Pen(stroke) = &editor.draft.as_ref().unwrap().shape else {
            panic!("expected a pen draft");
        };
        stroke.visible_points().to_vec()
    };

    editor.press(start, 6.);
    assert!(!editor.set_pen_straight(true));
    editor.motion(bend);
    editor.motion(middle);
    assert_eq!(draft_points(&editor), [start, middle]);
    let straight = editor
        .draft_bounds(Transform::identity(), viewport)
        .unwrap();
    assert!(!editor.set_pen_straight(true));
    assert!(editor.set_pen_straight(false));
    assert_eq!(draft_points(&editor), [start, bend, middle]);
    assert_ne!(
        editor
            .draft_bounds(Transform::identity(), viewport)
            .unwrap()
            .0,
        straight.0
    );
    assert!(editor.set_pen_straight(true));
    editor.motion(later);
    assert!(editor.motion(Point::new(108., 30.)));
    assert_eq!(draft_points(&editor), [start, edge]);
    assert!(!editor.motion(Point::new(120., 30.)));
    assert!(editor.set_pen_straight(false));
    assert_eq!(draft_points(&editor), [start, bend, middle, later, edge]);

    editor.release(Point::new(130., 30.));
    let [mark] = editor.history.marks.as_slice() else {
        panic!("expected one stroke");
    };
    assert!(
        matches!(&mark.shape, Shape::Pen(stroke) if stroke.visible_points() == [start, bend, middle, later, edge])
    );
}

#[test]
fn straight_pen_exports_the_final_endpoint_and_undoes_one_mark() {
    let mut editor = editor();
    let mut fonts = Fonts::default();
    editor.press(Point::new(10., 10.), 6.);
    editor.release(Point::new(270., 240.));
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(25., 40.), 6.);
    editor.release(Point::new(70., 40.));
    let previous = editor.export(&mut fonts).unwrap();

    editor.apply(EditAction::Tool(Tool::Pen));
    editor.apply(EditAction::Color);
    editor.choose_preset(3);
    editor.apply(EditAction::SetWidth(8));
    editor.press(Point::new(60., 60.), 6.);
    editor.set_pen_straight(true);
    editor.motion(Point::new(70., 155.));
    editor.motion(Point::new(175., 80.));
    editor.release(Point::new(180., 180.));

    let output = editor.export(&mut fonts).unwrap();
    let near_endpoint = output.pixel(161, 161).unwrap();
    assert_eq!(
        [
            near_endpoint.red(),
            near_endpoint.green(),
            near_endpoint.blue()
        ],
        [56, 142, 255]
    );
    assert_eq!(output.pixel(109, 112), Some(near_endpoint));
    for (x, y) in [(109, 117), (60, 145), (165, 70)] {
        assert_eq!(output.pixel(x, y), previous.pixel(x, y));
    }
    assert_eq!(editor.history.marks.len(), 2);
    editor.undo();
    assert_eq!(editor.export(&mut fonts).unwrap(), previous);
}

#[test]
fn straight_pen_returning_to_the_start_exports_a_single_dot() {
    let mut editor = editor();
    let mut fonts = Fonts::default();
    editor.press(Point::new(10., 10.), 6.);
    editor.release(Point::new(220., 180.));
    editor.apply(EditAction::Tool(Tool::Pen));
    let start = Point::new(80., 70.);

    editor.press(start, 6.);
    editor.release(start);
    let dot = editor.export(&mut fonts).unwrap();
    assert!(dot.pixel(70, 60).unwrap().green() < 255);
    editor.undo();

    editor.press(start, 6.);
    editor.set_pen_straight(true);
    editor.motion(Point::new(100., 120.));
    editor.release(start);
    assert_eq!(editor.export(&mut fonts).unwrap(), dot);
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
    assert!(editor.history.marks.is_empty());
}

#[test]
fn pen_shift_only_changes_an_active_pen_draft_and_cancellation_discards_it() {
    let mut editor = editor();
    editor.press(Point::new(15., 20.), 6.);
    editor.release(Point::new(100., 100.));
    editor.apply(EditAction::Tool(Tool::Pen));
    assert!(!editor.set_pen_straight(true));
    let start = Point::new(25., 35.);
    let bend = Point::new(40., 75.);
    let end = Point::new(65., 50.);
    editor.press(start, 6.);
    editor.motion(bend);
    editor.motion(end);
    assert!(editor.set_pen_straight(true));
    editor.cancel_gesture();
    assert!(!editor.set_pen_straight(false));
    editor.release(end);
    assert!(editor.history.marks.is_empty());

    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(start, 6.);
    editor.motion(end);
    assert!(!editor.set_pen_straight(true));
    assert!(matches!(
        &editor.draft.as_ref().unwrap().shape,
        Shape::Arrow(a, b) if (*a, *b) == (start, end)
    ));
}

#[test]
fn running_pen_extents_match_a_full_scan_in_source_and_scaled_coordinates() {
    let mut scene = editor();
    scene.press(Point::new(10., 10.), 6.);
    scene.release(Point::new(690., 490.));
    scene.apply(EditAction::Tool(Tool::Pen));
    let viewport = tiny_skia::Rect::from_xywh(0., 0., 700., 500.).unwrap();
    for offset in [0., 180.] {
        scene.press(Point::new(300., 200. + offset), 0.);
        for index in 0..3600 {
            if index != 0 {
                let t = index as f32 * 0.08;
                scene.motion(Point::new(
                    300. + t.sin() * 290.,
                    200. + offset + t.cos() * 150.,
                ));
            }
            let mark = scene.draft.as_ref().unwrap();
            for xf in [
                Transform::identity(),
                Transform::from_row(1.25, 0., 0., 1.25, 3.5, 6.),
            ] {
                assert_eq!(
                    scene.draft_bounds(xf, viewport).map(|(_, r)| r),
                    mark.bounds(xf, viewport)
                );
            }
        }
        scene.cancel_gesture();
        assert!(
            scene
                .draft_bounds(Transform::identity(), viewport)
                .is_none()
        );
    }
}
