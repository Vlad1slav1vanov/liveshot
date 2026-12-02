use crate::{
    editor::{Editor, View},
    fonts::Fonts,
};
use anyhow::{Context, Result};
use tiny_skia::{Color, Pixmap, Rect};

#[derive(PartialEq)]
struct Key {
    revision: u64,
    size: (u32, u32),
    scale: f64,
}

pub(super) enum BackgroundUpdate {
    Unchanged,
    Rebuilt,
    Appended(Rect),
}

#[derive(Default)]
pub(super) struct Background {
    key: Option<Key>,
    image: Option<Pixmap>,
}

impl Background {
    pub(super) fn update(
        &mut self,
        editor: &Editor,
        fonts: &mut Fonts,
        view: View,
        size: (u32, u32),
        scale: f64,
    ) -> Result<BackgroundUpdate> {
        let key = Key {
            revision: editor.committed_revision(),
            size,
            scale,
        };
        if self.key.as_ref() == Some(&key) {
            return Ok(BackgroundUpdate::Unchanged);
        }

        if let Some(previous) = &self.key
            && previous.size == size
            && previous.scale == scale
            && let Some(image) = &mut self.image
            && let Some(viewport) = Rect::from_xywh(0., 0., size.0 as f32, size.1 as f32)
            && let Some(bounds) = editor.draw_appended_mark(
                previous.revision,
                image,
                fonts,
                view.transform(),
                viewport,
            )
        {
            self.key = Some(key);
            return Ok(BackgroundUpdate::Appended(bounds));
        }

        let source = &editor.frame.pixels;
        let unscaled = size == (source.width(), source.height());
        if unscaled && !editor.has_committed_marks() {
            self.image = None;
        } else {
            if self.image.as_ref().map(|p| (p.width(), p.height())) != Some(size) {
                self.image = Some(Pixmap::new(size.0, size.1).context("Window is too large")?);
            }
            if let Some(image) = &mut self.image {
                let transform = view.transform();
                if unscaled {
                    image.data_mut().copy_from_slice(source.data());
                } else {
                    image.fill(Color::from_rgba8(20, 23, 26, 255));
                    image.draw_pixmap(0, 0, source.as_ref(), &Default::default(), transform, None);
                }
                editor.draw_committed(image, fonts, transform);
            }
        }
        self.key = Some(key);
        Ok(BackgroundUpdate::Rebuilt)
    }

    pub(super) fn image<'a>(&'a self, editor: &'a Editor) -> &'a Pixmap {
        self.image.as_ref().unwrap_or(&editor.frame.pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::{EditAction, Tool},
        model::{Capture, Point},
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
}
