use super::{Action, Fonts, Group, IntRect, Interaction, Patch, Point, Rect, Target, outline, rgb};
use crate::window::controls::Visual;
use std::time::Instant;

#[derive(PartialEq)]
pub(super) struct Controls {
    pub bounds: Rect,
    buttons: [(Target, Visual); 2],
    scale: f32,
}

impl Controls {
    pub fn new(
        window: IntRect,
        scale: f32,
        can_start: bool,
        handles: [Option<Rect>; 8],
        size: Option<Rect>,
    ) -> Option<Self> {
        let (w, h) = (window.width() as f32, window.height() as f32);
        let scale = scale.min(w / 286.).min(h / 72.);
        let (width, height) = (262. * scale, 48. * scale);
        let margin = 12. * scale;
        let (right, bottom) = (w - width - margin, h - height - margin);
        let bounds_at = |(x, y): (f32, f32)| Rect::from_xywh(x, y, width, height);
        let default = bounds_at((right, margin))?;
        let bounds = [
            (right, margin),
            (right, bottom),
            (margin, margin),
            (margin, bottom),
            (right, bottom / 2.),
            (margin, bottom / 2.),
        ]
        .into_iter()
        .filter_map(bounds_at)
        .find(|bounds| {
            handles
                .into_iter()
                .flatten()
                .chain(size)
                .all(|occupied| bounds.intersect(&occupied).is_none())
        })
        .unwrap_or(default);
        let button = |offset, width: f32, action, enabled| {
            Rect::from_xywh(
                bounds.left() + offset * scale,
                bounds.top() + 6. * scale,
                width * scale,
                36. * scale,
            )
            .map(|r| {
                (
                    Target::button(r, action, Group::Output, enabled),
                    Visual::default(),
                )
            })
        };
        Some(Self {
            bounds,
            buttons: [
                button(6., 160., Action::StartRecording, can_start)?,
                button(172., 84., Action::Close, true)?,
            ],
            scale,
        })
    }

    pub fn targets(&self) -> impl Iterator<Item = Target> + '_ {
        std::iter::once(Target::pointer(self.bounds, Action::PanelBackground))
            .chain(self.buttons.iter().map(|(target, _)| *target))
    }

    pub fn update(&mut self, state: &Interaction, now: Instant) {
        for (target, visual) in &mut self.buttons {
            *visual = state.visual(*target, now);
        }
    }

    pub fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts) {
        let scale = self.scale;
        patch.rounded_rect(self.bounds, 8. * scale, rgb([32, 38, 48]));
        for ((target, visual), label) in self.buttons.into_iter().zip(["Начать запись", "Отмена"])
        {
            let bounds = target.bounds;
            let primary = target.action == Action::StartRecording;
            let color: [u8; 3] = match (target.enabled, primary, visual.pressed) {
                (false, _, _) => [43, 49, 59],
                (true, true, true) => [133, 34, 49],
                (true, true, false) => [168, 45, 59],
                (true, false, true) => [56, 70, 90],
                (true, false, false) => [43, 52, 67],
            };
            let color = color.map(|channel| channel + ((u16::from(visual.hover) * 18) / 255) as u8);
            patch.rounded_rect(bounds, 6. * scale, rgb(color));
            let font_size = 14. * scale;
            let at = Point::new(
                bounds.left() + (bounds.width() - fonts.width(label, font_size)) / 2.,
                bounds.top() + 9. * scale,
            );
            let clip = patch.local_bounds(Some(bounds));
            if let Some(clip) = clip {
                let text_color = if target.enabled {
                    super::LIGHT
                } else {
                    [153, 162, 176]
                };
                fonts.draw_clipped(
                    &mut patch.pixels,
                    Point::new(
                        at.x - patch.bounds.left() as f32,
                        at.y - patch.bounds.top() as f32,
                    ),
                    label,
                    font_size,
                    text_color,
                    Some(clip),
                );
            }
            if visual.focused
                && let Some(focus) = bounds.inset(2. * scale, 2. * scale)
            {
                for edge in outline(focus, 2. * scale) {
                    patch.fill(edge, rgb([185, 225, 255]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::{Editor, View},
        model::Capture,
    };
    use tiny_skia::Pixmap;

    #[test]
    fn gif_selection_requires_a_confirmed_nonempty_rect_and_reuses_resize_handles() {
        let mut editor = Editor::new(Capture {
            pixels: Pixmap::new(700, 500).unwrap(),
            display: None,
            selected: false,
        });
        editor.gif_selection = true;
        let render = |editor: &Editor| {
            let view = View::fit(&editor.frame.pixels, 700, 500);
            let window = IntRect::from_xywh(0, 0, 700, 500).unwrap();
            super::super::Layout::new(editor, view, window, 1.)
        };
        let start_enabled = |editor: &Editor| {
            let layout = render(editor);
            assert!(layout.toolbar.buttons().next().is_none());
            layout
                .targets()
                .find(|target| target.action == Action::StartRecording)
                .unwrap()
                .enabled
        };

        assert!(!start_enabled(&editor));
        editor.press(Point::new(30., 90.), 9.);
        editor.motion(Point::new(230., 290.));
        assert!(!start_enabled(&editor));
        editor.release(Point::new(230., 290.));
        assert!(start_enabled(&editor));

        editor.press(Point::new(230., 290.), 9.);
        editor.release(Point::new(330., 340.));
        let rect = editor.rect.unwrap();
        assert_eq!((rect.width(), rect.height()), (300, 250));
        assert!(start_enabled(&editor));
    }
}
