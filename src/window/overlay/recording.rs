use super::{Action, Group, IntRect, Rect, Target};
use crate::window::toolbar::{Button, Toolbar};

impl Toolbar {
    pub(super) fn gif_setup(
        window: IntRect,
        scale: f32,
        selection: Option<Rect>,
        handles: [Option<Rect>; 8],
        size: Option<Rect>,
    ) -> Self {
        let Some(selection) = selection else {
            return Self::default();
        };
        let (w, h) = (window.width() as f32, window.height() as f32);
        let scale = scale.min(w / 96.).min(h / 56.);
        let side = 32. * scale;
        let padding = 4. * scale;
        let gap = 10. * scale;
        let (width, height) = (2. * side + 3. * padding, side + 2. * padding);
        let right = (selection.right() - width).clamp(0., w - width);
        let bottom = (selection.bottom() - height).clamp(0., h - height);
        let outside = [
            (right, selection.bottom() + gap),
            (right, selection.top() - gap - height),
            (selection.right() + gap, bottom),
            (selection.left() - gap - width, bottom),
        ];
        let fallback = [
            (right - gap, bottom - gap),
            (w - width, h - height),
            (w - width, 0.),
            (0., h - height),
            (0., 0.),
        ];
        let Some(panel) = outside
            .into_iter()
            .chain(fallback)
            .filter_map(|(x, y)| Rect::from_xywh(x, y, width, height))
            .find(|panel| {
                panel.intersect(&window.to_rect()) == Some(*panel)
                    && handles
                        .into_iter()
                        .flatten()
                        .chain(size)
                        .all(|occupied| panel.intersect(&occupied).is_none())
            })
        else {
            return Self::default();
        };
        Self {
            panels: [None, Some(panel)],
            radius: 8. * scale,
            slots: std::array::from_fn(|index| {
                let action = *[Action::StartRecording, Action::Close].get(index)?;
                let bounds = Rect::from_xywh(
                    panel.left() + padding + index as f32 * (side + padding),
                    panel.top() + padding,
                    side,
                    side,
                )?;
                Some(Button {
                    target: Target::button(bounds, action, Group::GifSetup, true),
                    selected: false,
                    swatch: [0; 3],
                    width: 0.,
                    visual: Default::default(),
                })
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::{Editor, View},
        fonts::Fonts,
        model::{Capture, Point},
        window::{
            KeyOutcome, Press,
            controls::{Interaction, editor_key, hit},
        },
    };
    use std::time::{Duration, Instant};
    use tiny_skia::Pixmap;
    use winit::keyboard::NamedKey;

    #[test]
    fn gif_buttons_follow_confirmed_bounds_and_accept_pointer_and_keyboard() {
        let mut editor = Editor::new(Capture {
            pixels: Pixmap::new(700, 500).unwrap(),
            display: None,
            selected: false,
        });
        editor.gif_selection = true;
        let window = IntRect::from_xywh(0, 0, 700, 500).unwrap();
        let layout = |editor: &Editor| {
            let view = View::fit(&editor.frame.pixels, 700, 500);
            super::super::Layout::new(editor, view, window, 1.)
        };
        let start = Point::new(30., 90.);
        let end = Point::new(230., 290.);
        assert!(layout(&editor).targets().next().is_none());
        editor.press(start, 9.);
        editor.motion(end);
        assert!(layout(&editor).targets().next().is_none());
        editor.release(end);

        let below = layout(&editor).toolbar.panels[1].unwrap();
        assert!(below.top() > end.y);

        editor.press(end, 9.);
        editor.release(Point::new(330., 496.));
        let rect = editor.rect.unwrap();
        assert_eq!((rect.width(), rect.height()), (300, 406));
        let mut layout = layout(&editor);
        let above = layout.toolbar.panels[1].unwrap();
        assert!(above.bottom() < 90.);
        assert!(
            layout
                .handles
                .iter()
                .flatten()
                .all(|handle| handle.intersect(&above).is_none())
        );

        let targets: Vec<_> = layout.targets().collect();
        let button = |action| {
            targets
                .iter()
                .copied()
                .find(|t| t.action == action)
                .unwrap()
        };
        let start_button = button(Action::StartRecording);
        let close_button = button(Action::Close);
        let start_point = Point::new(
            start_button.bounds.left() + 1.,
            start_button.bounds.top() + 1.,
        );
        let now = Instant::now();
        let mut controls = Interaction::default();
        assert_eq!(controls.press(Some(start_button)), Press::Control);
        assert_eq!(controls.release(None), None);
        assert_eq!(controls.press(Some(start_button)), Press::Control);
        assert_eq!(
            controls.release(hit(&targets, start_point)),
            Some(Action::StartRecording)
        );
        assert_eq!(controls.press(Some(close_button)), Press::Control);
        assert_eq!(controls.release(Some(Action::Close)), Some(Action::Close));

        let mut fonts = Fonts::default();
        controls.pointer_moved(Some(start_button), now, true);
        layout.update_controls(
            &mut controls,
            &targets,
            Some(start_point),
            now + Duration::from_secs(1),
            &mut fonts,
        );
        assert_eq!(layout.tooltip.as_ref().unwrap().text, "Начать запись");

        controls.focus = None;
        let key = |state: &mut Interaction, key, backwards| {
            editor_key(&targets, state, key, backwards, false)
        };
        assert_eq!(key(&mut controls, NamedKey::Tab, false), KeyOutcome::Redraw);
        assert_eq!(
            key(&mut controls, NamedKey::Enter, false),
            KeyOutcome::Action(Action::StartRecording)
        );
        assert_eq!(key(&mut controls, NamedKey::Tab, false), KeyOutcome::Redraw);
        assert_eq!(
            key(&mut controls, NamedKey::Space, false),
            KeyOutcome::Action(Action::Close)
        );
        layout.update_controls(&mut controls, &targets, None, now, &mut fonts);
        assert_eq!(layout.tooltip.as_ref().unwrap().text, "Отмена · Esc");
        assert_eq!(key(&mut controls, NamedKey::Tab, true), KeyOutcome::Redraw);
        assert_eq!(controls.focus, Some(Action::StartRecording));
    }
}
