#[cfg(any(windows, target_os = "macos"))]
use super::CaptureMode;
use super::{Action, Fonts, Group, LIGHT, Layout, Patch, Point, Target, paint_panel, place};
use crate::settings::ShotAction;
use tiny_skia::{Color, IntRect, Rect};

#[derive(PartialEq)]
pub(super) struct Notice {
    pub(super) bounds: Rect,
    pub(super) text: String,
}

impl Notice {
    pub(super) fn new(layout: &Layout, message: &str, fonts: &mut Fonts) -> Option<Self> {
        let window = layout.window.to_rect();
        let scale = layout.scale;
        let gap = 12. * scale;
        let size = 13. * scale;
        let avoid = layout.occupied();
        let measured = fonts.width(message, size).ceil();
        // Prefer a single line near the bottom, then try the opposite edge.
        // Narrower columns also fit beside a palette on a short display.
        for limit in [740., 460., 280.] {
            let column = (window.width() - 4. * gap).min(limit * scale).max(1.);
            let width = measured.min(column) + 2. * gap;
            let lines = fonts.wrap(message, column, size);
            let height = 16. * scale + (1.25 * size * lines.len() as f32).ceil();
            let x = (window.width() - width) / 2.;
            let y = window.height() - height - gap;
            if let Some(bounds) = place(
                window,
                (width, height),
                &[(x, y), (x, gap), (gap, gap), (gap, y)],
                &avoid,
                6. * scale,
            ) {
                return Some(Self {
                    bounds,
                    text: lines.join("\n"),
                });
            }
        }
        // Keep the action and final cause visible even for very long file paths.
        [330., 230., 165.].into_iter().find_map(|limit| {
            let width = (window.width() - 2. * gap).min(limit * scale);
            let bounds = place(window, (width, 66. * scale), &[(gap, gap)], &avoid, scale)?;
            let lines = fonts.wrap(message, width - 2. * gap, size);
            let text = if lines.len() > 3 {
                format!("{}\n…\n{}", lines.first()?, lines.last()?)
            } else {
                lines.join("\n")
            };
            Some(Self { bounds, text })
        })
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, scale: f32, dark: bool) {
        paint_panel(patch, self.bounds, scale, dark);
        if let Some(clip) = patch.local_bounds(Some(self.bounds)) {
            let position = Point::new(
                (self.bounds.left() + 12. * scale).round() - patch.bounds.left() as f32,
                (self.bounds.top() + 8. * scale).round() - patch.bounds.top() as f32,
            );
            let color = if dark { [255, 193, 169] } else { [147, 48, 20] };
            fonts.draw_clipped(
                &mut patch.pixels,
                position,
                &self.text,
                13. * scale,
                color,
                Some(clip),
            );
        }
    }
}

#[derive(PartialEq)]
pub(super) struct Tooltip {
    pub(super) bounds: Rect,
    pub(super) text: String,
}

impl Tooltip {
    pub(super) fn selection_hint(
        point: Point,
        layout: &Layout,
        fonts: &mut Fonts,
        after_selection: Option<ShotAction>,
    ) -> Option<Self> {
        let text = match (layout.toolbar.hint, after_selection) {
            (None, Some(ShotAction::Copy)) => "Выделите область для копирования",
            (None, Some(ShotAction::Save)) => "Выделите область для сохранения PNG",
            _ => "Выберите область",
        };
        let scale = layout.scale;
        let window = layout.window.to_rect();
        let width = (fonts.width(text, 13. * scale).ceil() + 16. * scale).min(window.width());
        let height = (25. * scale).min(window.height());
        let gap = 16. * scale;
        let mut avoid = layout.occupied();
        avoid.push(Rect::from_xywh(
            point.x - gap / 2.,
            point.y - gap / 2.,
            gap,
            gap,
        )?);
        let bounds = place(
            window,
            (width, height),
            &[(point.x, point.y + gap), (point.x, point.y - gap - height)],
            &avoid,
            3. * scale,
        )?;
        Some(Self {
            bounds,
            text: text.to_owned(),
        })
    }

