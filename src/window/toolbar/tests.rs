use super::icons::raster_icon;
use super::*;

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn recording_at_each_screen_corner_accepts_click_enter_and_space() {
    use crate::window::controls::{Interaction, Press, editor_key, target_at};
    use crate::{capture::Capture, model::Point};
    use winit::keyboard::NamedKey;

    let mut editor = Editor::new(Capture {
        pixels: Pixmap::new(600, 400).unwrap(),
        display: None,
        selected: true,
    });
    editor.set_mode(CaptureMode::Video);
    for (x, y) in [(0., 0.), (1320., 0.), (0., 680.), (1320., 680.)] {
        let selection = Rect::from_xywh(x, y, 600., 400.);
        let bar = Toolbar::layout(
            &editor,
            selection,
            None,
            Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
            1.5,
            &[],
        );
        let targets: Vec<_> = bar.targets().collect();
        let button = targets
            .iter()
            .find(|t| t.action == Action::RecordVideo)
            .unwrap();
        let r = button.bounds;
        assert!(r.left() >= 0. && r.top() >= 0. && r.right() <= 1920. && r.bottom() <= 1080.);
        let point = Point::new(r.x() + r.width() / 2., r.y() + r.height() / 2.);
        let mut state = Interaction::default();
        let hit = target_at(&targets, point).unwrap();
        assert!(matches!(state.press(Some(hit)), Press::Control));
        assert_eq!(state.release(Some(hit.action)), Some(Action::RecordVideo));
        state.keyboard_focus(Some(Action::Command(Command::ToggleAudio(
            AudioInput::System,
        ))));
        editor_key(&targets, &mut state, NamedKey::ArrowRight, false, false);
        for key in [NamedKey::Enter, NamedKey::Space] {
            assert_eq!(
                editor_key(&targets, &mut state, key, false, false),
                crate::window::KeyOutcome::Action(Action::RecordVideo)
            );
            assert_eq!(
                editor_key(&targets, &mut state, key, false, true),
                crate::window::KeyOutcome::Consumed
            );
        }
    }
}

#[test]
fn move_icon_reuses_the_mask_at_each_display_scale() {
    let editor = Editor::new(crate::capture::Capture {
        pixels: Pixmap::new(600, 400).unwrap(),
        display: None,
        selected: true,
    });
    let mut icons = ToolbarIcons::default();
    for scale in [1., 1.25, 1.5, 2.] {
        let bar = Toolbar::layout(
            &editor,
            Rect::from_xywh(100., 100., 600., 400.),
            None,
            Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
            scale,
            &[],
        );
        let index = bar
            .buttons()
            .position(|b| b.target.action == TOOLS[0])
            .unwrap();
        icons.update(&bar, true);
        let image = icons.images().nth(index).unwrap().unwrap();
        assert_eq!(image.width(), (20. * scale) as u32);
        assert!(image.pixels().iter().any(|pixel| pixel.alpha() >= 230));
        let ptr = image.data().as_ptr();
        icons.update(&bar, true);
        assert_eq!(
            ptr,
            icons.images().nth(index).unwrap().unwrap().data().as_ptr()
        );
    }
}

#[test]
fn embedded_masks_render_each_requested_size() {
    let masks: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/copy.mask"));
    for size in [16, 20, 25, 28, 30, 40, 50] {
        let image = raster_icon(masks, size, true, true).unwrap();
        assert!(image.pixels().iter().any(|pixel| pixel.alpha() == 0));
        assert!(image.pixels().iter().any(|pixel| pixel.alpha() > 200));
    }
}
