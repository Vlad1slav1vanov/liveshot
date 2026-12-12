use super::*;
use crate::{
    capture::Capture,
    editor::{EditAction, Tool},
    model::Point,
};

fn editor(color: Color) -> Editor {
    let mut pixels = Pixmap::new(80, 60).unwrap();
    pixels.fill(color);
    Editor::new(Capture {
        pixels,
        display: None,
        selected: true,
    })
}

fn reference(editor: &Editor, fonts: &mut Fonts, size: (u32, u32)) -> Pixmap {
    let source = &editor.frame.pixels;
    let view = View::fit(source, size.0, size.1);
    let mut result = Pixmap::new(size.0, size.1).unwrap();
    if size == (source.width(), source.height()) {
        result.data_mut().copy_from_slice(source.data());
    } else {
        result.fill(Color::from_rgba8(20, 23, 26, 255));
        result.draw_pixmap(
            0,
            0,
            source.as_ref(),
            &Default::default(),
            view.transform(),
            None,
        );
    }
    editor.draw_marks(&mut result, fonts, view.transform());
    result
}

fn update(
    background: &mut Background,
    editor: &Editor,
    fonts: &mut Fonts,
    size: (u32, u32),
    scale: f64,
) -> bool {
    let view = View::fit(&editor.frame.pixels, size.0, size.1);
    let changed = background.update(editor, fonts, view, size, scale).unwrap();
    let mut composite = background.image(editor).clone();
    editor.draw_draft(&mut composite.as_mut(), fonts, view.transform(), (0, 0));
    assert_eq!(composite, reference(editor, fonts, size));
    !matches!(changed, BackgroundUpdate::Unchanged)
}

#[test]
fn background_rebuilds_for_committed_marks_and_view_changes() {
    let mut editor = editor(Color::WHITE);
    let mut background = Background::default();
    let mut fonts = Fonts::default();
    let size = (80, 60);
    assert!(update(&mut background, &editor, &mut fonts, size, 1.));
    assert!(std::ptr::eq(
        background.image(&editor),
        &editor.frame.pixels
    ));

    editor.apply(EditAction::Tool(Tool::Box));
    editor.press(Point::new(10., 10.), 0.);
    editor.motion(Point::new(60., 35.));
    assert!(!update(&mut background, &editor, &mut fonts, size, 1.));
    editor.release(Point::new(60., 35.));
    assert!(update(&mut background, &editor, &mut fonts, size, 1.));
    assert!(update(&mut background, &editor, &mut fonts, (101, 80), 1.));
    assert!(update(
        &mut background,
        &editor,
        &mut fonts,
        (101, 80),
        1.25
    ));

    editor.undo();
    assert!(update(
        &mut background,
        &editor,
        &mut fonts,
        (101, 80),
        1.25
    ));
}

#[test]
fn background_updates_when_the_source_capture_changes() {
    let first = editor(Color::WHITE);
    let next = editor(Color::BLACK);
    let mut background = Background::default();
    let mut fonts = Fonts::default();
    let size = (28, 20);
    assert!(update(&mut background, &first, &mut fonts, size, 1.));
    assert!(update(&mut background, &next, &mut fonts, size, 1.));
}

fn with_arrow(width: u32, height: u32) -> Editor {
    let mut pixels = Pixmap::new(width, height).unwrap();
    pixels.fill(Color::WHITE);
    let mut editor = Editor::new(Capture {
        pixels,
        display: None,
        selected: true,
    });
    editor.apply(EditAction::Tool(Tool::Arrow));
    editor.press(Point::new(200., 150.), 0.);
    editor.release(Point::new(580., 260.));
    editor.apply(EditAction::Tool(Tool::Text));
    editor
}

fn caption(editor: &mut Editor, x: f32) {
    let at = Point::new(x, 170.);
    editor.press(at, 0.);
    editor.release(at);
    editor.insert_text("Йо\u{301} 42");
    editor.finish();
}

