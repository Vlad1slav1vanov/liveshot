use anyhow::{Result, ensure};
use tiny_skia::Pixmap;

unsafe extern "C" {
    fn ls_copy_path(path: *const std::ffi::c_char) -> bool;
    fn ls_copy_png(bytes: *const u8, count: usize) -> bool;
}

pub(crate) fn copy_text(_: &winit::window::Window, text: &str) -> Result<()> {
    let text = std::ffi::CString::new(text)?;
    ensure!(
        unsafe { ls_copy_path(text.as_ptr()) },
        "Не удалось скопировать путь"
    );
    Ok(())
}

pub(crate) fn copy(_: &winit::window::Window, image: &Pixmap) -> Result<()> {
    copy_image(image)
}

pub(crate) fn copy_image(image: &Pixmap) -> Result<()> {
    write_png(&image.encode_png()?)
}

pub(crate) type Prepared = Vec<u8>;

pub(crate) fn prepare(path: &std::path::Path) -> Result<Prepared> {
    let bytes = std::fs::read(path)?;
    // The file may have changed since publication. Validate it off the main thread.
    Pixmap::decode_png(&bytes)?;
    Ok(bytes)
}

pub(crate) fn publish_prepared(_: &winit::window::Window, png: Prepared) -> Result<()> {
    write_png(&png)
}

fn write_png(png: &[u8]) -> Result<()> {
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
        capture::Capture,
        editor::{EditAction, Editor, Tool},
        graphics::fonts::Fonts,
        model::Point,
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

#[test]
fn prepare_checks_current_png_without_reencoding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("тест с пробелами.png");
    let image = Pixmap::new(8, 4).unwrap().encode_png().unwrap();
    std::fs::write(&path, &image).unwrap();
    assert_eq!(prepare(&path).unwrap(), image);
    std::fs::write(&path, b"broken").unwrap();
    assert!(prepare(&path).is_err());
    std::fs::remove_file(&path).unwrap();
    assert!(prepare(&path).is_err());
}

#[test]
#[ignore = "uses an isolated macOS pasteboard"]
fn path_round_trips_on_an_isolated_board() {
    unsafe extern "C" {
        fn ls_check_text(text: *const std::ffi::c_char) -> bool;
    }
    assert!(unsafe { ls_check_text(c"/Users/Example/Мои снимки".as_ptr()) });
}
