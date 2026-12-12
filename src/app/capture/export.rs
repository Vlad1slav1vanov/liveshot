use super::{App, Event};
use crate::{capture::Capture, settings::Settings, storage};
use anyhow::{Context, Result, ensure};
use std::path::PathBuf;
pub(super) fn selected_png(selected: Option<PathBuf>) -> Result<Option<(PathBuf, bool)>> {
    let Some(mut path) = selected else {
        return Ok(None);
    };

    let exact_path = path.extension().is_some();
    ensure!(
        path.extension()
            .is_none_or(|ext| ext.eq_ignore_ascii_case("png")),
        "Укажите расширение PNG для файла {}",
        path.display()
    );
    if !exact_path {
        path.set_extension("png");
    }
    // The native dialog confirms replacement for the exact path it returned.
    let replace = exact_path
        && path
            .try_exists()
            .with_context(|| format!("Не удалось проверить {}", path.display()))?;
    Ok(Some((path, replace)))
}

impl App {
    pub(super) fn save(&mut self, image: tiny_skia::Pixmap, selected: Option<(PathBuf, bool)>) {
        self.write_png(
            Capture {
                pixels: image,
                display: None,
                selected: true,
            },
            selected,
            false,
        );
    }

    pub(super) fn write_png(
        &mut self,
        frame: Capture,
        selected: Option<(PathBuf, bool)>,
        recover: bool,
    ) {
        self.capture = super::Operation::Saving;

        let proxy = self.proxy.clone();
        let directory = self.settings.directory.clone();

        #[cfg(any(windows, target_os = "macos"))]
        let preview = self.settings.notifications;
        #[cfg(target_os = "linux")]
        let preview = false;
        std::thread::spawn(move || {
            let result = publish(frame, recover, preview, |image| match selected {
                Some((path, replace)) => storage::save_selected(&path, replace, image),
                None => Settings::destination(directory).and_then(|dir| storage::save(&dir, image)),
            });
            let _ = proxy.send_event(Event::Saved(result));
        });
    }

    pub(in crate::app) fn save_area(&mut self) -> Result<()> {
        let (Some(editor), Some(ui)) = (&self.editor, &mut self.ui) else {
            return Ok(());
        };
        if self.pressed || !editor.can_export() {
            return Ok(());
        }
        let mut dialog = rfd::FileDialog::new()
            .set_parent(ui.window.as_ref())
            .set_title("Сохранить снимок")
            .add_filter("PNG", &["png"])
            .set_file_name(storage::suggested_name()?);
        let directory = self
            .settings
            .folder()
            .filter(|path| path.is_dir())
            .or_else(|| dirs::picture_dir().filter(|path| path.is_dir()));
        if let Some(directory) = directory {
            dialog = dialog.set_directory(directory);
        }

        let selected = dialog.save_file();
        ui.window.focus_window();
        let Some((path, replace)) = selected_png(selected)? else {
            return Ok(());
        };
        let image = editor
            .export(&mut ui.fonts)
            .context("Не удалось подготовить снимок")?;
        self.save(image, Some((path, replace)));
        Ok(())
    }
}

pub(crate) struct Published {
    pub path: PathBuf,
    #[cfg(any(windows, target_os = "macos"))]
    pub size: (u32, u32),
    #[cfg(any(windows, target_os = "macos"))]
    pub preview: Option<tiny_skia::Pixmap>,
}

pub(crate) type Publication = Result<Published, (anyhow::Error, Option<Box<Capture>>)>;

fn publish(
    frame: Capture,
    recover: bool,
    preview: bool,
    save: impl FnOnce(&tiny_skia::Pixmap) -> Result<PathBuf>,
) -> Publication {
    let image = &frame.pixels;
    #[cfg(target_os = "linux")]
    let _ = preview;
    match save(image) {
        Ok(path) => Ok(Published {
            path,
            #[cfg(any(windows, target_os = "macos"))]
            size: (image.width(), image.height()),
            #[cfg(any(windows, target_os = "macos"))]
            preview: if preview {
                crate::graphics::thumbnail::snapshot(image).ok()
            } else {
                None
            },
        }),
        Err(error) => Err((error, recover.then(|| Box::new(frame)))),
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use tiny_skia::{Color, Pixmap};

    fn frame(w: u32, h: u32) -> Capture {
        let mut pixels = Pixmap::new(w, h).unwrap();
        pixels.fill(Color::WHITE);
        for y in 0..h / 2 {
            let from = (w * y * 4) as usize;
            pixels.data_mut()[from..from + (w * 2) as usize]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|p| p.copy_from_slice(&[200, 30, 70, 255]));
        }
        Capture {
            pixels,
            display: None,
            selected: true,
        }
    }

    #[test]
    fn exported_pixels_supply_preview_even_when_file_cannot_be_read() {
        let expected = frame(160, 90);
        for (w, h) in [(1920, 1080), (3840, 2160)] {
            let output = publish(frame(w, h), true, true, |_| {
                Ok("unreadable/saved.png".into())
            })
            .ok()
            .unwrap();
            assert_eq!(output.size, (w, h));
            assert_eq!(output.preview.as_ref(), Some(&expected.pixels));
        }
    }

    #[test]
    fn no_preview_when_disabled_and_only_errors_return_recovery() {
        let saved = publish(frame(8, 8), true, false, |_| Ok("file.png".into()))
            .ok()
            .unwrap();
        assert!(saved.preview.is_none());
        for recover in [true, false] {
            let (_, original) = publish(frame(8, 8), recover, true, |_| anyhow::bail!("disk full"))
                .err()
                .unwrap();
            assert_eq!(original.is_some(), recover);
        }
    }
}