#[test]
fn caption_restore_cost_depends_on_glyphs_not_window_area() {
    let mut fonts = Fonts::default();
    let mut costs = Vec::new();
    for size in [(1920, 1080), (3840, 2160)] {
        let mut editor = with_arrow(size.0, size.1);
        let mut bg = Background::default();
        let view = View::fit(&editor.frame.pixels, size.0, size.1);
        bg.update(&editor, &mut fonts, view, size, 1.).unwrap();
        let warm = bg.image(&editor).data().as_ptr();
        assert_eq!((bg.recovery_allocations, bg.recovery_bytes), (0, 0));
        caption(&mut editor, 280.);
        let change = bg.update(&editor, &mut fonts, view, size, 1.).unwrap();
        let BackgroundUpdate::Updated(bounds) = change else {
            panic!("full repaint")
        };
        let commit = (bg.recovery_allocations, bg.recovery_bytes);
        let area = bounds.round_out().unwrap();
        assert_eq!(commit, (1, (4 * area.width() * area.height()) as usize));
        assert!(commit.1 < 4 * 200 * 80);
        assert_eq!(bg.image(&editor).data().as_ptr(), warm);
        assert_eq!(*bg.image(&editor), reference(&editor, &mut fonts, size));
        editor.undo();
        let change = bg.update(&editor, &mut fonts, view, size, 1.).unwrap();
        let undo = (
            bg.recovery_allocations - commit.0,
            bg.recovery_bytes - commit.1,
        );
        println!("{size:?} caption recovery (allocations, bytes) commit={commit:?} undo={undo:?}");
        assert_eq!(undo, (0, 0));
        assert!(matches!(change, BackgroundUpdate::Updated(r) if r == area.to_rect()));
        assert_eq!(bg.image(&editor).data().as_ptr(), warm);
        assert_eq!(*bg.image(&editor), reference(&editor, &mut fonts, size));
        assert!(bg.caption.is_none());
        costs.push(commit);
    }
    assert_eq!(costs[0], costs[1]);
}

#[test]
fn caption_undone_before_its_first_frame_keeps_the_warm_background() {
    let size = (720, 400);
    let mut editor = with_arrow(size.0, size.1);
    let mut bg = Background::default();
    let mut fonts = Fonts::default();
    assert!(update(&mut bg, &editor, &mut fonts, size, 1.));
    caption(&mut editor, 280.);
    editor.undo();
    assert!(!update(&mut bg, &editor, &mut fonts, size, 1.));
    assert_eq!(bg.recovery_allocations, 0);
    assert!(bg.caption.is_none());
}

#[test]
fn caption_restore_is_discarded_on_geometry_changes_and_undo_preserves_history() {
    let size = (720, 400);
    for (new_size, scale) in [((720, 400), 1.25), ((540, 300), 1.), ((720, 500), 1.5)] {
        let mut editor = with_arrow(size.0, size.1);
        let mut bg = Background::default();
        let mut fonts = Fonts::default();
        update(&mut bg, &editor, &mut fonts, size, 1.);
        caption(&mut editor, 280.);
        update(&mut bg, &editor, &mut fonts, size, 1.);
        assert!(bg.caption.is_some());
        assert!(update(&mut bg, &editor, &mut fonts, new_size, scale));
        assert!(bg.caption.is_none());
        editor.undo();
        assert!(update(&mut bg, &editor, &mut fonts, new_size, scale));
        assert!(editor.has_committed_marks());
        editor.undo();
        assert!(update(&mut bg, &editor, &mut fonts, new_size, scale));
        assert!(!editor.has_committed_marks());
    }
}

#[test]
fn a_new_edit_replaces_the_only_restore_fragment_and_skipped_revisions_rebuild() {
    let size = (720, 400);
    let mut editor = with_arrow(size.0, size.1);
    let mut bg = Background::default();
    let mut fonts = Fonts::default();
    update(&mut bg, &editor, &mut fonts, size, 1.);
    caption(&mut editor, 280.);
    update(&mut bg, &editor, &mut fonts, size, 1.);
    let first = bg.caption.as_ref().unwrap().bounds;
    caption(&mut editor, 410.);
    update(&mut bg, &editor, &mut fonts, size, 1.);
    assert_ne!(bg.caption.as_ref().unwrap().bounds, first);
    editor.undo();
    editor.undo();
    assert!(update(&mut bg, &editor, &mut fonts, size, 1.));
    assert!(bg.caption.is_none());
    assert!(editor.has_committed_marks());
}
