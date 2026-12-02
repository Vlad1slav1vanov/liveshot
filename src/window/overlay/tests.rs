use super::*;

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
    damage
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
fn toolbar_hits_follow_the_toolbar_to_the_other_side_of_the_selection() {
    let mut editor = editor();
    let mut preview = Preview::default();
    let mut canvas = Pixmap::new(860, 480).unwrap();
    let mut fonts = Fonts::default();
    editor.press(Point::new(100., 100.), 6.);
    editor.motion(Point::new(530., 320.));
    compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.);
    let before = preview
        .buttons()
        .find(|button| button.action == Action::Save)
        .unwrap()
        .bounds;

    editor.motion(Point::new(530., 470.));
    assert!(!compare(&mut preview, &mut canvas, &mut fonts, &editor, 1.).full);
    let after = preview
        .buttons()
        .find(|button| button.action == Action::Save)
        .unwrap()
        .bounds;
    let hits: Vec<_> = preview
        .buttons()
        .map(|button| (button.bounds, button.action))
        .collect();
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
fn draft_patches_match_full_paint_when_drawing_and_cancelling() {
    for (w, h, scale) in [(860, 480, 1.), (710, 391, 1.25)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(w, h).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(45., 32.), 6.);
        editor.release(Point::new(776., 438.));
        editor.press(Point::new(125., 130.), 6.);
        editor.release(Point::new(225., 195.));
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
    for (a, b) in [
        (Point::new(130., 190.), Point::new(190., 240.)),
        (Point::new(245., 330.), Point::new(420., 160.)),
    ] {
        editor.press(a, 6.);
        editor.release(b);
    }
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
fn pen_preview_matches_full_rasterization_at_crossings_and_joins() {
    for (width, height) in [(860, 480), (710, 391)] {
        let mut editor = editor();
        let mut preview = Preview::default();
        let mut canvas = Pixmap::new(width, height).unwrap();
        let mut fonts = Fonts::default();
        editor.press(Point::new(25., 20.), 6.);
        editor.release(Point::new(830., 460.));
        editor.apply(EditAction::Tool(Tool::Pen));
        editor.apply(EditAction::Width);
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