    pub(super) fn new(
        target: Target,
        window: IntRect,
        scale: f32,
        fonts: &mut Fonts,
        avoid: &[Rect],
        _stop_keys: &[Option<String>; 2],
    ) -> Option<Self> {
        use crate::editor::{EditAction as Edit, Tool};
        let text = match target.action {
            Action::Edit(Edit::Tool(Tool::Select)) => "Переместить область",
            Action::Edit(Edit::Tool(Tool::Arrow)) => "Стрелка",
            Action::Edit(Edit::Tool(Tool::Box)) => "Прямоугольник",
            Action::Edit(Edit::Tool(Tool::Pen)) => "Перо",
            Action::Edit(Edit::Tool(Tool::Text)) => "Текст",
            Action::Edit(Edit::Color) => "Цвет",
            Action::Edit(Edit::Width) => "Толщина",
            Action::Edit(Edit::Undo) if cfg!(target_os = "macos") => "Отменить · ⌘Z",
            Action::Edit(Edit::Undo) => "Отменить · Ctrl+Z",
            #[cfg(target_os = "macos")]
            Action::Copy => "Копировать · ⌘C",
            #[cfg(windows)]
            Action::Copy => "Копировать · Ctrl+C",
            #[cfg(any(windows, target_os = "macos"))]
            Action::RecordVideo => "Начать запись видео",
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording => "Начать запись",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(crate::model::Command::ToggleAudio(
                crate::model::AudioInput::Microphone,
            )) => "Микрофон",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(crate::model::Command::ToggleAudio(
                crate::model::AudioInput::System,
            )) => "Системный звук",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(crate::model::Command::ToggleHighlight) => "Подсвечивать курсор",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(Edit::Mode(CaptureMode::Snapshot)) => "Снимок области",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(Edit::Mode(CaptureMode::Video)) => "Видео области",
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(Edit::Mode(CaptureMode::Gif)) => "GIF без звука",
            Action::Palette(crate::window::PaletteAction::Hex) => "Цвет в формате HEX",
            Action::Palette(crate::window::PaletteAction::Hue) => "Оттенок · стрелки",
            Action::Palette(crate::window::PaletteAction::Shade) => {
                "Насыщенность и яркость · стрелки"
            }
            Action::Save if cfg!(target_os = "macos") => "Сохранить · ⌘S",
            Action::Save => "Сохранить · Ctrl+S",
            Action::Close if target.group == Some(Group::GifSetup) => "Отмена · Esc",
            Action::Close => "Закрыть · Esc",
            _ => return None,
        };
        let w = window.width() as f32;
        let h = window.height() as f32;
        let text = text.to_owned();
        #[cfg(any(windows, target_os = "macos"))]
        let text = if let Some(key) = match target.action {
            Action::StartRecording => _stop_keys[0].as_deref(),
            Action::RecordVideo => _stop_keys[1].as_deref(),
            _ => None,
        } {
            format!("{text} · Стоп {key}")
        } else {
            text
        };
        let width = (fonts.width(&text, 13. * scale).ceil() + 16. * scale).min(w);
        let height = (25. * scale).min(h);
        let r = target.bounds;
        let gap = 8. * scale;
        let (x, y) = if target.group == Some(Group::Tools) {
            let x = if r.left() - gap >= width {
                r.left() - gap - width
            } else {
                r.right() + gap
            };
            (x, r.top() + (r.height() - height) / 2.)
        } else {
            let y = if r.top() - gap >= height {
                r.top() - gap - height
            } else {
                r.bottom() + gap
            };
            (r.left() + (r.width() - width) / 2., y)
        };
        let bounds = place(
            window.to_rect(),
            (width, height),
            &[(x, y), (r.right() + gap, y), (x, r.bottom() + gap)],
            avoid,
            3. * scale,
        )?;
        Some(Self { bounds, text })
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, scale: f32) {
        patch.rounded_rect(self.bounds, 5. * scale, Color::from_rgba8(21, 28, 38, 255));
        if let Some(clip) = patch.local_bounds(Some(self.bounds)) {
            fonts.draw_clipped(
                &mut patch.pixels,
                Point::new(
                    (self.bounds.left() + 8. * scale).round() - patch.bounds.left() as f32,
                    (self.bounds.top() + 4. * scale).round() - patch.bounds.top() as f32,
                ),
                &self.text,
                13. * scale,
                LIGHT,
                Some(clip),
            );
        }
    }
}
