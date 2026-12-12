use anyhow::{Result, ensure};
use tiny_skia::Pixmap;

unsafe extern "C" {
    fn ls_copy_png(bytes: *const u8, count: usize) -> bool;
}

pub(crate) fn copy(_: &winit::window::Window, image: &Pixmap) -> Result<()> {
    copy_image(image)
}

pub(crate) fn copy_image(image: &Pixmap) -> Result<()> {
    let png = image.encode_png()?;
    // The bridge copies these bytes synchronously on the event-loop thread.
    ensure!(
        unsafe { ls_copy_png(png.as_ptr(), png.len()) },
        "Буфер обмена недоступен"
    );
    Ok(())
}

#[test]
#[ignore = "requires a macOS pasteboard server, uses a private board"]
fn annotated_image_round_trips_without_a_file_or_window() {
    use crate::{
        editor::{EditAction, Editor, Tool},
        fonts::Fonts,
        model::{Capture, Point},
    };
    unsafe extern "C" {
        fn ls_check_png(bytes: *const u8, count: usize, width: usize, height: usize) -> bool;
    }
    let mut image = Pixmap::new(500, 200).unwrap();
    image.fill(tiny_skia::Color::WHITE);
    let mut editor = Editor::new(Capture {
        pixels: image,
        display: None,
        selected: true,
    });
    editor.apply(EditAction::Tool(Tool::Pen));
    editor.press(Point::new(15., 25.), 3.);
    editor.release(Point::new(120., 125.));
    let image = editor.export(&mut Fonts::default()).unwrap();
    let png = image.encode_png().unwrap();
    drop(editor);
    drop(image);
    assert!(unsafe { ls_check_png(png.as_ptr(), png.len(), 500, 200) });
}
