use super::*;
use crate::capture::{Capture, Display};
use tiny_skia::{Color, Pixmap};
use winit::{
    application::ApplicationHandler, dpi::PhysicalSize, event_loop::EventLoop,
    platform::windows::EventLoopBuilderExtWindows,
};

#[test]
fn picker_accepts_an_asynchronous_result_only_for_its_current_request() {
    assert!(!Picker::Idle.is_preparing(12));
    assert!(!Picker::Preparing(13).is_preparing(12));
    assert!(Picker::Preparing(13).is_preparing(13));
}

#[test]
#[ignore = "opens test windows and requires a Windows desktop"]
fn picker_two_windows_route_preview_and_close_on_cancel_or_geometry_change() {
    struct Check {
        app: App,
        ran: bool,
    }

    impl ApplicationHandler<Event> for Check {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            let mut desktop = test_desktop();
            desktop.frames[1].display = None;
            self.app.picker = Picker::Preparing(1);
            self.app.picker_captured(el, 1, Ok(desktop));
            assert!(matches!(self.app.picker, Picker::Idle));
            assert!(!self.app.busy());
            self.app.close();

            let old_windows = open_test_windows(&mut self.app, el, 2);
            self.app
                .window_event(el, old_windows[1].id(), WindowEvent::CloseRequested);
            assert!(matches!(self.app.picker, Picker::Idle));
            assert!(
                old_windows
                    .iter()
                    .all(|window| window.is_visible() == Some(false))
            );

            let moved = open_test_windows(&mut self.app, el, 3);
            let _ = moved[1].request_inner_size(PhysicalSize::new(120, 100));
            self.app.validate_picker_displays(el);
            assert!(matches!(self.app.picker, Picker::Idle));
            assert!(
                moved
                    .iter()
                    .all(|window| window.is_visible() == Some(false))
            );
            assert!(self.app.notice.contains("Границы окна пипетки изменились"));
            self.app.close();
            open_test_windows(&mut self.app, el, 4);
            self.app.finish_picker();
            self.ran = true;
            el.exit();
        }

        fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            self.app.window_event(el, id, event);
        }
    }

    let event_loop = EventLoop::with_user_event()
        .with_any_thread(true)
        .build()
        .unwrap();
    let mut check = Check {
        app: App::new(event_loop.create_proxy(), None).unwrap(),
        ran: false,
    };
    event_loop.run_app(&mut check).unwrap();
    assert!(check.ran);
}

fn test_desktop() -> PickerDesktop {
    let mut desktop = capture_picker_desktop().unwrap();
    desktop.frames = [(16, Color::WHITE), (216, Color::BLACK)]
        .into_iter()
        .map(|(x, color)| {
            let mut pixels = Pixmap::new(180, 160).unwrap();
            pixels.fill(color);
            Capture {
                pixels,
                display: Some(Display::Origin(x, 16)),
                selected: false,
            }
        })
        .collect();
    desktop
}

fn open_test_windows(
    app: &mut App,
    el: &ActiveEventLoop,
    id: u64,
) -> Vec<std::rc::Rc<winit::window::Window>> {
    app.picker = Picker::Preparing(id);
    app.picker_captured(el, id, Ok(test_desktop()));
    let Picker::Choosing(session) = &mut app.picker else {
        panic!("picker did not open: {}", app.notice);
    };
    let windows: Vec<_> = session
        .windows
        .iter()
        .map(|window| window.ui.window.clone())
        .collect();
    for (index, position, hex) in [(0, (17, 18), "#FFFFFF"), (1, (217, 18), "#000000")] {
        let Picker::Choosing(session) = &mut app.picker else {
            panic!("could not draw picker: {}", app.notice);
        };
        assert_eq!(session.window_index(windows[index].id()), Some(index));
        session.update_hover(position);
        assert_eq!(session.hover, Some((index, (1, 2))));
        assert_eq!(session.windows[index].hex((1, 2)).as_deref(), Some(hex));
        app.window_event(el, windows[index].id(), WindowEvent::RedrawRequested);
        assert!(matches!(app.picker, Picker::Choosing(_)), "{}", app.notice);
    }
    windows
}
