mod benchmark;
mod export;
mod focus;
mod layout;
mod panels;
#[cfg(any(windows, target_os = "macos"))]
mod recording;
mod redraw;
#[cfg(target_os = "linux")]
mod wayland;

use super::*;
use crate::{
    capture::Capture,
    editor::{EditAction, Tool},
    window::{Action, controls::hit},
};
use tiny_skia::{PixmapPaint, Transform};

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

fn center(rect: Rect) -> Point {
    Point::new(
        (rect.left() + rect.right()) / 2.,
        (rect.top() + rect.bottom()) / 2.,
    )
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
